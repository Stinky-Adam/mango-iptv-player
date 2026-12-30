use crate::{
    popular, source_type, sql,
    types::{EPGNotify, Source},
};
use anyhow::Result;
use chrono::Utc;
use serde::Serialize;

pub const DAY: i64 = 24 * 60 * 60;

/// What the greeting on the home page can tell about.
#[derive(Serialize, Debug)]
pub struct News {
    /// When the playlist that is the furthest behind was refreshed.
    refreshed: Option<i64>,
    /// How many can be refreshed.
    playlists: usize,
    /// The first one that is still to come.
    reminder: Option<EPGNotify>,
    /// Movies that the provider added since yesterday.
    added_today: usize,
    added_this_week: usize,
}

pub fn get_news() -> Result<News> {
    let now = Utc::now().timestamp();
    let (refreshed, playlists) = get_oldest_refresh(&sql::get_sources()?);
    let mut reminders = sql::get_epgs()?;
    reminders.retain(|x| x.start_timestamp > now);
    Ok(News {
        refreshed,
        playlists,
        reminder: reminders.into_iter().min_by_key(|x| x.start_timestamp),
        added_today: popular::get_added_movies(now - DAY)?.len(),
        added_this_week: popular::get_added_movies(now - 7 * DAY)?.len(),
    })
}

/// Files and lists of your own aren't refreshed, and don't count.
fn get_oldest_refresh(sources: &[Source]) -> (Option<i64>, usize) {
    let refreshable: Vec<_> = sources
        .iter()
        .filter(|x| x.enabled && [source_type::M3U_LINK, source_type::XTREAM].contains(&x.source_type))
        .collect();
    (refreshable.iter().filter_map(|x| x.last_updated).min(), refreshable.len())
}

#[cfg(test)]
mod test_home {
    use super::get_oldest_refresh;
    use crate::{source_type, types::Source};
    use serde_json::json;

    fn playlist(source_type: u8, enabled: bool, last_updated: Option<i64>) -> Source {
        serde_json::from_value(json!({
            "name": "Test", "source_type": source_type, "enabled": enabled, "last_updated": last_updated,
        }))
        .unwrap()
    }

    #[test]
    fn tells_about_the_playlist_that_is_the_furthest_behind() {
        let sources = [
            playlist(source_type::XTREAM, true, Some(300)),
            playlist(source_type::M3U_LINK, true, Some(200)),
            playlist(source_type::XTREAM, false, Some(100)),
            playlist(source_type::M3U, true, Some(50)),
        ];
        assert_eq!(get_oldest_refresh(&sources), (Some(200), 2));
        assert_eq!(get_oldest_refresh(&sources[3..]), (None, 0));
        assert_eq!(get_oldest_refresh(&[playlist(source_type::XTREAM, true, None)]), (None, 1));
    }
}
