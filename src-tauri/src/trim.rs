//! Cuts the start and end off a recording. Nothing is converted, so it's quick and looks the same.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
};

use anyhow::{Context, Result, bail};
use tokio::process::Command;

use crate::{log::log, saved, settings::get_free_space, utils::get_bin};

const FFMPEG: &str = "ffmpeg";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Seconds. ffmpeg starts looking up to 0.13 seconds before the moment it's given, and would then begin at the place to cut
/// before the chosen one. Those are further apart than this.
const MARGIN: f64 = 0.25;
const MIN_LENGTH: f64 = 1.0;
/// Stays free on the disk.
const RESERVE: u64 = 500 << 20;

/// `start` has to be a moment where the video can be cut, see `embedded::find_cut`. `title` is for a new recording.
/// Returns where it's saved.
pub async fn trim(id: i64, start: f64, end: f64, replace: bool, title: &str) -> Result<PathBuf> {
    if !(start >= 0.0 && end - start >= MIN_LENGTH) {
        bail!("Keep at least a second");
    }
    let recording = saved::get_recording(id)?;
    let size = fs::metadata(&recording.path).context("The recording isn't there anymore")?.len();
    let folder = recording.path.parent().context("no folder")?.to_string_lossy().to_string();
    if get_free_space(&folder).is_some_and(|free| free < size + RESERVE) {
        bail!("There isn't enough room on the disk for a copy. Make some room first");
    }
    let name = recording.path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let extension = recording.path.extension().unwrap_or_default().to_string_lossy().to_string();
    let new = saved::get_free_path(recording.path.with_file_name(format!("{name} (trimmed).{extension}")))?;
    if let Err(e) = cut(&recording.path, &new, start, end).await {
        _ = fs::remove_file(&new);
        return Err(e);
    }
    #[cfg(target_os = "macos")]
    if let Err(e) = crate::mac_quicktime::fix(&new) {
        log(format!("Failed to make a trimmed recording ready for QuickTime: {e:?}"));
    }
    if replace {
        return saved::replace_recording(&recording, new);
    }
    saved::add_recording(&new, title, true, recording.image.as_deref())?;
    Ok(new)
}

async fn cut(from: &Path, to: &Path, start: f64, end: f64) -> Result<()> {
    let margin = if start > 0.0 { MARGIN } else { 0.0 };
    let mut command = Command::new(get_bin(FFMPEG));
    command
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-n", "-ss"])
        .arg(format!("{:.3}", start + margin))
        .arg("-i")
        .arg(from)
        .arg("-t")
        .arg(format!("{:.3}", end - start - margin))
        .args(["-map", "0:v?", "-map", "0:a?", "-map", "0:s?", "-c", "copy", "-avoid_negative_ts", "make_zero"])
        .arg(to)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let result = command.output().await.context("ffmpeg can't be started")?;
    let written = fs::metadata(to).map_or(0, |x| x.len());
    if !result.status.success() || written == 0 {
        log(format!("Failed to trim: {}", String::from_utf8_lossy(&result.stderr)));
        bail!("The recording couldn't be trimmed. The original is still there");
    }
    Ok(())
}
