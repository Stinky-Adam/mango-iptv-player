//! Things that can be fetched again: the TV guide and details about films and shows.
//! In files of their own, so the favourites and playlists stay small and safe, and so that saving
//! a large guide never keeps a film page waiting.

use std::sync::LazyLock;

use anyhow::{Context, Result};
use r2d2::{Pool, PooledConnection};
use r2d2_sqlite::SqliteConnectionManager;
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};

use crate::app_dirs;

type Conns = Pool<SqliteConnectionManager>;
type Conn = PooledConnection<SqliteConnectionManager>;

static GUIDE: LazyLock<Result<Conns>> = LazyLock::new(|| {
    open(
        "guide.sqlite",
        "CREATE TABLE IF NOT EXISTS programmes (
           source_id INTEGER, guide_id TEXT, start INTEGER, stop INTEGER,
           title TEXT, description TEXT,
           PRIMARY KEY (source_id, guide_id, start)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS guide_channels (
           source_id INTEGER, name TEXT, stream_id INTEGER, guide_id TEXT, archive INTEGER,
           UNIQUE (source_id, name, guide_id)
         );
         CREATE TABLE IF NOT EXISTS catch_up (
           source_id INTEGER, stream_id INTEGER, days INTEGER,
           PRIMARY KEY (source_id, stream_id)
         );
         CREATE TABLE IF NOT EXISTS guide_codes (
           source_id INTEGER, name TEXT, guide_id TEXT,
           PRIMARY KEY (source_id, name, guide_id)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS guide_lists (
           source_id INTEGER, guide_id TEXT, name TEXT,
           PRIMARY KEY (source_id, guide_id)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS guide_updates (source_id INTEGER PRIMARY KEY, updated INTEGER);",
    )
});

static DETAILS: LazyLock<Result<Conns>> = LazyLock::new(|| {
    open(
        "details.sqlite",
        // Nothing is used for that long, and TMDB allows 6 months.
        "CREATE TABLE IF NOT EXISTS details (name TEXT PRIMARY KEY, data TEXT, saved INTEGER);
         DELETE FROM details WHERE saved < unixepoch() - 90 * 86400;",
    )
});

fn open(name: &str, tables: &str) -> Result<Conns> {
    let folder = app_dirs::project_dirs()?.cache_dir().to_owned();
    std::fs::create_dir_all(&folder)?;
    let manager = SqliteConnectionManager::file(folder.join(name))
        .with_init(|c| c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;"));
    let pool = Pool::builder().max_size(6).build(manager)?;
    pool.get()?.execute_batch(tables)?;
    Ok(pool)
}

fn get(pool: &Result<Conns>) -> Result<Conn> {
    let pool = pool.as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))?;
    pool.get().context("The cache is busy")
}

pub fn get_guide() -> Result<Conn> {
    get(&GUIDE)
}

pub fn get_details() -> Result<Conn> {
    get(&DETAILS)
}

/// What was kept with `remember`, unless it's older than `keep_for` says, in seconds.
pub fn recall<T: DeserializeOwned>(name: &str, keep_for: impl Fn(&T) -> i64) -> Result<Option<T>> {
    let saved: Option<(String, i64)> = get_details()?
        .prepare_cached("SELECT data, saved FROM details WHERE name = ?")?
        .query_row([name], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((data, saved)) = saved else {
        return Ok(None);
    };
    let value: T = serde_json::from_str(&data)?;
    Ok((Utc::now().timestamp() - saved < keep_for(&value)).then_some(value))
}

pub fn remember<T: Serialize>(name: &str, value: &T) -> Result<()> {
    get_details()?.execute(
        "INSERT OR REPLACE INTO details VALUES (?, ?, ?)",
        params![name, serde_json::to_string(value)?, Utc::now().timestamp()],
    )?;
    Ok(())
}
