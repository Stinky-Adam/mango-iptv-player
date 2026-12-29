//! Turns a flat playlist into films, shows and categories.

use std::collections::HashMap;

use anyhow::{Context, Result};
use rusqlite::{Transaction, TransactionBehavior, params, params_from_iter};
use serde::Serialize;

use crate::{
    media_type, sql,
    titles::{get_show_id, parse_episode},
    types::{Channel, Season},
    xtream,
};

#[derive(Debug, Serialize)]
pub struct Category {
    id: i64,
    name: String,
    count: i64,
}

#[derive(Debug, Serialize)]
pub struct Episode {
    channel: Channel,
    season: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_watched: Option<i64>,
}

struct Loose {
    id: i64,
    show: String,
    season: i64,
    episode: i64,
    image: Option<String>,
    group_id: Option<i64>,
}

/// In episodes.
const REPORT_EVERY: usize = 2000;

/// Playlists list every episode as a film of its own. Gathers them into shows with seasons.
/// Returns how many episodes were moved. Does nothing when there are none left to move.
/// Tells `report` how far it is, from 0 to 1.
pub fn organise_series(
    tx: &Transaction,
    source_id: i64,
    report: impl Fn(f64) -> Result<()>,
) -> Result<usize> {
    let loose = find_loose_episodes(tx, source_id)?;
    let mut seasons: HashMap<(i64, i64), i64> = HashMap::new();
    let mut shows: HashMap<i64, ()> = HashMap::new();
    let mut update = tx.prepare(
        "UPDATE OR REPLACE channels SET series_id = ?, season_id = ?, episode_num = ? WHERE id = ?",
    )?;
    for (place, item) in loose.iter().enumerate() {
        if place % REPORT_EVERY == 0 {
            report(place as f64 / loose.len() as f64)?;
        }
        let show_id = get_show_id(&item.show);
        if shows.insert(show_id, ()).is_none() {
            add_show(tx, source_id, show_id, item)?;
        }
        let season_id = match seasons.get(&(show_id, item.season)) {
            Some(id) => *id,
            None => {
                let season = Season {
                    id: None,
                    name: format!("Season {}", item.season),
                    season_number: item.season,
                    image: item.image.clone(),
                    series_id: show_id as u64,
                    source_id,
                };
                let id = sql::insert_season(tx, season)?;
                seasons.insert((show_id, item.season), id);
                id
            }
        };
        update.execute(params![show_id, season_id, item.episode, item.id])?;
    }
    if !loose.is_empty() {
        label_groups(tx, source_id)?;
    }
    Ok(loose.len())
}

/// Categories know what they hold, which has changed now.
pub fn label_groups(tx: &Transaction, source_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE groups SET media_type = held.kind FROM (
           SELECT group_id,
             CASE WHEN MIN(media_type) = MAX(media_type) THEN MIN(media_type) END AS kind
           FROM channels WHERE source_id = ?1 AND series_id IS NULL GROUP BY group_id
         ) AS held
         WHERE groups.id = held.group_id AND groups.source_id = ?1",
        [source_id],
    )?;
    Ok(())
}

fn find_loose_episodes(tx: &Transaction, source_id: i64) -> Result<Vec<Loose>> {
    let mut query = tx.prepare(
        "SELECT id, name, image, group_id FROM channels
         WHERE source_id = ? AND media_type = ? AND series_id IS NULL",
    )?;
    let mut rows = query.query(params![source_id, media_type::MOVIE])?;
    let mut loose = Vec::new();
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        let Some(found) = parse_episode(&name) else {
            continue;
        };
        loose.push(Loose {
            id: row.get(0)?,
            show: found.show.to_string(),
            season: found.season,
            episode: found.episode,
            image: row.get(2)?,
            group_id: row.get(3)?,
        });
    }
    Ok(loose)
}

fn add_show(tx: &Transaction, source_id: i64, show_id: i64, item: &Loose) -> Result<()> {
    let exists = tx
        .prepare_cached("SELECT 1 FROM channels WHERE source_id = ? AND media_type = ? AND url = ?")?
        .exists(params![source_id, media_type::SERIE, show_id.to_string()])?;
    if exists {
        return Ok(());
    }
    sql::insert_channel(
        tx,
        Channel {
            id: None,
            name: item.show.clone(),
            url: Some(show_id.to_string()),
            group: None,
            image: item.image.clone(),
            media_type: media_type::SERIE,
            source_id: Some(source_id),
            series_id: None,
            group_id: item.group_id,
            favorite: false,
            stream_id: None,
            tv_archive: None,
            season_id: None,
            episode_num: None,
            hidden: Some(false),
        },
    )
}

/// For playlists that were added before the app could sort them.
pub fn organise_existing() -> Result<usize> {
    let mut conn = sql::get_conn()?;
    let sources: Vec<i64> = conn
        .prepare("SELECT id FROM sources WHERE source_type IN (0, 1)")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut moved = 0;
    for source_id in sources {
        moved += organise_series(&tx, source_id, |_| Ok(()))?;
    }
    if moved > 0 {
        sql::analyze(&tx)?;
    }
    tx.commit()?;
    Ok(moved)
}

fn placeholders(count: usize) -> String {
    vec!["?"; count].join(",")
}

/// Categories that hold something of this kind, with how much.
pub fn get_categories(source_ids: Vec<i64>, media_type: u8) -> Result<Vec<Category>> {
    let query = format!(
        "SELECT g.id, g.name, COUNT(*) FROM channels c JOIN groups g ON g.id = c.group_id
         WHERE c.media_type = {media_type} AND c.series_id IS NULL AND c.hidden = 0
         AND c.url IS NOT NULL AND c.source_id IN ({}) AND {}
         GROUP BY g.id ORDER BY g.id",
        placeholders(source_ids.len()),
        sql::in_shown_group("c.")
    );
    let conn = sql::get_conn()?;
    let categories = conn
        .prepare(&query)?
        .query_map(params_from_iter(source_ids), |row| {
            Ok(Category {
                id: row.get(0)?,
                name: row.get(1)?,
                count: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(categories)
}

/// How many live channels, films and shows there are.
pub fn get_totals(source_ids: Vec<i64>) -> Result<HashMap<u8, i64>> {
    let query = format!(
        "SELECT media_type, COUNT(*) FROM channels
         WHERE series_id IS NULL AND hidden = 0 AND url IS NOT NULL AND source_id IN ({}) AND {}
         GROUP BY media_type",
        placeholders(source_ids.len()),
        sql::in_shown_group("")
    );
    let conn = sql::get_conn()?;
    let totals = conn
        .prepare(&query)?
        .query_map(params_from_iter(source_ids), |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(totals)
}

/// Every episode of a show, in order.
pub async fn get_show_episodes(show: Channel) -> Result<Vec<Episode>> {
    let series_id: i64 = show.url.as_ref().context("no url")?.parse()?;
    let source_id = show.source_id.context("no source id")?;
    // Some providers only list these when asked.
    xtream::get_episodes(show).await?;
    let conn = sql::get_conn()?;
    let episodes = conn
        .prepare(
            "SELECT c.*, s.season_number FROM channels c JOIN seasons s ON s.id = c.season_id
             WHERE c.series_id = ? AND c.source_id = ? AND c.hidden = 0
             ORDER BY s.season_number, c.episode_num, c.name",
        )?
        .query_map(params![series_id, source_id], |row| {
            Ok(Episode {
                channel: sql::row_to_channel(row)?,
                season: row.get("season_number")?,
                last_watched: row.get("last_watched")?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(episodes)
}
