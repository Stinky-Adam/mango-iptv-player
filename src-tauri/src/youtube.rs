//! Finds the YouTube video that a link is about. The page shows it in YouTube's own player.

use std::{sync::LazyLock, time::Duration};

use anyhow::{Context, Result, bail};
use regex::Regex;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::vpn;

const TIMEOUT: Duration = Duration::from_secs(15);
const NOT_A_LINK: &str = "That isn't the link of a YouTube video. Open the video on YouTube and copy its link";
const CHANNEL: &str = "That's the link of a channel. Open one of its videos, or its live stream, and copy that link";

static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w-]{11}$").expect("valid"));

#[derive(Serialize)]
pub struct Video {
    id: String,
    title: String,
    /// Where its player is.
    address: String,
}

#[derive(Deserialize)]
struct About {
    #[serde(default)]
    title: String,
}

pub fn is_id(text: &str) -> bool {
    ID.is_match(text)
}

/// The id in the link of a video.
fn get_id(link: &str) -> Result<String> {
    let link = link.trim();
    let address = if link.contains("://") { link.to_string() } else { format!("https://{link}") };
    let url = Url::parse(&address).ok().context(NOT_A_LINK)?;
    let host = url.host_str().unwrap_or_default().trim_start_matches("www.").trim_start_matches("m.");
    let parts: Vec<&str> = url.path_segments().context(NOT_A_LINK)?.filter(|x| !x.is_empty()).collect();
    let id = match (host, parts.as_slice()) {
        ("youtu.be", [id, ..]) => Some(id.to_string()),
        ("youtube.com" | "music.youtube.com" | "youtube-nocookie.com", parts) => match parts {
            ["live" | "shorts" | "embed" | "v", id, ..] => Some(id.to_string()),
            ["channel" | "c" | "user", ..] => bail!(CHANNEL),
            [name, ..] if name.starts_with('@') => bail!(CHANNEL),
            _ => url.query_pairs().find(|x| x.0 == "v").map(|x| x.1.into_owned()),
        },
        _ => None,
    };
    id.filter(|x| is_id(x)).context(NOT_A_LINK)
}

pub async fn find(link: &str) -> Result<Video> {
    let id = get_id(link)?;
    let client = vpn::client()?.timeout(TIMEOUT).build()?;
    let watch = format!("https://www.youtube.com/watch?v={id}");
    let about = Url::parse_with_params("https://www.youtube.com/oembed", [("format", "json"), ("url", &watch)])?;
    let response = client.get(about).send().await.context("YouTube can't be reached")?;
    match response.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            bail!("This video is private, or its owner only allows it on YouTube itself")
        }
        StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST => bail!("This video doesn't exist anymore"),
        _ => {}
    }
    // Only for its name. The player finds out by itself whether it works.
    let about = match response.error_for_status() {
        Ok(x) => x.json::<About>().await.ok(),
        Err(_) => None,
    };
    let title = about.map_or_else(|| "YouTube".to_string(), |x| x.title);
    #[cfg(target_os = "macos")]
    let address = crate::mac_youtube_page::get_address(&id).await?;
    #[cfg(not(target_os = "macos"))]
    let address = format!("https://www.youtube.com/embed/{id}");
    Ok(Video { id, title, address })
}

#[cfg(test)]
mod test_youtube {
    use super::{CHANNEL, get_id};

    #[test]
    fn finds_what_a_link_is_about() {
        for link in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10s",
            "https://www.youtube.com/watch?app=desktop&v=dQw4w9WgXcQ",
            "youtube.com/live/dQw4w9WgXcQ?si=abc",
            " https://youtu.be/dQw4w9WgXcQ?si=abc ",
            "https://m.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
        ] {
            assert_eq!(get_id(link).unwrap(), "dQw4w9WgXcQ", "{link}");
        }
        for channel in ["https://www.youtube.com/@SkyNews/streams", "https://www.youtube.com/channel/UCabc/live"] {
            assert_eq!(get_id(channel).unwrap_err().to_string(), CHANNEL);
        }
        for wrong in ["", "sky news", "https://example.com/watch?v=dQw4w9WgXcQ", "https://www.youtube.com/", "youtube.com/watch?v=1"] {
            assert!(get_id(wrong).is_err(), "{wrong}");
        }
    }
}
