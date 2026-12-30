//! What someone changed themself about a channel, film or show: its name, its picture, its TV guide, and which title on IMDb it is. It goes by the
//! playlist's own name, so it survives a refresh and counts for every copy of a channel. In the rest of the app a channel keeps the
//! playlist's name: only the page gets the other one, see `Channel` in types.rs.

use std::{
    collections::HashMap,
    sync::{LazyLock, PoisonError, RwLock},
};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::{log, media_type, sql, types::Channel};

pub const TABLE: &str = "CREATE TABLE edits (
    source_id INTEGER NOT NULL, media_type INTEGER NOT NULL, name TEXT NOT NULL,
    own_name TEXT, own_image TEXT, imdb_id TEXT, guide_key INTEGER, guide_id TEXT, guide_name TEXT,
    PRIMARY KEY (source_id, media_type, name));";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub name: Option<String>,
    pub image: Option<String>,
    pub imdb_id: Option<String>,
    pub guide: Option<GuideChoice>,
}

/// The part of a TV guide that someone chose for a channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuideChoice {
    /// Which guide: a playlist's own, or one that was added (extra_guide.rs).
    pub key: i64,
    pub id: String,
    /// What the guide calls it.
    pub name: String,
}

type Key = (i64, u8, String);

static EDITS: LazyLock<RwLock<HashMap<Key, Edit>>> = LazyLock::new(|| {
    let edits = sql::get_conn().and_then(|conn| read(&conn)).unwrap_or_else(|e| {
        log::log(format!("Failed to read what was edited: {e:#}"));
        HashMap::new()
    });
    RwLock::new(edits)
});

/// When the names in the table have changed.
pub fn reload() -> Result<()> {
    let edits = read(&*sql::get_conn()?)?;
    *EDITS.write().unwrap_or_else(PoisonError::into_inner) = edits;
    Ok(())
}

fn read(conn: &Connection) -> Result<HashMap<Key, Edit>> {
    let edits = conn
        .prepare("SELECT source_id, media_type, name, own_name, own_image, imdb_id, guide_key, guide_id, guide_name FROM edits")?
        .query_map([], |row| {
            let key = (row.get(0)?, row.get(1)?, row.get(2)?);
            let guide = match (row.get(6)?, row.get(7)?) {
                (Some(key), Some(id)) => Some(GuideChoice { key, id, name: row.get::<_, Option<String>>(8)?.unwrap_or_default() }),
                _ => None,
            };
            Ok((key, Edit { name: row.get(3)?, image: row.get(4)?, imdb_id: row.get(5)?, guide }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(edits)
}

/// Not for episodes and categories.
fn get_key(channel: &Channel) -> Option<Key> {
    let kinds = [media_type::LIVESTREAM, media_type::MOVIE, media_type::SERIE];
    // Catch-up, for example, isn't in the playlist.
    let listed = channel.id.is_none_or(|id| id > 0);
    let fits = listed && channel.series_id.is_none() && kinds.contains(&channel.media_type);
    fits.then(|| Some((channel.source_id?, channel.media_type, channel.name.clone())))?
}

pub fn get(channel: &Channel) -> Option<Edit> {
    let edits = EDITS.read().unwrap_or_else(PoisonError::into_inner);
    // Lists have many channels, and mostly nothing was edited.
    if edits.is_empty() {
        return None;
    }
    edits.get(&get_key(channel)?).cloned()
}

pub fn get_imdb_id(channel: &Channel) -> Option<String> {
    get(channel)?.imdb_id
}

pub fn get_guide(channel: &Channel) -> Option<GuideChoice> {
    get(channel)?.guide
}

/// Every channel with a chosen guide: its playlist, its name there, and what was chosen.
pub fn get_guides() -> Vec<(i64, String, GuideChoice)> {
    let edits = EDITS.read().unwrap_or_else(PoisonError::into_inner);
    edits.iter().filter_map(|((source_id, _, name), edit)| Some((*source_id, name.clone(), edit.guide.clone()?))).collect()
}

/// Something that was edited. Without an id it's no longer in the playlist.
#[derive(Debug, Serialize)]
pub struct Edited {
    channel: Channel,
    edit: Edit,
}

pub fn get_all() -> Result<Vec<Edited>> {
    let edits: Vec<(Key, Edit)> = {
        let edits = EDITS.read().unwrap_or_else(PoisonError::into_inner);
        edits.iter().map(|(key, edit)| (key.clone(), edit.clone())).collect()
    };
    let mut all = Vec::new();
    for ((source_id, media_type, name), edit) in edits {
        let channel = sql::find_by_name(source_id, media_type, &name)?;
        let channel = channel.unwrap_or_else(|| Channel { name, media_type, source_id: Some(source_id), ..Default::default() });
        all.push(Edited { channel, edit });
    }
    all.sort_by_cached_key(|x| x.edit.name.as_ref().unwrap_or(&x.channel.name).to_lowercase());
    Ok(all)
}

/// What the user sees.
pub fn get_name(channel: &Channel) -> String {
    get(channel).and_then(|x| x.name).unwrap_or_else(|| channel.name.clone())
}

/// Every name that someone thought of.
pub fn get_names(media_types: &[u8]) -> Vec<String> {
    let edits = EDITS.read().unwrap_or_else(PoisonError::into_inner);
    edits.iter().filter(|((_, kind, _), _)| media_types.contains(kind)).filter_map(|(_, edit)| edit.name.clone()).collect()
}

/// The playlist's names of what has all of these in the name that someone gave it.
pub fn find(keywords: &[String]) -> Vec<String> {
    let edits = EDITS.read().unwrap_or_else(PoisonError::into_inner);
    let wanted: Vec<String> = keywords.iter().map(|x| x.to_lowercase()).filter(|x| !x.is_empty()).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let has_all = |name: &str| {
        let name = name.to_lowercase();
        wanted.iter().all(|x| name.contains(x))
    };
    let mut names: Vec<String> =
        edits.iter().filter(|(_, edit)| edit.name.as_deref().is_some_and(has_all)).map(|((_, _, name), _)| name.clone()).collect();
    names.sort();
    names.dedup();
    names
}

/// Without anything in it, it's as it was.
pub fn save(channel: &Channel, edit: Edit) -> Result<()> {
    let tidy = |x: Option<String>| x.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    let edit = Edit {
        name: tidy(edit.name).filter(|x| *x != channel.name),
        image: tidy(edit.image),
        imdb_id: tidy(edit.imdb_id),
        guide: edit.guide.filter(|_| channel.media_type == media_type::LIVESTREAM),
    };
    let key = get_key(channel).context("Only channels, movies and series can be edited")?;
    if edit.image.as_deref().is_some_and(|x| !x.starts_with("https://") && !x.starts_with("http://")) {
        bail!("A picture needs an address that starts with https://");
    }
    let conn = sql::get_conn()?;
    write(&conn, &key, &edit)?;
    let mut edits = EDITS.write().unwrap_or_else(PoisonError::into_inner);
    match edit == Edit::default() {
        true => edits.remove(&key),
        false => edits.insert(key, edit),
    };
    Ok(())
}

fn write(conn: &Connection, (source_id, kind, name): &Key, edit: &Edit) -> Result<()> {
    if *edit == Edit::default() {
        conn.execute("DELETE FROM edits WHERE source_id = ? AND media_type = ? AND name = ?", params![source_id, kind, name])?;
    } else {
        conn.execute(
            "INSERT OR REPLACE INTO edits VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                source_id,
                kind,
                name,
                edit.name,
                edit.image,
                edit.imdb_id,
                edit.guide.as_ref().map(|x| x.key),
                edit.guide.as_ref().map(|x| &x.id),
                edit.guide.as_ref().map(|x| &x.name)
            ],
        )?;
    }
    Ok(())
}

/// When a playlist is removed.
pub fn forget_source(source_id: i64) {
    EDITS.write().unwrap_or_else(PoisonError::into_inner).retain(|(source, _, _), _| *source != source_id);
}

/// When a guide is removed, as another one can get its number.
pub fn forget_guide(key: i64) -> Result<()> {
    let mut edits = EDITS.write().unwrap_or_else(PoisonError::into_inner);
    clear_guide(&*sql::get_conn()?, key)?;
    edits.values_mut().filter(|x| x.guide.as_ref().is_some_and(|x| x.key == key)).for_each(|x| x.guide = None);
    edits.retain(|_, x| *x != Edit::default());
    Ok(())
}

fn clear_guide(conn: &Connection, key: i64) -> Result<()> {
    conn.execute("UPDATE edits SET guide_key = NULL, guide_id = NULL, guide_name = NULL WHERE guide_key = ?", [key])?;
    conn.execute("DELETE FROM edits WHERE COALESCE(own_name, own_image, imdb_id, guide_id) IS NULL", [])?;
    Ok(())
}

#[cfg(test)]
mod test_edits {
    use super::*;

    #[test]
    fn keeps_and_forgets() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(TABLE).unwrap();
        let key = (1, media_type::LIVESTREAM, "UK: SKY SP CRICKET HD".to_string());
        let edit = Edit { name: Some("Sky Sports Cricket".into()), ..Default::default() };
        write(&conn, &key, &edit).unwrap();
        assert_eq!(read(&conn).unwrap(), HashMap::from([(key.clone(), edit)]));
        write(&conn, &key, &Edit::default()).unwrap();
        assert!(read(&conn).unwrap().is_empty());
        let guide = Some(GuideChoice { key: -1, id: "cricket.uk".into(), name: "SkySp Cricket".into() });
        let both = Edit { name: Some("Cricket".into()), guide: guide.clone(), ..Default::default() };
        write(&conn, &key, &both).unwrap();
        write(&conn, &(1, media_type::LIVESTREAM, "Two".into()), &Edit { guide, ..Default::default() }).unwrap();
        clear_guide(&conn, -2).unwrap();
        assert_eq!(read(&conn).unwrap()[&key], both);
        assert_eq!(read(&conn).unwrap().len(), 2);
        clear_guide(&conn, -1).unwrap();
        assert_eq!(read(&conn).unwrap(), HashMap::from([(key, Edit { guide: None, ..both })]));
    }

    #[test]
    fn only_what_is_in_a_playlist() {
        let channel = Channel { id: Some(1), name: "One".into(), source_id: Some(1), ..Default::default() };
        assert!(get_key(&channel).is_some());
        assert!(get_key(&Channel { id: Some(-1), ..channel.clone() }).is_none());
        assert!(get_key(&Channel { series_id: Some(4), media_type: media_type::MOVIE, ..channel.clone() }).is_none());
        assert!(get_key(&Channel { media_type: media_type::GROUP, ..channel }).is_none());
    }

    #[test]
    fn page_gets_the_other_name() {
        let channel = Channel { id: Some(7), name: "SKY SP CRICKET".into(), source_id: Some(-77), ..Default::default() };
        EDITS.write().unwrap().insert(
            get_key(&channel).unwrap(),
            Edit { name: Some("Sky Sports Cricket".into()), image: Some("https://example.com/a.png".into()), ..Default::default() },
        );
        let sent = serde_json::to_value(&channel).unwrap();
        assert_eq!(sent["name"], "Sky Sports Cricket");
        assert_eq!(sent["real_name"], "SKY SP CRICKET");
        assert_eq!(sent["image"], "https://example.com/a.png");
        assert_eq!((&sent["edited"], &sent["own_image"]), (&true.into(), &true.into()));
        let back: Channel = serde_json::from_value(sent).unwrap();
        assert_eq!(back.name, "SKY SP CRICKET");
        assert_eq!(back.id, Some(7));
        assert_eq!(find(&["sports".into(), "crick".into()]), ["SKY SP CRICKET"]);
        assert!(find(&["".into()]).is_empty());
        forget_source(-77);
        let plain = serde_json::to_value(&channel).unwrap();
        assert_eq!(plain["name"], "SKY SP CRICKET");
        assert!(plain.get("edited").is_none() && plain.get("real_name").is_none());
    }
}
