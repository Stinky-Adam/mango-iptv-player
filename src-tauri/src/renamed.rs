//! A provider can write all its movies and shows differently from one day to the next: "Heat - 1995" becomes "Heat (1995)". What is
//! remembered about them goes by name, so at a refresh it moves to the new one. Only when the old name is gone, and only to the same title and year.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use rusqlite::{Transaction, params};

use crate::{
    media_type,
    sql::MarkedEpisode,
    titles::{Identity, identify},
    types::ChannelPreserve,
};

/// The new name of each old one, by kind.
type Renamed = HashMap<(u8, String), String>;

/// Call when the new list is saved, and before `preserved` and `episodes` are put back.
pub fn carry_over(tx: &Transaction, source_id: i64, preserved: &mut [ChannelPreserve], episodes: &mut [MarkedEpisode]) -> Result<()> {
    let mut names = get_remembered(tx, source_id)?;
    names.extend(preserved.iter().filter(|x| !x.is_group).filter_map(|x| Some((x.media_type?, x.name.clone()))));
    names.extend(episodes.iter().filter_map(|x| Some((media_type::SERIE, x.show.clone()?))));
    names.retain(|(kind, _)| [media_type::MOVIE, media_type::SERIE].contains(kind));
    let renamed = find(tx, source_id, names)?;

    for item in preserved.iter_mut().filter(|x| !x.is_group) {
        if let Some(new) = item.media_type.and_then(|kind| renamed.get(&(kind, item.name.clone()))) {
            item.name = new.clone();
        }
    }
    for show in episodes.iter_mut().filter_map(|x| x.show.as_mut()) {
        if let Some(new) = renamed.get(&(media_type::SERIE, show.clone())) {
            *show = new.clone();
        }
    }
    for ((kind, old), new) in &renamed {
        // What is there under the new name already is newer, so that stays. The kinds in `progress` are 0 for a movie and 1 for an episode.
        tx.execute(
            "UPDATE OR IGNORE progress SET title = ?1 WHERE source_id = ?2 AND kind = ?3 AND title = ?4",
            params![new, source_id, kind - media_type::MOVIE, old],
        )?;
        tx.execute(
            "UPDATE OR IGNORE edits SET name = ?1 WHERE source_id = ?2 AND media_type = ?3 AND name = ?4",
            params![new, source_id, kind, old],
        )?;
        // A download shares its progress with the movie or episode in the playlist, by these names.
        let column = if *kind == media_type::SERIE { "show" } else { "title" };
        tx.execute(
            &format!(
                "UPDATE saved_files SET {column} = ?1
                 WHERE recording = 0 AND key LIKE ?2 || '|%' AND {column} = ?3 AND (show IS NOT NULL) = ?4"
            ),
            params![new, source_id, old, *kind == media_type::SERIE],
        )?;
    }
    Ok(())
}

/// Every movie and show that something is kept about outside the list itself.
fn get_remembered(tx: &Transaction, source_id: i64) -> Result<HashSet<(u8, String)>> {
    let names = tx
        .prepare(
            "SELECT kind + 1, title FROM progress WHERE source_id = ?1 AND kind IN (0, 1)
             UNION SELECT media_type, name FROM edits WHERE source_id = ?1
             UNION SELECT CASE WHEN show IS NULL THEN 1 ELSE 2 END, COALESCE(show, title) FROM saved_files
               WHERE recording = 0 AND key LIKE ?1 || '|%'",
        )?
        .query_map([source_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

fn find(tx: &Transaction, source_id: i64, mut names: HashSet<(u8, String)>) -> Result<Renamed> {
    // Also episodes, as playlists from a link keep those by their own name.
    let mut statement = tx.prepare("SELECT media_type, name, series_id IS NULL FROM channels WHERE source_id = ? ORDER BY id")?;
    let listed: Vec<(u8, String, bool)> =
        statement.query_map([source_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    for (kind, name, _) in &listed {
        names.remove(&(*kind, name.clone()));
    }
    if names.is_empty() {
        return Ok(Renamed::new());
    }
    let mut titles: HashMap<(u8, Identity), &String> = HashMap::new();
    for (kind, name, _) in listed.iter().filter(|x| x.2 && x.0 != media_type::LIVESTREAM) {
        titles.entry((*kind, identify(name))).or_insert(name);
    }
    Ok(names
        .into_iter()
        .filter_map(|(kind, old)| {
            let new = titles.get(&(kind, identify(&old)))?.to_string();
            Some(((kind, old), new))
        })
        .collect())
}

#[cfg(test)]
mod test_renamed {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn follows_another_way_of_writing() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::sql::PROGRESS_TABLES_TEST).unwrap();
        conn.execute_batch(crate::edits::TABLE).unwrap();
        conn.execute_batch(
            "INSERT INTO channels (id, name, media_type, source_id) VALUES
               (1, 'Heat (1995)', 1, 7), (2, 'The Odyssey (2026) (2026)', 1, 7), (3, 'Dune (2021)', 1, 7), (4, 'Same - 2020', 1, 7),
               (5, 'Same (2020)', 1, 7), (6, 'Peep Show (2003)', 2, 7), (7, 'Alien - 1979', 1, 7);
             INSERT INTO progress VALUES
               (7, 0, 'Heat - 1995', 0, 0, 100, 900, 0, 1), (7, 0, 'The Odyssey (2026)', 0, 0, 85, 900, 0, 1),
               (7, 0, 'Dune - 1984', 0, 0, 200, 900, 0, 1), (7, 0, 'Same - 2020', 0, 0, 300, 900, 0, 1),
               (7, 1, 'Peep Show - 2003', 1, 5, 400, 900, 0, 1), (8, 0, 'Alien (1979)', 0, 0, 500, 900, 0, 1);
             INSERT INTO edits (source_id, media_type, name, own_name) VALUES (7, 1, 'Heat - 1995', 'My Heat');
             INSERT INTO saved_files VALUES (1, 0, '7|1.mkv|Heat - 1995', 'Heat - 1995', NULL, NULL, NULL),
               (2, 0, '7|2.mkv|Dream Job', 'Dream Job', 'Peep Show - 2003', 1, 5), (3, 1, '7|3|Heat - 1995', 'Heat - 1995', NULL, NULL, NULL);",
        )
        .unwrap();
        let favorite = |name: &str, kind: u8| -> ChannelPreserve {
            serde_json::from_value(serde_json::json!({ "name": name, "favorite": true, "media_type": kind })).unwrap()
        };
        let mut preserved = [favorite("Heat - 1995", 1), favorite("Alien (1979)", 1), favorite("Same - 2020", 1), favorite("Heat - 1995", 0)];

        let tx = conn.transaction().unwrap();
        carry_over(&tx, 7, &mut preserved, &mut []).unwrap();
        assert_eq!(preserved.map(|x| x.name), ["Heat (1995)", "Alien - 1979", "Same - 2020", "Heat - 1995"]);
        let get = |query: &str| -> Vec<String> {
            tx.prepare(query).unwrap().query_map([], |row| row.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        // Not to another year, nor when the old name is still there, nor in another playlist.
        assert_eq!(
            get("SELECT title FROM progress ORDER BY position"),
            ["The Odyssey (2026) (2026)", "Heat (1995)", "Dune - 1984", "Same - 2020", "Peep Show (2003)", "Alien (1979)"]
        );
        assert_eq!(get("SELECT name FROM edits"), ["Heat (1995)"]);
        // A recording is only called like that.
        assert_eq!(get("SELECT title FROM saved_files ORDER BY id"), ["Heat (1995)", "Dream Job", "Heat - 1995"]);
        assert_eq!(get("SELECT show FROM saved_files WHERE show IS NOT NULL"), ["Peep Show (2003)"]);
    }
}
