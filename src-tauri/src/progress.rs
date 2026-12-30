//! How far films, episodes and recordings were watched, so they can go on from there. Kept by name and episode, as a
//! refresh gives everything another number, and a downloaded episode is the same one.

use std::collections::HashMap;

use anyhow::Result;
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{media_type, source_type, sql, types::Channel};

const FILM: u8 = 0;
const EPISODE: u8 = 1;
/// A recording, or a file that can't be recognised.
const FILE: u8 = 2;

/// Only the credits are left then, if it isn't known when they start.
const FINISHED_AT: f64 = 0.95;
/// A bit earlier than where it stopped, to get back into it.
const BACK_UP: f64 = 3.0;
/// More than fit next to each other, as some can be taken away.
const MAX_UNFINISHED: usize = 24;

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    source_id: i64,
    kind: u8,
    /// Of an episode, the name of its show.
    pub title: String,
    pub season: i64,
    pub episode: i64,
}

impl Key {
    pub fn is_episode(&self) -> bool {
        self.kind == EPISODE
    }

    /// The show that this episode belongs to.
    pub fn get_show(&self) -> Result<Channel> {
        let known = sql::get_conn()?
            .query_row(
                "SELECT * FROM channels WHERE name = ? AND media_type = 2 AND source_id = ? LIMIT 1",
                params![self.title, self.source_id],
                sql::row_to_channel,
            )
            .optional()?;
        // Of a download, the playlist may be gone.
        Ok(known.unwrap_or_else(|| Channel {
            id: None,
            name: self.title.clone(),
            url: None,
            group: None,
            image: None,
            media_type: media_type::SERIE,
            source_id: None,
            series_id: None,
            group_id: None,
            favorite: false,
            stream_id: None,
            tv_archive: None,
            season_id: None,
            episode_num: None,
            hidden: None,
        }))
    }
}

/// In whole seconds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    position: i64,
    duration: i64,
    finished: bool,
    /// Since 1970.
    updated: i64,
}

/// Looks up the keys of several at once, as those of one show have a lot in common.
#[derive(Default)]
struct Finder {
    shows: HashMap<(i64, u64), Option<String>>,
    seasons: HashMap<i64, i64>,
}

impl Finder {
    /// Nothing for live channels, and for shows as a whole.
    fn find(&mut self, conn: &Connection, channel: &Channel) -> Result<Option<Key>> {
        if channel.media_type != media_type::MOVIE {
            return Ok(None);
        }
        // Recordings and downloads, see toChannel in saved-files.component.ts
        if let Some(id) = channel.id.filter(|x| *x < -1000) {
            return find_saved(conn, -1000 - id);
        }
        let film = |kind| Key {
            source_id: channel.source_id.unwrap_or_default(),
            kind,
            title: channel.name.clone(),
            season: 0,
            episode: 0,
        };
        let (Some(series_id), Some(source_id)) = (channel.series_id, channel.source_id) else {
            return Ok(Some(film(FILM)));
        };
        let show = match self.shows.get(&(source_id, series_id)) {
            Some(show) => show.clone(),
            None => {
                let show = conn
                    // The type is written out, as the index is only for shows.
                    .prepare_cached("SELECT name FROM channels WHERE source_id = ? AND url = ? AND media_type = 2")?
                    .query_row(params![source_id, series_id.to_string()], |row| row.get(0))
                    .optional()?;
                self.shows.insert((source_id, series_id), show.clone());
                show
            }
        };
        let (Some(title), Some(season_id), Some(episode)) = (show, channel.season_id, channel.episode_num) else {
            return Ok(Some(film(FILE)));
        };
        let season = match self.seasons.get(&season_id) {
            Some(season) => *season,
            None => {
                let season = conn
                    .prepare_cached("SELECT season_number FROM seasons WHERE id = ?")?
                    .query_row([season_id], |row| row.get(0))
                    .optional()?
                    .unwrap_or(1);
                self.seasons.insert(season_id, season);
                season
            }
        };
        Ok(Some(Key { source_id, kind: EPISODE, title, season, episode }))
    }
}

fn find_saved(conn: &Connection, id: i64) -> Result<Option<Key>> {
    let file = Key { source_id: 0, kind: FILE, title: id.to_string(), season: 0, episode: 0 };
    let found = conn
        .query_row("SELECT recording, key, title, show, season, episode FROM saved_files WHERE id = ?", [id], |row| {
            Ok((
                row.get::<_, bool>(0)?,
                row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, Option<i64>>(5)?,
            ))
        })
        .optional()?;
    let Some((recording, key, title, show, season, episode)) = found else {
        return Ok(None);
    };
    // Starts with the playlist, see `get_key` in saved.rs.
    let Some(source_id) = key.split('|').next().and_then(|x| x.parse().ok()).filter(|_| !recording) else {
        return Ok(Some(file));
    };
    Ok(Some(match (show, season, episode) {
        (Some(title), Some(season), Some(episode)) => Key { source_id, kind: EPISODE, title, season, episode },
        (None, ..) => Key { source_id, kind: FILM, title, season: 0, episode: 0 },
        _ => file,
    }))
}

pub fn get_keys(channels: &[Channel]) -> Result<Vec<Option<Key>>> {
    let conn = sql::get_conn()?;
    let mut finder = Finder::default();
    channels.iter().map(|x| finder.find(&conn, x)).collect()
}

fn load(conn: &Connection, key: &Key) -> Result<Option<Progress>> {
    let progress = conn
        .prepare_cached(
            "SELECT position, duration, finished, updated FROM progress
             WHERE source_id = ? AND kind = ? AND title = ? AND season = ? AND episode = ?",
        )?
        .query_row(params![key.source_id, key.kind, key.title, key.season, key.episode], |row| {
            Ok(Progress { position: row.get(0)?, duration: row.get(1)?, finished: row.get(2)?, updated: row.get(3)? })
        })
        .optional()?;
    Ok(progress)
}

/// In the same order. Nothing for what was never watched.
pub fn get(channels: &[Channel]) -> Result<Vec<Option<Progress>>> {
    let conn = sql::get_conn()?;
    let mut finder = Finder::default();
    let mut result = Vec::with_capacity(channels.len());
    for channel in channels {
        let key = finder.find(&conn, channel)?;
        result.push(key.map(|key| load(&conn, &key)).transpose()?.flatten());
    }
    Ok(result)
}

/// Where to go on. Nothing when it wasn't watched, or completely.
pub fn get_start(key: &Key) -> Result<Option<f64>> {
    let progress = load(&*sql::get_conn()?, key)?.filter(|x| !x.finished);
    Ok(progress.map(|x| (x.position as f64 - BACK_UP).max(0.0)))
}

/// A film that wasn't watched to the end, or a show with something left to watch.
#[derive(Debug, Serialize)]
pub struct Unfinished {
    /// The film or show.
    channel: Channel,
    /// What to play of a show. Nothing when the next episode is only known after asking the provider.
    episode: Option<Channel>,
    season: i64,
    number: i64,
    /// Nothing when it's the next episode, and that wasn't started yet.
    progress: Option<Progress>,
    /// When something of it was last watched, since 1970.
    updated: i64,
}

/// An episode, and how far it was watched.
type Watched = (Key, Progress);

/// Where to go on with a show.
#[derive(Debug, PartialEq)]
struct UpNext {
    show: i64,
    episode: Option<i64>,
    season: i64,
    number: i64,
    progress: Option<Progress>,
}

/// The last one first. Films, or shows.
pub fn get_unfinished(source_ids: &[i64], media_type: u8) -> Result<Vec<Unfinished>> {
    let conn = sql::get_conn()?;
    let mut result = Vec::new();
    if media_type == media_type::SERIE {
        for (latest, furthest) in get_shows(&conn)?.into_iter().filter(|(x, _)| source_ids.contains(&x.0.source_id)) {
            if result.len() == MAX_UNFINISHED {
                break;
            }
            let updated = latest.1.updated;
            let Some(next) = find_next(&conn, latest, furthest)? else { continue };
            let Some(channel) = get_channel(&conn, next.show)? else { continue };
            let episode = next.episode.map(|id| get_channel(&conn, id)).transpose()?.flatten();
            let UpNext { season, number, progress, .. } = next;
            result.push(Unfinished { channel, episode, season, number, progress, updated });
        }
        return Ok(result);
    }
    for (key, progress) in get_watched(&conn, FILM)?.into_iter().filter(|(key, x)| !x.finished && source_ids.contains(&key.source_id)) {
        if result.len() == MAX_UNFINISHED {
            break;
        }
        if let Some(channel) = find_film(&conn, &key)?.map(|id| get_channel(&conn, id)).transpose()?.flatten() {
            let updated = progress.updated;
            result.push(Unfinished { channel, episode: None, season: 0, number: 0, progress: Some(progress), updated });
        }
    }
    Ok(result)
}

/// Of every show the episode that was watched last, and the furthest one. The show that was watched last comes first.
fn get_shows(conn: &Connection) -> Result<Vec<(Watched, Watched)>> {
    let mut shows: Vec<(Watched, Watched)> = Vec::new();
    let mut places = HashMap::new();
    for watched in get_watched(conn, EPISODE)? {
        let key = &watched.0;
        let place = *places.entry((key.source_id, key.title.clone())).or_insert(shows.len());
        match shows.get_mut(place) {
            None => shows.push((watched.clone(), watched)),
            Some((_, furthest)) if (key.season, key.episode) > (furthest.0.season, furthest.0.episode) => *furthest = watched,
            Some(_) => {}
        }
    }
    Ok(shows)
}

/// Goes on from the furthest episode. Only when nothing comes after it, someone may be watching the show again.
fn find_next(conn: &Connection, latest: Watched, furthest: Watched) -> Result<Option<UpNext>> {
    let again = latest.0 != furthest.0;
    match find_up_next(conn, furthest.0, furthest.1)? {
        None if again => find_up_next(conn, latest.0, latest.1),
        next => Ok(next),
    }
}

/// The last one first.
fn get_watched(conn: &Connection, kind: u8) -> Result<Vec<Watched>> {
    let watched = conn
        .prepare_cached(
            "SELECT source_id, title, season, episode, position, duration, finished, updated FROM progress
             WHERE kind = ? ORDER BY updated DESC",
        )?
        .query_map([kind], |row| {
            let key =
                Key { source_id: row.get(0)?, kind, title: row.get(1)?, season: row.get(2)?, episode: row.get(3)? };
            Ok((key, Progress { position: row.get(4)?, duration: row.get(5)?, finished: row.get(6)?, updated: row.get(7)? }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(watched)
}

fn get_channel(conn: &Connection, id: i64) -> Result<Option<Channel>> {
    Ok(conn.prepare_cached("SELECT * FROM channels WHERE id = ?")?.query_row([id], sql::row_to_channel).optional()?)
}

fn find_film(conn: &Connection, key: &Key) -> Result<Option<i64>> {
    let id = conn
        .prepare_cached(&format!(
            "SELECT id FROM channels
             WHERE name = ? AND source_id = ? AND media_type = 1 AND series_id IS NULL AND hidden = 0 AND {} LIMIT 1",
            sql::in_shown_group("")
        ))?
        .query_row(params![key.title, key.source_id], |row| row.get(0))
        .optional()?;
    Ok(id)
}

/// The episode itself, or the one after it when it was finished. Nothing after the last one.
fn find_up_next(conn: &Connection, key: Key, progress: Progress) -> Result<Option<UpNext>> {
    let show: Option<(i64, String, bool)> = conn
        .prepare_cached(&format!(
            "SELECT c.id, c.url, c.episodes_listed OR s.source_type != ? FROM channels c JOIN sources s ON s.id = c.source_id
             WHERE c.name = ? AND c.source_id = ? AND c.media_type = 2 AND c.hidden = 0 AND {} LIMIT 1",
            sql::in_shown_group("c.")
        ))?
        .query_row(params![source_type::XTREAM, key.title, key.source_id], |row| {
            // Playlists always have all of them, see `has_all_episodes` in sql.rs.
            Ok((row.get(0)?, row.get(1)?, row.get::<_, Option<bool>>(2)?.unwrap_or(false)))
        })
        .optional()?;
    let Some((show, url, listed)) = show else { return Ok(None) };
    let Ok(series_id) = url.parse::<i64>() else { return Ok(None) };
    if !progress.finished {
        let episode = conn
            .prepare_cached(
                "SELECT c.id FROM channels c JOIN seasons s ON s.id = c.season_id
                 WHERE c.series_id = ? AND c.source_id = ? AND s.season_number = ? AND c.episode_num = ? LIMIT 1",
            )?
            .query_row(params![series_id, key.source_id, key.season, key.episode], |row| row.get(0))
            .optional()?;
        let progress = Some(progress);
        return Ok(Some(UpNext { show, episode, season: key.season, number: key.episode, progress }));
    }
    let next: Option<(i64, i64, i64)> = conn
        .prepare_cached(
            "SELECT c.id, s.season_number, c.episode_num FROM channels c JOIN seasons s ON s.id = c.season_id
             WHERE c.series_id = ? AND c.source_id = ? AND c.hidden = 0
               AND (s.season_number, c.episode_num) > (?, ?)
             ORDER BY s.season_number, c.episode_num LIMIT 1",
        )?
        .query_row(params![series_id, key.source_id, key.season, key.episode], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?;
    // After a refresh, only the watched episodes are known until the show is opened. One further on isn't the next then.
    let direct = |season, number| (season, number) == (key.season, key.episode + 1);
    match next {
        Some((id, season, number)) if listed || direct(season, number) => {
            let progress = load(conn, &Key { season, episode: number, ..key })?.filter(|x| !x.finished);
            Ok(Some(UpNext { show, episode: Some(id), season, number, progress }))
        }
        None if listed => Ok(None),
        _ => Ok(Some(UpNext { show, episode: None, season: 0, number: 0, progress: None })),
    }
}

/// `credits` is when those start, if that is known.
fn is_finished(position: f64, duration: f64, credits: Option<f64>) -> bool {
    duration > 0.0 && (position >= duration * FINISHED_AT || credits.is_some_and(|x| position >= x))
}

/// `started` when enough of it was watched to count. Returns what is remembered now, unless that didn't change.
pub fn save(key: &Key, position: f64, duration: f64, credits: Option<f64>, started: bool) -> Result<Option<Progress>> {
    save_in(&*sql::get_conn()?, key, position, duration, credits, started)
}

fn save_in(conn: &Connection, key: &Key, position: f64, duration: f64, credits: Option<f64>, started: bool) -> Result<Option<Progress>> {
    // A short look doesn't count, unless it goes on with what was started before.
    let goes_on = || Ok::<_, anyhow::Error>(load(conn, key)?.is_some_and(|x| !x.finished && position as i64 >= x.position));
    if duration <= 0.0 || (!started && !goes_on()?) {
        return Ok(None);
    }
    let finished = is_finished(position, duration, credits);
    let progress =
        Progress { position: position as i64, duration: duration as i64, finished, updated: Utc::now().timestamp() };
    store(conn, key, &progress)?;
    Ok(Some(progress))
}

fn store(conn: &Connection, key: &Key, progress: &Progress) -> Result<()> {
    conn.prepare_cached("INSERT OR REPLACE INTO progress VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")?.execute(params![
        key.source_id,
        key.kind,
        key.title,
        key.season,
        key.episode,
        progress.position,
        progress.duration,
        progress.finished,
        progress.updated
    ])?;
    Ok(())
}

pub fn forget(channel: &Channel) -> Result<()> {
    let conn = sql::get_conn()?;
    if let Some(key) = Finder::default().find(&conn, channel)? {
        conn.execute(
            "DELETE FROM progress WHERE source_id = ? AND kind = ? AND title = ? AND season = ? AND episode = ?",
            params![key.source_id, key.kind, key.title, key.season, key.episode],
        )?;
    }
    Ok(())
}

/// Forgets it for a film or episode, or for every episode of a show. Gives the numbers of what it was forgotten for.
pub fn reset(channel: &Channel) -> Result<Vec<i64>> {
    if channel.media_type == media_type::SERIE {
        return reset_part(channel, Part { season: None, episode: None });
    }
    forget(channel)?;
    Ok(channel.id.into_iter().collect())
}

/// What can be forgotten of a show: one episode, its season, or everything.
#[derive(Debug, Serialize)]
pub struct Resettable {
    show: Channel,
    season: i64,
    /// Nothing when that episode wasn't watched itself.
    episode: Option<i64>,
    /// How many episodes were watched.
    in_season: i64,
    in_show: i64,
}

/// Without an episode it's the whole season, and without a season everything.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Part {
    season: Option<i64>,
    episode: Option<i64>,
}

/// Of an episode, or of the one of a show that was watched last, if possible in this season. Nothing for films, and for shows
/// that weren't watched.
pub fn get_resettable(channel: &Channel, season: Option<i64>) -> Result<Option<Resettable>> {
    let Some((key, watched, in_season, in_show)) = find_resettable(&*sql::get_conn()?, channel, season)? else { return Ok(None) };
    let episode = watched.then_some(key.episode);
    Ok(Some(Resettable { show: key.get_show()?, season: key.season, episode, in_season, in_show }))
}

fn find_resettable(conn: &Connection, channel: &Channel, season: Option<i64>) -> Result<Option<(Key, bool, i64, i64)>> {
    let key = if channel.media_type == media_type::SERIE {
        let source_id = channel.source_id.unwrap_or_default();
        conn.prepare("SELECT season, episode FROM progress WHERE source_id = ? AND kind = ? AND title = ? ORDER BY season = ? DESC, updated DESC LIMIT 1")?
            .query_row(params![source_id, EPISODE, channel.name, season.unwrap_or(-1)], |row| {
                Ok(Key { source_id, kind: EPISODE, title: channel.name.clone(), season: row.get(0)?, episode: row.get(1)? })
            })
            .optional()?
    } else {
        Finder::default().find(conn, channel)?.filter(Key::is_episode)
    };
    let Some(key) = key else { return Ok(None) };
    let (in_season, in_show): (i64, i64) = conn.query_row(
        "SELECT COUNT(CASE WHEN season = ? THEN 1 END), COUNT(*) FROM progress WHERE source_id = ? AND kind = ? AND title = ?",
        params![key.season, key.source_id, EPISODE, key.title],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let watched = load(conn, &key)?.is_some();
    Ok((in_show > 0).then_some((key, watched, in_season, in_show)))
}

/// Forgets a part of a show, given with the show or one of its episodes. Gives the numbers of the episodes it was forgotten for.
pub fn reset_part(channel: &Channel, part: Part) -> Result<Vec<i64>> {
    forget_part(&*sql::get_conn()?, channel, part)
}

fn forget_part(conn: &Connection, channel: &Channel, part: Part) -> Result<Vec<i64>> {
    let (source_id, title) = if channel.media_type == media_type::SERIE {
        (channel.source_id.unwrap_or_default(), channel.name.clone())
    } else {
        let Some(key) = Finder::default().find(conn, channel)?.filter(Key::is_episode) else { return Ok(vec![]) };
        (key.source_id, key.title)
    };
    conn.execute(
        "DELETE FROM progress WHERE source_id = ?1 AND kind = ?2 AND title = ?3
           AND (?4 IS NULL OR season = ?4) AND (?5 IS NULL OR episode = ?5)",
        params![source_id, EPISODE, title, part.season, part.episode],
    )?;
    // An episode without a known season counts as one of the first, see `find`.
    let mut ids: Vec<i64> = conn
        .prepare(
            "SELECT c.id FROM channels c LEFT JOIN seasons s ON s.id = c.season_id
             WHERE c.source_id = ?1
               AND c.series_id IN (SELECT CAST(url AS INTEGER) FROM channels WHERE source_id = ?1 AND name = ?2 AND media_type = 2)
               AND (?3 IS NULL OR COALESCE(s.season_number, 1) = ?3) AND (?4 IS NULL OR c.episode_num = ?4)",
        )?
        .query_map(params![source_id, title, part.season, part.episode], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    // A download has a number of its own.
    ids.extend(channel.id.filter(|x| *x < -1000));
    Ok(ids)
}

/// Whether any episode of a show was watched.
pub fn is_started(show: &Channel) -> Result<bool> {
    Ok(sql::get_conn()?
        .prepare("SELECT 1 FROM progress WHERE source_id = ? AND kind = ? AND title = ? LIMIT 1")?
        .exists(params![show.source_id, EPISODE, show.name])?)
}

/// Of a recording that was deleted or trimmed, as another one can get its number.
pub fn forget_file(id: i64) -> Result<()> {
    sql::get_conn()?
        .execute("DELETE FROM progress WHERE kind = ? AND source_id = 0 AND title = ?", params![FILE, id.to_string()])?;
    Ok(())
}

pub fn forget_all() -> Result<()> {
    sql::get_conn()?.execute("DELETE FROM progress", [])?;
    Ok(())
}

#[cfg(test)]
mod test_progress {
    use super::*;

    #[test]
    fn knows_when_it_was_finished() {
        // An episode of 45 minutes and a film of 3 hours.
        assert!(!is_finished(2560.0, 2700.0, None));
        assert!(is_finished(2565.0, 2700.0, None));
        assert!(!is_finished(10_250.0, 10_800.0, None));
        assert!(is_finished(10_260.0, 10_800.0, None));
        // The credits can start earlier, or later.
        assert!(!is_finished(2399.0, 2700.0, Some(2400.0)));
        assert!(is_finished(2400.0, 2700.0, Some(2400.0)));
        assert!(is_finished(2570.0, 2700.0, Some(2650.0)));
        assert!(!is_finished(600.0, 0.0, None));
    }

    #[test]
    fn ignores_a_short_look() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(sql::PROGRESS_TABLES_TEST).unwrap();
        let key = Key { source_id: 7, kind: FILM, title: "Heat".into(), season: 0, episode: 0 };
        let save = |position, started| save_in(&conn, &key, position, 1000.0, None, started).unwrap().map(|x| (x.position, x.finished));
        // Also after jumping ahead.
        assert_eq!(save(700.0, false), None);
        assert_eq!(save(70.0, true), Some((70, false)));
        // Going on with it counts at once, but starting it again doesn't lose the place.
        assert_eq!(save(80.0, false), Some((80, false)));
        assert_eq!(save(5.0, false), None);
        assert_eq!(save(960.0, false), Some((960, true)));
        assert_eq!(save(20.0, false), None);
        assert_eq!(load(&conn, &key).unwrap().unwrap().position, 960);
    }

    #[test]
    fn finds_it_again() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(sql::PROGRESS_TABLES_TEST).unwrap();
        let insert = |id: i64, name: &str, url: &str, kind: u8, series: Option<i64>, season: Option<i64>, episode: Option<i64>| {
            conn.execute(
                "INSERT INTO channels (id, name, url, media_type, source_id, series_id, season_id, episode_num)
                 VALUES (?, ?, ?, ?, 7, ?, ?, ?)",
                params![id, name, url, kind, series, season, episode],
            )
            .unwrap();
        };
        insert(1, "The Show", "500", 2, None, None, None);
        insert(2, "Pilot", "http://x/1.mkv", 1, Some(500), Some(9), Some(3));
        conn.execute("INSERT INTO seasons VALUES (9, 2)", []).unwrap();
        conn.execute(
            "INSERT INTO saved_files VALUES (4, 0, '7|1.mkv|Pilot', 'Pilot', 'The Show', 2, 3), (5, 1, NULL, 'BBC One', NULL, NULL, NULL)",
            [],
        )
        .unwrap();
        let channel = |id: i64, name: &str, series_id: Option<u64>| Channel {
            id: Some(id),
            name: name.into(),
            url: None,
            group: None,
            image: None,
            media_type: media_type::MOVIE,
            source_id: Some(7).filter(|_| id > 0),
            series_id,
            group_id: None,
            favorite: false,
            stream_id: None,
            tv_archive: None,
            season_id: series_id.map(|_| 9),
            episode_num: series_id.map(|_| 3),
            hidden: None,
        };
        let mut finder = Finder::default();
        let mut find = |x: &Channel| finder.find(&conn, x).unwrap().unwrap();
        let episode = find(&channel(2, "Pilot", Some(500)));
        assert_eq!((episode.title.as_str(), episode.season, episode.episode), ("The Show", 2, 3));
        // The downloaded one goes on where the other stopped.
        assert_eq!(find(&channel(-1004, "The Show – S02 E03 – Pilot", None)), episode);
        assert_eq!(find(&channel(-1005, "BBC One", None)).kind, FILE);
        assert_eq!(find(&channel(8, "Heat (1995)", None)).kind, FILM);

        let progress = Progress { position: 100, duration: 2700, finished: false, updated: 1 };
        store(&conn, &episode, &progress).unwrap();
        assert_eq!(load(&conn, &episode).unwrap(), Some(progress.clone()));
        let later = Progress { position: 200, ..progress };
        store(&conn, &episode, &later).unwrap();
        assert_eq!(load(&conn, &episode).unwrap(), Some(later));
    }

    #[test]
    fn knows_what_to_go_on_with() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(sql::PROGRESS_TABLES_TEST).unwrap();
        conn.execute_batch(
            "INSERT INTO seasons VALUES (8, 1), (9, 2);
             INSERT INTO sources VALUES (7, 2);
             INSERT INTO channels (id, name, url, media_type, source_id, series_id, season_id, episode_num, episodes_listed) VALUES
               (1, 'The Show', '500', 2, 7, NULL, NULL, NULL, 1),
               (2, 'One', 'a', 1, 7, 500, 8, 1, NULL),
               (3, 'Two', 'b', 1, 7, 500, 8, 2, NULL),
               (4, 'Three', 'c', 1, 7, 500, 9, 1, NULL),
               (5, 'Heat', 'd', 1, 7, NULL, NULL, NULL, NULL);",
        )
        .unwrap();
        let key = |kind, title: &str, season, episode| Key { source_id: 7, kind, title: title.into(), season, episode };
        let progress = |finished, updated| Progress { position: 100, duration: 2700, finished, updated };
        let up_next = || {
            let (latest, furthest) = get_shows(&conn).unwrap().remove(0);
            find_next(&conn, latest, furthest).unwrap()
        };
        let expect = |episode, season, number, progress| Some(UpNext { show: 1, episode, season, number, progress });

        store(&conn, &key(EPISODE, "The Show", 1, 1), &progress(false, 1)).unwrap();
        assert_eq!(up_next(), expect(Some(2), 1, 1, Some(progress(false, 1))));
        // The furthest one, also after looking at an earlier one again.
        store(&conn, &key(EPISODE, "The Show", 1, 2), &progress(false, 2)).unwrap();
        assert_eq!(up_next(), expect(Some(3), 1, 2, Some(progress(false, 2))));
        store(&conn, &key(EPISODE, "The Show", 1, 1), &progress(false, 3)).unwrap();
        assert_eq!(up_next(), expect(Some(3), 1, 2, Some(progress(false, 2))));
        conn.execute("DELETE FROM progress WHERE episode = 2", []).unwrap();
        // Then the next one, also in the next season.
        store(&conn, &key(EPISODE, "The Show", 1, 1), &progress(true, 2)).unwrap();
        assert_eq!(up_next(), expect(Some(3), 1, 2, None));
        store(&conn, &key(EPISODE, "The Show", 1, 2), &progress(true, 3)).unwrap();
        assert_eq!(up_next(), expect(Some(4), 2, 1, None));
        assert_eq!(get_shows(&conn).unwrap().len(), 1);
        // The provider has to say whether there is one in between.
        conn.execute("UPDATE channels SET episodes_listed = NULL", []).unwrap();
        assert_eq!(up_next(), expect(None, 0, 0, None));
        // Nothing is left after the last one.
        conn.execute("UPDATE channels SET episodes_listed = 1 WHERE id = 1", []).unwrap();
        store(&conn, &key(EPISODE, "The Show", 2, 1), &progress(true, 4)).unwrap();
        assert_eq!(up_next(), None);
        // Unless someone watches it all again.
        store(&conn, &key(EPISODE, "The Show", 1, 1), &progress(false, 5)).unwrap();
        assert_eq!(up_next(), expect(Some(2), 1, 1, Some(progress(false, 5))));

        store(&conn, &key(FILM, "Heat", 0, 0), &progress(false, 5)).unwrap();
        store(&conn, &key(FILM, "Gone", 0, 0), &progress(true, 6)).unwrap();
        let films = get_watched(&conn, FILM).unwrap();
        assert_eq!(films.iter().map(|x| x.0.title.as_str()).collect::<Vec<_>>(), ["Gone", "Heat"]);
        assert_eq!(find_film(&conn, &films[1].0).unwrap(), Some(5));
        conn.execute("UPDATE channels SET hidden = 1", []).unwrap();
        assert_eq!(find_film(&conn, &films[1].0).unwrap(), None);
    }

    #[test]
    fn forgets_a_part_of_a_show() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(sql::PROGRESS_TABLES_TEST).unwrap();
        conn.execute_batch(
            "INSERT INTO seasons VALUES (8, 1), (9, 2);
             INSERT INTO channels (id, name, url, media_type, source_id, series_id, season_id, episode_num) VALUES
               (1, 'The Show', '500', 2, 7, NULL, NULL, NULL),
               (2, 'One', 'a', 1, 7, 500, 8, 1),
               (3, 'Two', 'b', 1, 7, 500, 8, 2),
               (4, 'Three', 'c', 1, 7, 500, 9, 1),
               (5, 'Heat', 'd', 1, 7, NULL, NULL, NULL);",
        )
        .unwrap();
        let key = |title: &str, season, episode| Key { source_id: 7, kind: EPISODE, title: title.into(), season, episode };
        let watch = || {
            for (updated, (season, episode)) in [(2, 1), (1, 2), (1, 1)].into_iter().enumerate() {
                let progress = Progress { position: 100, duration: 2700, finished: false, updated: updated as i64 };
                store(&conn, &key("The Show", season, episode), &progress).unwrap();
                store(&conn, &key("Another", season, episode), &progress).unwrap();
            }
        };
        watch();
        let channel = |id: i64, name: &str, media_type, season_id: Option<i64>, episode_num| Channel {
            id: Some(id),
            name: name.into(),
            url: None,
            group: None,
            image: None,
            media_type,
            source_id: Some(7),
            series_id: season_id.map(|_| 500),
            group_id: None,
            favorite: false,
            stream_id: None,
            tv_archive: None,
            season_id,
            episode_num,
            hidden: None,
        };
        let show = channel(1, "The Show", 2, None, None);
        let [one, two, three] = [(2, 8, 1), (3, 8, 2), (4, 9, 1)].map(|(id, season, number)| channel(id, "x", 1, Some(season), Some(number)));
        let film = channel(5, "Heat", 1, None, None);
        let find = |channel, season| {
            find_resettable(&conn, channel, season).unwrap().map(|(key, watched, in_season, in_show)| {
                (key.season, key.episode, watched, in_season, in_show)
            })
        };
        let left = |title: &str| -> i64 {
            conn.query_row("SELECT COUNT(*) FROM progress WHERE title = ?", [title], |row| row.get(0)).unwrap()
        };
        let forget = |channel, season, episode| {
            let mut ids = forget_part(&conn, channel, Part { season, episode }).unwrap();
            ids.sort();
            ids
        };

        // The last one that was watched, or the last one of the season that is open. Not if nothing of that was watched.
        assert_eq!(find(&show, None), Some((1, 1, true, 2, 3)));
        assert_eq!(find(&show, Some(2)), Some((2, 1, true, 1, 3)));
        assert_eq!(find(&show, Some(5)), Some((1, 1, true, 2, 3)));
        assert_eq!(find(&two, None), Some((1, 2, true, 2, 3)));
        assert_eq!(find(&film, None), None);

        assert_eq!(forget(&two, Some(1), Some(2)), [3]);
        assert_eq!((left("The Show"), find(&two, None)), (2, Some((1, 2, false, 1, 2))));
        watch();
        assert_eq!(forget(&one, Some(1), None), [2, 3]);
        assert_eq!((left("The Show"), find(&three, None)), (1, Some((2, 1, true, 1, 1))));
        watch();
        assert_eq!(forget(&show, None, None), [2, 3, 4]);
        assert_eq!((left("The Show"), find(&show, None)), (0, None));
        // Nothing of anything else.
        assert_eq!(left("Another"), 3);
        assert_eq!(forget(&film, None, None), [0i64; 0]);
    }
}
