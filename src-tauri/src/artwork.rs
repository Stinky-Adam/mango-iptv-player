//! Wide pictures of films and shows, to put their title on. The provider's (from TMDB) are often better than Cinemeta's, but both sometimes have the
//! title in them already, and it would be there twice.

use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::{cache, details, edits, log::log, types::Channel};

const KEEP_FOR: i64 = 30 * 24 * 60 * 60;
/// How long the provider is left alone after "too many requests".
const REST: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Serialize, Deserialize)]
pub struct Artwork {
    picture: String,
    /// The title is part of the picture.
    titled: bool,
}

/// The provider's, or else this one of Cinemeta. Preferably without a title in it.
pub async fn get(channel: Channel, other: Option<String>) -> Result<Option<Artwork>> {
    // The provider's is of the wrong one, if another title was chosen.
    let chosen = edits::get_imdb_id(&channel).is_some();
    let key = format!("artwork:{}:{chosen}:{}", channel.media_type, channel.name);
    if let Some(known) = cache::recall(&key, |_: &Artwork| KEEP_FOR)? {
        return Ok(Some(known));
    }
    let provided = if chosen { Ok(Default::default()) } else { ask_provider(&channel).await };
    let mut failed = provided.is_err();
    if let Err(e) = &provided {
        log(format!("No picture from the provider: {e:#}"));
    }
    let provided = provided.ok().and_then(|x| x.background);
    let mut found: Option<Artwork> = None;
    for address in [provided, other].into_iter().flatten() {
        let (picture, sharp) = get_sizes(&address);
        let data = match details::get_picture(&sharp).await {
            Ok(data) => data,
            Err(e) => {
                log(format!("No wide picture: {e:#}"));
                failed = true;
                continue;
            }
        };
        let titled = tokio::task::spawn_blocking(move || has_text(&data)).await?;
        if !titled || found.is_none() {
            found = Some(Artwork { picture, titled });
        }
        if !titled {
            break;
        }
    }
    // Otherwise it tries again the next time.
    if let Some(found) = found.as_ref().filter(|_| !failed) {
        cache::remember(&key, found)?;
    }
    Ok(found)
}

/// One title at a time: a whole row at once is more than providers accept.
async fn ask_provider(channel: &Channel) -> Result<details::Details> {
    static RESTS_UNTIL: Mutex<Option<Instant>> = Mutex::const_new(None);
    let mut rests_until = RESTS_UNTIL.lock().await;
    if rests_until.is_some_and(|x| Instant::now() < x) {
        bail!("it's left alone for a while");
    }
    let answer = details::get_from_provider(channel).await;
    if answer.as_ref().is_err_and(|e| e.to_string().contains("429")) {
        *rests_until = Some(Instant::now() + REST);
    }
    answer
}

/// To show it, and to read it: small letters are missed in a small picture. Cinemeta's sizes can be different pictures, so there it's the same one.
fn get_sizes(address: &str) -> (String, String) {
    const TMDB: &str = "https://image.tmdb.org/t/p/";
    if let Some((_, file)) = address.strip_prefix(TMDB).and_then(|x| x.split_once('/')) {
        return (format!("{TMDB}w780/{file}"), format!("{TMDB}w1280/{file}"));
    }
    (address.to_string(), address.to_string())
}

/// Read by Windows itself, on this PC. If that isn't possible, the picture is taken for one without.
#[cfg(windows)]
fn has_text(picture: &[u8]) -> bool {
    use windows::{
        Graphics::Imaging::BitmapDecoder,
        Media::Ocr::OcrEngine,
        Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    };
    let read = || -> windows::core::Result<bool> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(picture)?;
        writer.StoreAsync()?.join()?;
        stream.Seek(0)?;
        let bitmap = BitmapDecoder::CreateAsync(&stream)?.join()?.GetSoftwareBitmapAsync()?.join()?;
        Ok(!OcrEngine::TryCreateFromUserProfileLanguages()?.RecognizeAsync(&bitmap)?.join()?.Text()?.is_empty())
    };
    read().unwrap_or_else(|e| {
        log(format!("Couldn't look for text in a picture: {e}"));
        false
    })
}

/// shortcut: titles that are in the picture show twice, until the Mac reads them too (Vision's VNRecognizeTextRequest)
#[cfg(not(windows))]
fn has_text(_: &[u8]) -> bool {
    false
}

#[cfg(test)]
mod test_artwork {
    use super::*;

    #[test]
    fn asks_for_the_right_sizes() {
        let sizes = get_sizes("https://image.tmdb.org/t/p/original/a.jpg");
        assert_eq!(sizes, ("https://image.tmdb.org/t/p/w780/a.jpg".into(), "https://image.tmdb.org/t/p/w1280/a.jpg".into()));
        assert_eq!(get_sizes("https://x/a.jpg"), ("https://x/a.jpg".into(), "https://x/a.jpg".into()));
    }

    /// The social preview has the app's name on it, and the tray's mango no text.
    #[cfg(windows)]
    #[test]
    fn finds_text_in_a_picture() {
        assert!(has_text(include_bytes!("../../screenshots/social-preview.jpg")));
        assert!(!has_text(include_bytes!("../icons/tray-32.png")));
    }
}
