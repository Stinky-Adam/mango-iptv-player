//! Makes recordings play in QuickTime, and show a preview in the Finder. Channels in HEVC are recorded with the label "hev1",
//! which says that the settings of the video may also be between the pictures. Apple's players refuse that. They're at the start
//! too, so "hvc1" is just as true. Only those 4 letters change, and nothing is converted.

use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, bail};

use crate::{
    log::log,
    mac_system::{get_free_space, is_open},
    saved,
    utils::get_bin,
};

const REFUSED: &[u8; 4] = b"hev1";
const ACCEPTED: &[u8; 4] = b"hvc1";
/// Watching and recording need some too.
const KEEP_FREE_BYTES: u64 = 2 << 30;
const EXTENSIONS: [&str; 3] = ["mp4", "m4v", "mov"];
/// Before the list of what is in the file.
const LIST_HEAD: u64 = 8;
/// What comes in a video's description before the settings.
const DESCRIPTION_HEAD: u64 = 78;
/// In the settings, before the parts themselves.
const SETTINGS_HEAD: usize = 22;
const MAX_SETTINGS: u64 = 64 << 10;
/// Without all of these at the start, it really can't play.
const NEEDED: [u8; 3] = [32, 33, 34];

static TURN: Mutex<()> = Mutex::new(());

/// Goes through the list of recordings. Quick, as it only looks at a few places in each file.
pub fn fix_recordings() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let files = match saved::get_finished_recordings() {
        Ok(files) => files,
        Err(e) => return log(format!("Failed to look at the recordings: {e:?}")),
    };
    for path in &files {
        let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        if !EXTENSIONS.contains(&extension.as_str()) || is_open(path) {
            continue;
        }
        if let Err(e) = fix(path) {
            log(format!("Failed to make a recording ready for QuickTime: {e:?}"));
        }
    }
}

/// Scheduled recordings are .ts, which QuickTime can't open. This puts the same picture and sound in an mp4 instead. Returns where
/// it is now. When anything is wrong with that, the .ts stays.
pub async fn make_mp4(path: PathBuf, stop: impl Fn() -> bool) -> PathBuf {
    match try_mp4(&path, stop).await {
        Ok(Some(new)) => new,
        Ok(None) => path,
        Err(e) => {
            log(format!("A scheduled recording stays a .ts file: {e:#}"));
            path
        }
    }
}

async fn try_mp4(path: &Path, stop: impl Fn() -> bool) -> Result<Option<PathBuf>> {
    let before = std::fs::metadata(path)?;
    let folder = path.parent().context("no folder")?;
    if get_free_space(folder).is_some_and(|free| free < before.len() + KEEP_FREE_BYTES) {
        bail!("there is no room for a second file");
    }
    let making = saved::get_free_path(path.with_extension("making.mp4"))?;
    let result = async {
        let mut ffmpeg = tokio::process::Command::new(get_bin("ffmpeg"))
            .args(["-nostdin", "-hide_banner", "-loglevel", "quiet", "-n", "-i"])
            .arg(path)
            .args(["-map", "0:v:0?", "-map", "0:a?", "-c", "copy", "-max_muxing_queue_size", "4096"])
            .arg(&making)
            .kill_on_drop(true)
            .spawn()?;
        let status = loop {
            tokio::select! {
                status = ffmpeg.wait() => break status?,
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
            if stop() {
                ffmpeg.kill().await?;
                return Ok(None);
            }
        };
        // An mp4 is always a little smaller. Much smaller means that a part is missing.
        let size = std::fs::metadata(&making).map_or(0, |x| x.len());
        if !status.success() || size < before.len() / 10 * 8 {
            bail!("it can't be an mp4 ({status}, {size} of {} bytes)", before.len());
        }
        fix(&making)?;
        _ = File::options().write(true).open(&making)?.set_modified(before.modified()?);
        let new = saved::get_free_path(path.with_extension("mp4"))?;
        std::fs::rename(&making, &new)?;
        if let Err(e) = saved::move_recording(path, &new) {
            _ = std::fs::remove_file(&new);
            return Err(e);
        }
        _ = std::fs::remove_file(path);
        Ok(Some(new))
    }
    .await;
    if !matches!(result, Ok(Some(_))) {
        _ = std::fs::remove_file(&making);
    }
    result
}

/// Whether anything had to change.
pub fn fix(path: &Path) -> Result<bool> {
    let mut file = File::open(path)?;
    let Some(place) = find_label(&mut file)? else {
        return Ok(false);
    };
    let modified = file.metadata()?.modified()?;
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let mut label = [0; 4];
    file.seek(SeekFrom::Start(place))?;
    file.read_exact(&mut label)?;
    if &label != REFUSED {
        bail!("the file changed in the meantime");
    }
    file.seek(SeekFrom::Start(place))?;
    file.write_all(ACCEPTED)?;
    // It's still from when it was recorded.
    _ = file.set_modified(modified);
    Ok(true)
}

/// A piece of the file: its name, and where it and its contents are.
struct Piece {
    name: [u8; 4],
    start: u64,
    inside: u64,
    end: u64,
}

fn read_pieces(file: &mut File, mut at: u64, end: u64) -> Result<Vec<Piece>> {
    let mut pieces = Vec::new();
    while at + 8 <= end {
        let mut head = [0; 8];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head)?;
        let name = head[4..].try_into()?;
        let (size, inside) = match u32::from_be_bytes(head[..4].try_into()?) {
            0 => (end - at, at + 8),
            1 => {
                let mut long = [0; 8];
                file.read_exact(&mut long)?;
                (u64::from_be_bytes(long), at + 16)
            }
            size => (size.into(), at + 8),
        };
        let next = at.checked_add(size).filter(|x| *x >= inside && *x <= end);
        // Not finished, or damaged.
        let Some(next) = next else { break };
        pieces.push(Piece { name, start: at, inside, end: next });
        at = next;
    }
    Ok(pieces)
}

/// Where the label is, if it has to change and can.
fn find_label(file: &mut File) -> Result<Option<u64>> {
    let mut level = vec![(0, file.metadata()?.len())];
    for name in [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"] {
        let mut next = Vec::new();
        for (start, end) in level {
            next.extend(read_pieces(file, start, end)?.iter().filter(|x| &x.name == name).map(|x| (x.inside, x.end)));
        }
        level = next;
    }
    for (start, end) in level {
        for video in read_pieces(file, start + LIST_HEAD, end)?.iter().filter(|x| &x.name == REFUSED) {
            for settings in read_pieces(file, video.inside + DESCRIPTION_HEAD, video.end)? {
                if &settings.name == b"hvcC" && is_complete(file, &settings)? {
                    return Ok(Some(video.start + 4));
                }
            }
        }
    }
    Ok(None)
}

fn is_complete(file: &mut File, settings: &Piece) -> Result<bool> {
    let size = settings.end - settings.inside;
    if size > MAX_SETTINGS {
        return Ok(false);
    }
    let mut data = vec![0; size as usize];
    file.seek(SeekFrom::Start(settings.inside))?;
    file.read_exact(&mut data).context("no settings")?;
    let found = read_kinds(&data).unwrap_or_default();
    Ok(NEEDED.iter().all(|x| found.contains(x)))
}

/// Which parts the settings have.
fn read_kinds(data: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize);
    let mut kinds = Vec::new();
    let mut at = SETTINGS_HEAD + 1;
    for _ in 0..*data.get(SETTINGS_HEAD)? {
        let kind = data.get(at)? & 0x3f;
        let count = number(at + 1)?;
        at += 3;
        for _ in 0..count {
            at += 2 + number(at)?;
        }
        if count > 0 && at <= data.len() {
            kinds.push(kind);
        }
    }
    Some(kinds)
}

#[cfg(test)]
mod test_quicktime {
    use super::*;

    fn piece(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat()
    }

    fn make_file(label: &[u8; 4], kinds: &[u8]) -> Vec<u8> {
        let mut settings = vec![0; SETTINGS_HEAD];
        settings.push(kinds.len() as u8);
        for kind in kinds {
            settings.extend([0x80 | kind, 0, 1, 0, 3, 7, 7, 7]);
        }
        let video = piece(label, &[vec![0; DESCRIPTION_HEAD as usize], piece(b"hvcC", &settings)].concat());
        let sound = piece(b"mp4a", &[0; 28]);
        let track = |entry: &[u8]| {
            let list = piece(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1], entry].concat());
            piece(b"trak", &piece(b"mdia", &piece(b"minf", &piece(b"stbl", &list))))
        };
        // The label is in the video itself too, where nothing may change.
        let video_data = [&1u32.to_be_bytes()[..], b"mdat", &20u64.to_be_bytes(), b"hev1"].concat();
        [piece(b"ftyp", b"isom"), video_data, piece(b"moov", &[track(&sound), track(&video)].concat())].concat()
    }

    fn try_out(name: &str, data: &[u8]) -> (bool, Vec<u8>) {
        let path = std::env::temp_dir().join(format!("mango-quicktime-{}-{name}.mp4", std::process::id()));
        std::fs::write(&path, data).unwrap();
        let changed = fix(&path).unwrap();
        let result = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        (changed, result)
    }

    #[test]
    fn changes_only_the_label() {
        assert_eq!(try_out("hevc", &make_file(b"hev1", &NEEDED)), (true, make_file(b"hvc1", &NEEDED)));
    }

    #[test]
    fn leaves_the_rest_alone() {
        let whole = make_file(b"hev1", &NEEDED);
        let files = [
            ("done", make_file(b"hvc1", &NEEDED)),
            ("other", make_file(b"avc1", &NEEDED)),
            ("incomplete", make_file(b"hev1", &NEEDED[..2])),
            ("unfinished", whole[..whole.len() - 30].to_vec()),
            ("empty", Vec::new()),
        ];
        for (name, data) in files {
            assert_eq!(try_out(name, &data), (false, data.clone()), "{name}");
        }
    }
}
