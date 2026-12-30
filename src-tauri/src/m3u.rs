use std::io::Write;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
};

use anyhow::{Context, Result, bail};
use regex::{Captures, Regex};
use rusqlite::Transaction;
use types::{Channel, Source};

use crate::refresh::Step;
use crate::types::ChannelPreserve;
use crate::{
    library, log, media_type, renamed, source_type,
    sql::{self, set_channel_group_id},
    types::{self, ChannelHttpHeaders},
    utils::{check_channel_drop, get_user_agent_from_source},
};

const REPORT_EVERY: Duration = Duration::from_millis(200);
/// How far saving is once every line has been read, and once the episodes have been sorted.
const READING: f64 = 0.5;
const ORGANISED: f64 = 0.92;

static NAME_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"tvg-name="(?P<name>[^"]*)""#).unwrap());
static NAME_REGEX_ALT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#",(?P<name>[^\n\r\t]*)"#).unwrap());
static ID_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"tvg-id="(?P<id>[^"]*)""#).unwrap());
static LOGO_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"tvg-logo="(?P<logo>[^"]*)""#).unwrap());
static GROUP_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"group-title="(?P<group>[^"]*)""#).unwrap());

static HTTP_ORIGIN_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"http-origin=(?P<origin>.+)"#).unwrap());
static HTTP_REFERRER_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"http-referrer=(?P<referrer>.+)"#).unwrap());
static HTTP_USER_AGENT_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"http-user-agent=(?P<user_agent>.+)"#).unwrap());

const MOVIE_PATHS: [&str; 4] = ["/movie/", "/movies/", "/series/", "/vod/"];
const MOVIE_EXTENSIONS: [&str; 9] = [
    ".mp4", ".mkv", ".avi", ".mov", ".m4v", ".webm", ".mpg", ".mpeg", ".wmv",
];

struct M3UProcessing {
    channel_line: Option<String>,
    channel_headers: Option<ChannelHttpHeaders>,
    channel_headers_set: bool,
    last_non_empty_line: Option<String>,
    groups: HashMap<String, i64>,
    source_id: i64,
    use_tvg_id: Option<bool>,
    line_count: usize,
    /// The names of live channels with their code in the TV guide.
    codes: Vec<(String, String)>,
}

/// The playlist could be read, but there is nothing in it.
#[derive(Debug)]
pub struct NoChannels;

impl std::fmt::Display for NoChannels {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("No channels were found in the playlist")
    }
}

impl std::error::Error for NoChannels {}

/// Every `report` is also a chance to stop: when it fails, nothing is changed.
pub fn read_m3u8(
    mut source: Source,
    wipe: bool,
    report: impl Fn(Step) -> Result<()>,
) -> Result<()> {
    report(Step::Saving { part: 0.0 })?;
    let path = match source.source_type {
        source_type::M3U_LINK => get_tmp_path(),
        _ => source.url.clone().context("no file path found")?,
    };
    let file = File::open(path).context("Failed to open m3u8 file")?;
    let size = file.metadata()?.len().max(1) as f64;
    let mut read = 0;
    let mut reported = Instant::now();
    let reader = BufReader::new(file);
    let mut lines = read_lines(reader).enumerate();
    let mut sql = sql::get_conn()?;
    let mut channel_preserve: Vec<ChannelPreserve> = Vec::new();
    let mut counts_before: HashMap<u8, usize> = HashMap::new();
    let tx = sql.transaction()?;
    if wipe {
        let source_id = source.id.context("no source id")?;
        // So the same things are counted before and after.
        library::organise_series(&tx, source_id, |_| report(Step::Saving { part: 0.0 }))?;
        counts_before = sql::count_channels_by_media_type(&tx, source_id)?;
        channel_preserve = sql::get_preserve(&tx, source_id, true)?;
        sql::wipe(&tx, source.id.context("no source id")?)?;
    } else {
        source.id = Some(sql::create_or_find_source_by_name(&tx, &source)?);
    }
    let mut processing = M3UProcessing {
        channel_headers: None,
        channel_headers_set: false,
        channel_line: None,
        groups: HashMap::new(),
        last_non_empty_line: None,
        source_id: source.id.context("no source id")?,
        use_tvg_id: source.use_tvg_id,
        line_count: 0,
        codes: Vec::new(),
    };
    while let Some((c1, l1)) = lines.next() {
        processing.line_count = c1;
        let l1 = l1.with_context(|| format!("Failed to read line {c1}"))?;
        read += l1.len() + 1;
        if reported.elapsed() > REPORT_EVERY {
            reported = Instant::now();
            report(Step::Saving { part: READING * (read as f64 / size).min(1.0) })?;
        }
        let l1_upper = l1.to_uppercase();
        if l1_upper.starts_with("#EXTINF") {
            try_commit_channel(&mut processing, &tx);
            processing.channel_line = Some(l1);
            processing.channel_headers_set = false;
        } else if l1_upper.starts_with("#EXTVLCOPT") {
            if processing.channel_headers.is_none() {
                processing.channel_headers = Some(ChannelHttpHeaders {
                    ..Default::default()
                });
            }
            if set_http_headers(
                &l1,
                processing.channel_headers.as_mut().context("no headers")?,
            ) {
                processing.channel_headers_set = true;
            }
        } else if !l1.trim().is_empty() && !l1.trim().starts_with('#') {
            processing.last_non_empty_line = Some(l1);
        }
    }
    try_commit_channel(&mut processing, &tx);
    report(Step::Saving { part: READING })?;
    library::organise_series(&tx, processing.source_id, |part| {
        report(Step::Saving { part: READING + (ORGANISED - READING) * part })
    })?;
    report(Step::Saving { part: ORGANISED })?;
    let counts_after = sql::count_channels_by_media_type(&tx, processing.source_id)?;
    if counts_after.is_empty() {
        bail!(NoChannels);
    }
    if wipe {
        check_channel_drop(&counts_before, &counts_after)?;
        renamed::carry_over(&tx, processing.source_id, &mut channel_preserve, &mut [])?;
        sql::restore_preserve(&tx, processing.source_id, channel_preserve)?;
    }
    sql::analyze(&tx)?;
    tx.commit()?;
    // The guide also matches by name, so this isn't worth failing for.
    if let Err(e) = crate::guide::save_codes(processing.source_id, &processing.codes) {
        log::log(format!("Failed to save the guide codes: {e:?}"));
    }
    Ok(())
}

/// Also lines with letters that aren't UTF-8. Leaving one out would give a channel the address of the next one.
fn read_lines(reader: impl BufRead) -> impl Iterator<Item = std::io::Result<String>> {
    reader.split(b'\n').map(|line| {
        let line = line?;
        Ok(String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(&line)).into_owned())
    })
}

fn try_commit_channel(processing: &mut M3UProcessing, tx: &Transaction) {
    if let Some(channel) = processing.channel_line.take() {
        if !processing.channel_headers_set {
            processing.channel_headers = None;
        }
        commit_channel(
            channel,
            processing.last_non_empty_line.take(),
            &mut processing.groups,
            processing.channel_headers.take(),
            processing.source_id,
            processing.use_tvg_id,
            &mut processing.codes,
            &tx,
        )
        .with_context(|| {
            format!(
                "Failed to process channel ending at line {}",
                processing.line_count
            )
        })
        .unwrap_or_else(|e| {
            log::log(format!("{:?}", e));
        });
    }
}

fn commit_channel(
    channel_line: String,
    last_line: Option<String>,
    groups: &mut HashMap<String, i64>,
    headers: Option<ChannelHttpHeaders>,
    source_id: i64,
    use_tvg_id: Option<bool>,
    codes: &mut Vec<(String, String)>,
    tx: &Transaction,
) -> Result<()> {
    let code = ID_REGEX.captures(&channel_line).and_then(extract_non_empty_capture);
    let mut channel = get_channel_from_lines(
        channel_line,
        last_line.context("missing last line")?,
        source_id,
        use_tvg_id,
    )?;
    set_channel_group_id(groups, &mut channel, tx, &source_id).unwrap_or_else(|e| {
        log::log(format!(
            "Failed to set group id for channel: {}, Error: {:?}",
            channel.name, e
        ))
    });
    if let Some(code) = code.filter(|_| channel.media_type == crate::media_type::LIVESTREAM) {
        codes.push((channel.name.clone(), code));
    }
    sql::insert_channel(tx, channel)?;
    if let Some(mut headers) = headers {
        headers.channel_id = Some(tx.last_insert_rowid());
        sql::insert_channel_headers(tx, headers)?;
    }
    Ok(())
}

/// Saves what the link gives for `read_m3u8`. Tells `report` how much has come in.
pub async fn download(source: &Source, report: impl Fn(Step) -> Result<()>) -> Result<()> {
    let user_agent = get_user_agent_from_source(source)?;
    let client = crate::utils::get_client(&user_agent)?;
    let url = source.url.clone().context("Invalid source")?;
    let response = client.get(&url).send().await.and_then(|x| x.error_for_status());
    let mut response = response
        .map_err(|e| e.without_url())
        .context("Failed to get the playlist from the link")?;
    let exact = response.content_length().is_some();
    // The last one is about as large.
    let last = || std::fs::metadata(get_tmp_path()).ok().map(|x| x.len());
    let total = response.content_length().or_else(last);
    let mut received = 0;
    report(Step::Download { received, total, exact })?;
    let mut reported = Instant::now();
    let unfinished = format!("{}.part", get_tmp_path());
    let mut file = std::fs::File::create(&unfinished)?;
    while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
        file.write_all(&chunk)?;
        received += chunk.len() as u64;
        if reported.elapsed() > REPORT_EVERY {
            reported = Instant::now();
            report(Step::Download { received, total, exact })?;
        }
    }
    drop(file);
    std::fs::rename(unfinished, get_tmp_path())?;
    Ok(())
}

fn get_tmp_path() -> String {
    let mut path = crate::app_dirs::project_dirs()
        .unwrap()
        .cache_dir()
        .to_owned();
    if !path.exists() {
        std::fs::create_dir_all(&path).unwrap();
    }
    path.push("get.m3u");
    return path.to_string_lossy().to_string();
}

fn extract_non_empty_capture(caps: Captures) -> Option<String> {
    caps.get(1)
        .map(|m| m.as_str().to_string())
        .filter(|s| !s.trim().is_empty())
}

fn set_http_headers(line: &str, headers: &mut ChannelHttpHeaders) -> bool {
    if let Some(origin) = HTTP_ORIGIN_REGEX
        .captures(&line)
        .and_then(extract_non_empty_capture)
    {
        headers.http_origin = Some(origin);
        return true;
    } else if let Some(referrer) = HTTP_REFERRER_REGEX
        .captures(&line)
        .and_then(extract_non_empty_capture)
    {
        headers.referrer = Some(referrer);
        return true;
    } else if let Some(user_agent) = HTTP_USER_AGENT_REGEX
        .captures(&line)
        .and_then(extract_non_empty_capture)
    {
        headers.user_agent = Some(user_agent);
        return true;
    }
    return false;
}

fn get_channel_from_lines(
    first: String,
    mut second: String,
    source_id: i64,
    use_tvg_id: Option<bool>,
) -> Result<Channel> {
    second = second.trim().to_string();
    if second.is_empty() {
        bail!("second line is empty");
    }
    let name = NAME_REGEX
        .captures(&first)
        .and_then(extract_non_empty_capture)
        .or_else(|| {
            let id = || {
                ID_REGEX
                    .captures(&first)
                    .and_then(extract_non_empty_capture)
            };
            let name_alt = || {
                NAME_REGEX_ALT
                    .captures(&first)
                    .and_then(extract_non_empty_capture)
            };
            if let Some(true) = use_tvg_id {
                return id().or(name_alt());
            } else {
                return name_alt().or(id());
            }
        })
        .context("Couldn't find name from Name or ID")?;
    let group = GROUP_REGEX
        .captures(&first)
        .and_then(extract_non_empty_capture);
    let image = LOGO_REGEX
        .captures(&first)
        .and_then(extract_non_empty_capture);
    let channel = Channel {
        id: None,
        name: name.trim().to_string(),
        group: group.map(|x| x.trim().to_string()),
        image: image.map(|x| x.trim().to_string()),
        url: Some(second.clone()),
        media_type: get_media_type(second),
        source_id: Some(source_id),
        series_id: None,
        group_id: None,
        favorite: false,
        stream_id: None,
        tv_archive: None,
        season_id: None,
        episode_num: None,
        hidden: Some(false),
    };
    Ok(channel)
}

fn get_media_type(url: String) -> u8 {
    let url = url.to_lowercase();
    if url.contains("/live/") {
        return media_type::LIVESTREAM;
    }
    if MOVIE_PATHS.iter().any(|path| url.contains(path)) {
        return media_type::MOVIE;
    }
    let path = url.split('?').next().unwrap_or_default();
    if MOVIE_EXTENSIONS
        .iter()
        .any(|ext| path.ends_with(ext) || url.ends_with(ext))
    {
        return media_type::MOVIE;
    }
    media_type::LIVESTREAM
}

#[cfg(test)]
mod test_m3u {

    use crate::{
        m3u::{get_channel_from_lines, get_media_type, read_lines},
        media_type,
    };

    #[test]
    fn keeps_lines_with_unreadable_letters() {
        let file: &[u8] = b"#EXTINF:-1,A\r\nhttp://a\n#EXTINF:-1,Caf\xe9\nhttp://b\n";
        let lines: Vec<String> = read_lines(file).map(Result::unwrap).collect();
        assert_eq!(lines, ["#EXTINF:-1,A", "http://a", "#EXTINF:-1,Caf\u{fffd}", "http://b"]);
    }

    #[test]
    fn test_get_media_type() {
        for (url, expected) in [
            ("http://a.b/movie/u/p/1.ts", media_type::MOVIE),
            ("http://a.b/series/u/p/1", media_type::MOVIE),
            ("http://a.b/1.mkv", media_type::MOVIE),
            ("http://a.b/play/token.avi", media_type::MOVIE),
            ("http://a.b/u/p/1", media_type::LIVESTREAM),
            ("http://a.b/movies/1", media_type::MOVIE),
            ("http://a.b/vod/1.m3u8", media_type::MOVIE),
            ("http://a.b/1.MKV?token=a.b", media_type::MOVIE),
            ("http://a.b/play?file=1.webm", media_type::MOVIE),
            ("http://a.b/live/u/p/1.ts", media_type::LIVESTREAM),
            ("http://a.b/live/u/p/1.mp4", media_type::LIVESTREAM),
        ] {
            assert_eq!(get_media_type(url.to_string()), expected);
        }
    }

    #[test]
    fn test_get_channel_from_lines() {
        get_channel_from_lines(r#"#EXTINF:-1 tvg-id="Amazing Channel" tvg-name="Amazing Channel" tvg-logo="http://myurl.local/logos/amazing/amazing-1.png" group-title="The Best Channels"#.to_string()
       , r#"http://myurl.local/1234/1234/1234"#.to_string(), 0,Some(true)).unwrap();
        get_channel_from_lines(r#"#EXTINF:-1 tvg-id="Amazing Channel" tvg-name="" tvg-logo="http://myurl.local/logos/amazing/amazing-1.png" group-title="The Best Channels"#.to_string()
       , r#"http://myurl.local/1234/1234/1234"#.to_string(), 0, Some(true)).unwrap();
        assert!(get_channel_from_lines(r#"#EXTINF:-1 tvg-id="" tvg-name="" tvg-logo="http://myurl.local/logos/amazing/amazing-1.png" group-title="The Best Channels"#.to_string()
       , r#"http://myurl.local/1234/1234/1234"#.to_string(), 0, Some(true)).is_err());
        assert!(get_channel_from_lines(r#"#EXTINF:-1 tvg-id=" " tvg-name="" tvg-logo="http://myurl.local/logos/amazing/amazing-1.png" group-title="The Best Channels"#.to_string()
       , r#"http://myurl.local/1234/1234/1234"#.to_string(), 0, Some(true)).is_err());
        assert!(get_channel_from_lines(r#"#EXTINF:-1 tvg-id="Id Of Channel" tvg-name="Name Of Channel" tvg-logo="http://myurl.local/amazing/stuff.png" group-title="|EU| FRANCE HEVC",Alt Name Of Channel"#.to_string(), "http://myurl.local/1111/1111.ts".to_string(), 0, Some(true)).unwrap().name == "Name Of Channel");
        assert!(get_channel_from_lines(r#"#EXTINF:-1 tvg-id="Id Of Channel" tvg-name="" tvg-logo="http://myurl.local/amazing/stuff.png" group-title="|EU| FRANCE HEVC",Alt Name Of Channel"#.to_string(), "http://myurl.local/1111/1111.ts".to_string(), 0, Some(true)).unwrap().name == "Id Of Channel");
        assert!(get_channel_from_lines(r#"#EXTINF:-1 tvg-id="Id Of Channel" tvg-name="" tvg-logo="http://myurl.local/amazing/stuff.png" group-title="|EU| FRANCE HEVC",Alt Name Of Channel"#.to_string(), "http://myurl.local/1111/1111.ts".to_string(), 0, Some(false)).unwrap().name == "Alt Name Of Channel");
    }
}
