use std::vec;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use crate::log::log;
use crate::sort_type;
use crate::versions::LiveChannel;
use crate::types::{
    ChannelPreserve, CustomChannel, CustomChannelExtraData, EPGNotify, ExportedGroup, Group,
    IdName, Season,
};
use crate::{
    edits, media_type, source_type,
    types::{Channel, ChannelHttpHeaders, Filters, Source},
    view_type,
};
use anyhow::{Context, Result, anyhow};
use r2d2::{Pool, PooledConnection};
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::{
    OptionalExtension, Row, Transaction, TransactionBehavior, params, params_from_iter,
};
use rusqlite_migration::{M, Migrations};

const PAGE_SIZE: u8 = 60;
pub const DB_NAME: &str = "db.sqlite";
static CONN: LazyLock<Pool<SqliteConnectionManager>> = LazyLock::new(|| create_connection_pool());

pub fn get_conn() -> Result<PooledConnection<SqliteConnectionManager>> {
    CONN.try_get().context("No sqlite conns available")
}

fn create_connection_pool() -> Pool<SqliteConnectionManager> {
    // With WAL the lists keep working while a playlist is being saved.
    let manager = SqliteConnectionManager::file(get_and_create_sqlite_db_path()).with_init(|c| {
        c.busy_timeout(std::time::Duration::from_secs(20))?;
        c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
    });
    r2d2::Pool::builder().max_size(20).build(manager).unwrap()
}

fn get_and_create_sqlite_db_path() -> String {
    let mut path = crate::app_dirs::project_dirs()
        .unwrap()
        .data_dir()
        .to_owned();
    if !path.exists() {
        std::fs::create_dir_all(&path).unwrap();
    }
    path.push(DB_NAME);
    return path.to_string_lossy().to_string();
}

fn create_structure() -> Result<()> {
    let sql = get_conn()?;
    sql.execute_batch(
        r#"
CREATE TABLE "sources" (
  "id"          INTEGER PRIMARY KEY,
  "name"        varchar(100),
  "source_type" integer,
  "url"         varchar(500),
  "username"    varchar(100),
  "password"    varchar(100),
  "enabled"     integer DEFAULT 1
);

CREATE TABLE "channels" (
  "id" INTEGER PRIMARY KEY,
  "name" varchar(100),
  "image" varchar(500),
  "url" varchar(500),
  "media_type" integer,
  "source_id" integer,
  "favorite" integer,
  "series_id" integer,
  "group_id" integer,
  FOREIGN KEY (source_id) REFERENCES sources(id)
  FOREIGN KEY (group_id) REFERENCES groups(id)
);

CREATE TABLE "settings" (
  "key" VARCHAR(50) PRIMARY KEY,
  "value" VARCHAR(100)
);

CREATE TABLE "groups" (
  "id" INTEGER PRIMARY KEY,
  "name" varchar(100),
  "image" varchar(500),
  "source_id" integer,
  FOREIGN KEY (source_id) REFERENCES sources(id)
);

CREATE INDEX index_channel_name ON channels(name);
CREATE UNIQUE INDEX channels_unique ON channels(name, url);

CREATE UNIQUE INDEX index_source_name ON sources(name);
CREATE INDEX index_source_enabled ON sources(enabled);

CREATE UNIQUE INDEX index_group_unique ON groups(name, source_id);
CREATE INDEX index_group_name ON groups(name);

CREATE INDEX index_channel_source_id ON channels(source_id);
CREATE INDEX index_channel_favorite ON channels(favorite);
CREATE INDEX index_channel_series_id ON channels(series_id);
CREATE INDEX index_channel_group_id ON channels(group_id);
CREATE INDEX index_channel_media_type ON channels(media_type);

CREATE INDEX index_group_source_id ON groups(source_id);
"#,
    )?;
    Ok(())
}

fn structure_exists() -> Result<bool> {
    let sql = get_conn()?;
    let table_exists: bool = sql
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'channels' LIMIT 1",
            [],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some();
    Ok(table_exists)
}

pub fn create_or_initialize_db() -> Result<()> {
    if !structure_exists()? {
        create_structure()?;
    }
    apply_migrations()?;
    Ok(())
}

/// The version of the database that first had a list of recordings and downloads.
const SAVED_FILES_VERSION: i64 = 11;

fn apply_migrations() -> Result<()> {
    let mut sql = get_conn()?;
    let migrations = Migrations::new(vec![
        M::up(
            r#"
                DROP INDEX IF EXISTS channels_unique;
                CREATE UNIQUE INDEX channels_unique ON channels(name, url, source_id);
                CREATE TABLE IF NOT EXISTS "channel_http_headers" (
                    "id" INTEGER PRIMARY KEY,
                    "channel_id" integer,
                    "referrer" varchar(500),
                    "user_agent" varchar(500),
                    "http_origin" varchar(500),
                    "ignore_ssl" integer DEFAULT 0,
                    FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE
                );
                CREATE UNIQUE INDEX IF NOT EXISTS index_channel_http_headers_channel_id ON channel_http_headers(channel_id);
                ALTER TABLE sources ADD COLUMN use_tvg_id integer;
                UPDATE sources SET use_tvg_id = 1 WHERE source_type in (0,1);
            "#,
        ),
        M::up(
            r#"
                ALTER TABLE channels ADD COLUMN stream_id integer;
                CREATE INDEX IF NOT EXISTS index_channels_stream_id on channels(stream_id);
                CREATE TABLE IF NOT EXISTS "epg" (
                  "id" INTEGER PRIMARY KEY,
                  "epg_id" varchar(25),
                  "channel_name" varchar(100),
                  "title" varchar(100),
                  "start_timestamp" INTEGER
                );
                CREATE UNIQUE INDEX IF NOT EXISTS index_epg_epg_id on epg(epg_id);
            "#,
        ),
        M::up(
            r#"
              ALTER TABLE channels ADD COLUMN last_watched integer;
              CREATE INDEX index_channels_last_watched on channels(last_watched);

              DROP INDEX IF EXISTS channels_unique;
              DELETE FROM channels
              WHERE ROWID NOT IN (
                  SELECT MIN(ROWID)
                  FROM channels
                  GROUP BY name, source_id
              );
              CREATE UNIQUE INDEX channels_unique ON channels(name, source_id);
            "#,
        ),
        M::up(
            r#"
              ALTER TABLE channels ADD COLUMN tv_archive integer;
              CREATE INDEX index_channels_tv_archive on channels(tv_archive);
            "#,
        ),
        M::up(
            r#"
              ALTER TABLE groups
              ADD COLUMN media_type INTEGER;
              CREATE INDEX index_groups_media_type ON groups(media_type);

              ALTER TABLE channels
              ADD COLUMN season_id INTEGER;
              CREATE INDEX index_channels_season_id ON channels(season_id);

              ALTER TABLE channels
              ADD COLUMN episode_num INTEGER;
              CREATE INDEX index_channels_episode_num on channels(episode_num);

              CREATE TABLE IF NOT EXISTS "seasons" (
                "id" INTEGER PRIMARY KEY,
                "name" VARCHAR(50),
                "season_number" INTEGER,
                "series_id" INTEGER,
                "source_id" INTEGER,
                "image" varchar(200),
                FOREIGN KEY (source_id) REFERENCES sources(id) ON DELETE CASCADE
              );
              CREATE INDEX index_seasons_name ON seasons(name);
              CREATE UNIQUE INDEX unique_seasons ON seasons(season_number, series_id, source_id);
            "#,
        ),
        M::up(
            r#"
              DROP INDEX IF EXISTS channels_unique;
              CREATE UNIQUE INDEX channels_unique ON channels(name, source_id, url, series_id, season_id);
        "#,
        ),
        M::up(
            r#"
              ALTER TABLE sources ADD COLUMN user_agent varchar(500);
              ALTER TABLE sources ADD COLUMN max_streams integer;
              ALTER TABLE sources ADD COLUMN stream_user_agent varchar(500);
              ALTER TABLE channels ADD COLUMN hidden integer DEFAULT 0;
              ALTER TABLE groups ADD COLUMN hidden integer DEFAULT 0;
              CREATE INDEX index_channels_hidden ON channels(hidden);
              CREATE INDEX index_groups_hidden ON groups(hidden);
              ANALYZE;
            "#,
        ),
        M::up(
            r#"
              ALTER TABLE sources ADD COLUMN last_updated integer;
              ANALYZE;
            "#,
        ),
        M::up("ALTER TABLE channels ADD COLUMN favorite_place integer;"),
        // On a show: its episodes have been asked for since the last refresh.
        M::up("ALTER TABLE channels ADD COLUMN episodes_listed integer;"),
        // Recordings and downloads. A download has a job until it's finished.
        M::up(
            r#"
              CREATE TABLE saved_files (
                id INTEGER PRIMARY KEY,
                recording INTEGER NOT NULL,
                path TEXT NOT NULL UNIQUE,
                key TEXT,
                title TEXT NOT NULL,
                show TEXT,
                season INTEGER,
                episode INTEGER,
                image TEXT,
                created INTEGER NOT NULL,
                job TEXT,
                problem TEXT
              );
              CREATE INDEX saved_files_key ON saved_files(key);
            "#,
        ),
        // Someone chose the title, so it's shown exactly like that.
        M::up("ALTER TABLE saved_files ADD COLUMN named integer;"),
        // How far things were watched (progress.rs), and a quick way to the show of an episode.
        M::up(
            r#"
              CREATE TABLE progress (
                source_id INTEGER NOT NULL,
                kind INTEGER NOT NULL,
                title TEXT NOT NULL,
                season INTEGER NOT NULL,
                episode INTEGER NOT NULL,
                position INTEGER NOT NULL,
                duration INTEGER NOT NULL,
                finished INTEGER NOT NULL,
                updated INTEGER NOT NULL,
                PRIMARY KEY (source_id, kind, title, season, episode)
              ) WITHOUT ROWID;
              CREATE INDEX channels_shows ON channels(source_id, url) WHERE media_type = 2;
            "#,
        ),
        // When the provider added a film or show. Known after the next refresh.
        M::up(
            r#"
              ALTER TABLE channels ADD COLUMN added integer;
              CREATE INDEX channels_added ON channels(media_type, added) WHERE added IS NOT NULL;
            "#,
        ),
        // Programmes to record later (scheduled.rs).
        M::up(
            r#"
              CREATE TABLE scheduled (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source_id INTEGER NOT NULL,
                channel_name TEXT NOT NULL,
                stream_id INTEGER,
                image TEXT,
                title TEXT NOT NULL,
                start INTEGER NOT NULL,
                stop INTEGER NOT NULL,
                begun INTEGER NOT NULL DEFAULT 0,
                problem TEXT
              );
            "#,
        ),
        // A TV guide that someone added to a playlist, by link or file (extra_guide.rs).
        M::up("CREATE TABLE extra_guides (source_id INTEGER PRIMARY KEY, address TEXT NOT NULL);"),
        // Reminders can come before the start (epg.rs).
        M::up("ALTER TABLE epg ADD COLUMN minutes_before integer NOT NULL DEFAULT 0;"),
        // Names, pictures and titles that the user changed (edits.rs).
        M::up(edits::TABLE),
        // A playlist can have several added guides.
        M::up(
            r#"
              CREATE TABLE added_guides (key INTEGER PRIMARY KEY, source_id INTEGER NOT NULL, address TEXT NOT NULL);
              INSERT INTO added_guides SELECT -source_id, source_id, address FROM extra_guides;
              DROP TABLE extra_guides;
            "#,
        ),
    ]);
    let version: i64 = sql.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    migrations.to_latest(&mut sql)?;
    drop(sql);
    if version < SAVED_FILES_VERSION {
        // The app works without, so this doesn't stop it from starting.
        if let Err(e) = crate::saved::import() {
            crate::log::log(format!("Failed to list the existing recordings: {e:?}"));
        }
    }
    Ok(())
}

/// Only the columns that progress.rs uses.
#[cfg(test)]
pub const PROGRESS_TABLES_TEST: &str = "
  CREATE TABLE channels (id, name TEXT, url TEXT, media_type INTEGER, source_id INTEGER, series_id INTEGER, season_id INTEGER, episode_num INTEGER,
    hidden INTEGER DEFAULT 0, episodes_listed INTEGER, group_id INTEGER);
  CREATE TABLE groups (id INTEGER, hidden INTEGER DEFAULT 0);
  CREATE TABLE sources (id INTEGER, source_type INTEGER);
  CREATE TABLE seasons (id INTEGER, season_number INTEGER);
  CREATE TABLE saved_files (id INTEGER, recording INTEGER, key TEXT, title TEXT, show TEXT, season INTEGER, episode INTEGER);
  CREATE TABLE progress (source_id INTEGER, kind INTEGER, title TEXT, season INTEGER, episode INTEGER, position INTEGER,
    duration INTEGER, finished INTEGER, updated INTEGER, PRIMARY KEY (source_id, kind, title, season, episode)) WITHOUT ROWID;";

pub fn drop_db() -> Result<()> {
    let sql = get_conn()?;
    sql.execute_batch(
        "DROP TABLE channels; DROP TABLE groups; DROP TABLE sources; DROP TABLE settings;",
    )?;
    Ok(())
}

pub fn create_or_find_source_by_name(tx: &Transaction, source: &Source) -> Result<i64> {
    let id: Option<i64> = tx
        .query_row(
            "SELECT id FROM sources WHERE name = ?1",
            params![source.name],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = id {
        return Ok(id);
    }
    tx.execute(
    "INSERT INTO sources (name, source_type, url, username, password, use_tvg_id, user_agent, max_streams, last_updated) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    params![source.name, source.source_type.clone() as u8, source.url, source.username, source.password, source.use_tvg_id, source.user_agent, source.max_streams, chrono::Utc::now().timestamp()],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn insert_season(tx: &Transaction, season: Season) -> Result<i64> {
    tx.execute(
        r#"
        INSERT INTO seasons (name, image, series_id, season_number, source_id)
        VALUES (?, ?, ?, ?, ?)
        ON CONFLICT (series_id, season_number, source_id)
        DO UPDATE SET
          image = excluded.image,
          name = excluded.name
        "#,
        params![
            season.name,
            season.image,
            season.series_id,
            season.season_number,
            season.source_id,
        ],
    )?;
    Ok(tx.query_row(
        r#"
        SELECT id
        FROM seasons
        WHERE series_id = ?
        AND season_number = ?
        AND source_id = ?
      "#,
        params![season.series_id, season.season_number, season.source_id],
        |r| r.get(0),
    )?)
}

pub fn insert_channel(tx: &Transaction, channel: Channel) -> Result<()> {
    tx.prepare_cached(
        r#"
INSERT INTO channels (name, group_id, image, url, source_id, media_type, series_id, favorite, stream_id, tv_archive, season_id, episode_num)
VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
ON CONFLICT (name, source_id, url, series_id, season_id)
DO UPDATE SET
    url = excluded.url,
    media_type = excluded.media_type,
    stream_id = excluded.stream_id,
    image = excluded.image,
    series_id = excluded.series_id,
    tv_archive = excluded.tv_archive,
    season_id = excluded.season_id;
"#,
    )?
    .execute(params![
        channel.name,
        channel.group_id,
        channel.image,
        channel.url,
        channel.source_id,
        channel.media_type as u8,
        channel.series_id,
        channel.favorite,
        channel.stream_id,
        channel.tv_archive,
        channel.season_id,
        channel.episode_num
    ])?;
    Ok(())
}

/// When the provider added what was just inserted, since 1970.
pub fn set_added(tx: &Transaction, added: i64) -> Result<()> {
    tx.prepare_cached("UPDATE channels SET added = ? WHERE id = ?")?.execute([added, tx.last_insert_rowid()])?;
    Ok(())
}

pub fn insert_channel_headers(tx: &Transaction, headers: ChannelHttpHeaders) -> Result<()> {
    tx.execute(
        r#"
INSERT OR IGNORE INTO channel_http_headers (channel_id, referrer, user_agent, http_origin, ignore_ssl)
VALUES (?, ?, ?, ?, ?);
"#,
        params![
            headers.channel_id,
            headers.referrer,
            headers.user_agent,
            headers.http_origin,
            headers.ignore_ssl
        ],
    )?;
    Ok(())
}

fn get_or_insert_group(
    tx: &Transaction,
    group: &str,
    image: &Option<String>,
    source_id: &i64,
    media_type: u8,
) -> Result<i64> {
    let rows_changed = tx.execute(
        r#"
        INSERT OR IGNORE INTO groups (name, image, source_id, media_type)
        VALUES (?, ?, ?, ?);
        "#,
        params![group, &image, source_id, media_type],
    )?;
    if rows_changed == 0 {
        return Ok(tx.query_row(
            "SELECT id FROM groups WHERE name = ? and source_id = ?",
            params![group, source_id],
            |row| row.get::<_, i64>("id"),
        )?);
    }
    Ok(tx.last_insert_rowid())
}

pub fn set_channel_group_id(
    groups: &mut HashMap<String, i64>,
    channel: &mut Channel,
    tx: &Transaction,
    source_id: &i64,
) -> Result<()> {
    if channel.group.is_none() {
        return Ok(());
    }
    if !groups.contains_key(channel.group.as_ref().unwrap()) {
        let id = get_or_insert_group(
            tx,
            channel.group.as_ref().unwrap(),
            &channel.image,
            source_id,
            channel.media_type,
        )?;
        groups.insert(channel.group.clone().unwrap(), id);
        channel.group_id = Some(id);
    } else {
        channel.group_id = groups
            .get(channel.group.as_ref().unwrap())
            .map(|x| x.to_owned());
    }
    Ok(())
}

pub fn get_channel_headers_by_id(id: i64) -> Result<Option<ChannelHttpHeaders>> {
    let sql = get_conn()?;
    let headers = sql
        .query_row(
            "SELECT * FROM channel_http_headers WHERE channel_id = ?",
            params![id],
            row_to_channel_headers,
        )
        .optional()?;
    Ok(headers)
}

fn row_to_channel_headers(row: &Row) -> Result<ChannelHttpHeaders, rusqlite::Error> {
    Ok(ChannelHttpHeaders {
        id: row.get("id")?,
        channel_id: row.get("channel_id")?,
        http_origin: row.get("http_origin")?,
        referrer: row.get("referrer")?,
        user_agent: row.get("user_agent")?,
        ignore_ssl: row.get("ignore_ssl")?,
    })
}

pub fn get_settings() -> Result<HashMap<String, String>> {
    let sql = get_conn()?;
    let map = sql
        .prepare("SELECT key, value FROM Settings")?
        .query_map([], |row| {
            let key: String = row.get(0)?;
            let value: String = row.get(1)?;
            Ok((key, value))
        })?
        .filter_map(Result::ok)
        .collect();
    Ok(map)
}

pub fn update_settings(map: HashMap<String, Option<String>>) -> Result<()> {
    let mut sql: PooledConnection<SqliteConnectionManager> = get_conn()?;
    let tx = sql.transaction()?;
    for (key, value) in map {
        tx.execute(
            r#"
            INSERT INTO Settings (key, value)
            VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = ?2
            "#,
            params![key, value],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Episodes belong inside their show, not between the films.
fn hides_episodes(filters: &Filters) -> bool {
    filters.series_id.is_none()
        && filters.view_type != view_type::HISTORY
        && filters.view_type != view_type::FAVORITES
}

/// The history of series is what was watched of them: episodes, which are saved as films.
/// Returns the types to look for, and what else they have to be.
fn get_media_types(filters: &Filters) -> Result<(Vec<u8>, &'static str)> {
    if filters.series_id.is_some() {
        return Ok((vec![media_type::MOVIE], ""));
    }
    let types = filters.media_types.clone().context("media types not found")?;
    if filters.view_type != view_type::HISTORY {
        return Ok((types, ""));
    }
    Ok(match types.as_slice() {
        [media_type::MOVIE] => (types, "\nAND series_id IS NULL"),
        [media_type::SERIE] => (vec![media_type::MOVIE], "\nAND series_id IS NOT NULL"),
        _ => (types, ""),
    })
}

fn get_offset(filters: &Filters) -> u32 {
    filters.page.saturating_sub(1) * PAGE_SIZE as u32
}

/// A category can hold channels as well as films or shows, and is hidden for each kind apart: `groups.hidden` has a bit for each.
/// 0 is shown, and 1 is hidden for all of them, as it was before there was a choice.
const HIDDEN_FOR_ALL: i64 = 1;
const EVERY_KIND: [u8; 3] = [media_type::LIVESTREAM, media_type::MOVIE, media_type::SERIE];

fn get_kind_bits(media_types: &[u8]) -> i64 {
    media_types.iter().filter(|x| EVERY_KIND.contains(x)).fold(0, |bits, x| bits | (2 << x))
}

/// Whether a category is hidden for one of these kinds.
fn is_group_hidden(prefix: &str, media_types: &[u8]) -> String {
    format!("({prefix}hidden = {HIDDEN_FOR_ALL} OR {prefix}hidden & {} != 0)", get_kind_bits(media_types))
}

/// What `groups.hidden` becomes.
fn hide_group_for(hidden: bool, media_types: &[u8]) -> String {
    let bits = get_kind_bits(media_types);
    if hidden {
        format!("CASE hidden WHEN {HIDDEN_FOR_ALL} THEN hidden ELSE coalesce(hidden, 0) | {bits} END")
    } else {
        format!("(CASE hidden WHEN {HIDDEN_FOR_ALL} THEN {} ELSE coalesce(hidden, 0) END) & ~{bits}", get_kind_bits(&EVERY_KIND))
    }
}

/// Whether the category of a channel isn't hidden. Episodes go with the shows.
pub fn in_shown_group(prefix: &str) -> String {
    let hidden = EVERY_KIND.map(|kind| format!("SELECT id, {kind} FROM groups WHERE {}", is_group_hidden("", &[kind]))).join(" UNION ALL ");
    format!(
        "({prefix}group_id IS NULL OR ({prefix}group_id, CASE WHEN {prefix}series_id IS NULL THEN {prefix}media_type ELSE {} END) NOT IN ({hidden}))",
        media_type::SERIE
    )
}

/// The categories with something of these kinds, and those that are still empty.
fn holds_kinds(media_types: &[u8]) -> String {
    let kinds = generate_placeholders(media_types.len());
    format!(
        "(media_type IN ({kinds}) OR (media_type IS NULL AND (
            EXISTS (SELECT 1 FROM channels c WHERE c.group_id = groups.id
                AND c.series_id IS NULL AND c.media_type IN ({kinds}))
            OR NOT EXISTS (SELECT 1 FROM channels c WHERE c.group_id = groups.id))))"
    )
}

pub fn search(filters: Filters) -> Result<Vec<Channel>> {
    if filters.view_type == view_type::CATEGORIES
        && filters.group_id.is_none()
        && filters.series_id.is_none()
    {
        return search_group(filters);
    }
    if filters.view_type == view_type::HIDDEN {
        return search_hidden(filters);
    }
    if filters.series_id.is_some() && filters.season.is_none() {
        return search_series(filters);
    }
    let sql = get_conn()?;
    let hides_episodes = hides_episodes(&filters);
    let offset = get_offset(&filters);
    let (media_types, only) = get_media_types(&filters)?;
    let query = filters.query.unwrap_or("".to_string());
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };
    let own = edits::find(&keywords);
    let mut sql_query = format!(
        r#"
        SELECT * FROM CHANNELS
        WHERE ({})
        AND media_type IN ({})
        AND source_id IN ({})
        AND url IS NOT NULL
        AND hidden = 0"#,
        get_names_sql(keywords.len(), own.len()),
        generate_placeholders(media_types.len()),
        generate_placeholders(filters.source_ids.len()),
    );
    let mut baked_params = 2;
    sql_query += only;
    if filters.view_type == view_type::FAVORITES && filters.series_id.is_none() {
        sql_query += "\nAND favorite = 1";
    }

    if filters.series_id.is_some() {
        sql_query += &format!("\nAND series_id = ?");
        baked_params += 1;
    } else if filters.group_id.is_some() {
        sql_query += &format!("\nAND group_id = ?");
        baked_params += 1;
    }
    // A hidden category can still be opened itself.
    if filters.series_id.is_none() && filters.group_id.is_none() {
        sql_query += &format!("\nAND {}", in_shown_group(""));
    }
    if hides_episodes {
        sql_query += "\nAND series_id IS NULL";
    }
    if filters.season.is_some() {
        sql_query += &format!("\nAND season_id = ?");
        baked_params += 1;
    }
    let order = match filters.sort {
        sort_type::ALPHABETICAL_DESC => "DESC",
        _ => "ASC",
    };
    if filters.view_type == view_type::HISTORY {
        sql_query += "\nAND last_watched IS NOT NULL";
        sql_query += "\nORDER BY last_watched DESC";
    } else if filters.season.is_some() {
        sql_query += &format!("\nORDER BY episode_num {0}, name {0}", order)
    } else if filters.sort == sort_type::USER_DEFINED {
        if filters.view_type == view_type::FAVORITES {
            // Those that were added since are last.
            sql_query += "\nORDER BY favorite_place IS NULL, favorite_place, name, id";
        }
    } else if filters.sort != sort_type::PROVIDER {
        sql_query += &format!("\nORDER BY name {}", order);
    }
    sql_query += "\nLIMIT ?, ?";
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(
        baked_params + media_types.len() + filters.source_ids.len() + keywords.len() + own.len(),
    );
    params.extend(to_to_sql(&keywords));
    params.extend(to_to_sql(&own));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&filters.source_ids));
    if let Some(ref series_id) = filters.series_id {
        params.push(series_id);
    } else if let Some(ref group) = filters.group_id {
        params.push(group);
    }
    if let Some(ref season) = filters.season {
        params.push(season);
    }
    params.push(&offset);
    params.push(&PAGE_SIZE);
    let channels: Vec<Channel> = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), row_to_channel)?
        .filter_map(Result::ok)
        .collect();
    Ok(channels)
}

fn search_series(filters: Filters) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    let offset = get_offset(&filters);
    let query = filters.query.unwrap_or("".to_string());
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };
    let mut sql_query = format!(
        r#"
      SELECT *
      FROM seasons
      WHERE ({})
      AND source_id = ?
      AND series_id = ?
      "#,
        get_keywords_sql(keywords.len()),
    );
    let order = match filters.sort {
        sort_type::ALPHABETICAL_DESC => "DESC",
        _ => "ASC",
    };
    sql_query += &format!("\nORDER BY season_number {}", order);
    sql_query += "\nLIMIT ?, ?";
    let mut params: Vec<&dyn rusqlite::ToSql> =
        Vec::with_capacity(2 + filters.source_ids.len() + keywords.len());
    params.extend(to_to_sql(&keywords));
    params.push(filters.source_ids.first().context("no source ids")?);
    params.push(filters.series_id.as_ref().context("no series id")?);
    params.push(&offset);
    params.push(&PAGE_SIZE);
    let channels: Vec<Channel> = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), season_row_to_channel)?
        .filter_map(Result::ok)
        .collect();
    Ok(channels)
}

fn season_row_to_channel(row: &Row) -> std::result::Result<Channel, rusqlite::Error> {
    Ok(Channel {
        id: row.get("id")?,
        image: row.get("image")?,
        favorite: false,
        group: None,
        group_id: None,
        media_type: media_type::SEASON,
        name: row.get("name")?,
        series_id: row.get("series_id")?,
        season_id: None,
        source_id: None,
        stream_id: None,
        tv_archive: None,
        url: None,
        episode_num: None,
        hidden: Some(false),
    })
}

use crate::bulk_action_type;

fn get_action_params(action: u8) -> Result<(&'static str, u8)> {
    match action {
        bulk_action_type::HIDE => Ok((bulk_action_type::FIELD_HIDDEN, 1)),
        bulk_action_type::UNHIDE => Ok((bulk_action_type::FIELD_HIDDEN, 0)),
        bulk_action_type::FAVORITE => Ok((bulk_action_type::FIELD_FAVORITE, 1)),
        bulk_action_type::UNFAVORITE => Ok((bulk_action_type::FIELD_FAVORITE, 0)),
        _ => Err(anyhow!("Invalid action")),
    }
}

pub fn bulk_update(filters: Filters, action: u8) -> Result<()> {
    if filters.series_id.is_some() && filters.season.is_none() {
        return Ok(());
    }

    let (field, value) = get_action_params(action)?;

    let query = filters.query.as_deref().unwrap_or("");
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };

    if filters.view_type == view_type::CATEGORIES
        && filters.group_id.is_none()
        && filters.series_id.is_none()
    {
        return apply_bulk_categories(&filters, field, value, &keywords);
    }

    if filters.view_type == view_type::HIDDEN {
        return apply_bulk_hidden(&filters, field, value, &keywords);
    }

    apply_bulk_channels(&filters, field, value, &keywords)
}

fn apply_bulk_categories(
    filters: &Filters,
    field: &str,
    value: u8,
    keywords: &[String],
) -> Result<()> {
    if field == bulk_action_type::FIELD_FAVORITE {
        return Ok(());
    }

    let sql = get_conn()?;
    let media_types = filters
        .media_types
        .as_ref()
        .context("media types not found")?;

    let sql_query = format!(
        r#"
        UPDATE groups
        SET hidden = {}
        WHERE ({})
        AND source_id in ({})
        AND {}
        "#,
        hide_group_for(value == 1, media_types),
        get_keywords_sql(keywords.len()),
        generate_placeholders(filters.source_ids.len()),
        holds_kinds(media_types),
    );

    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();
    params.extend(to_to_sql(keywords));
    params.extend(to_to_sql(&filters.source_ids));
    params.extend(to_to_sql(media_types));
    params.extend(to_to_sql(media_types));

    sql.execute(&sql_query, params_from_iter(params))?;
    Ok(())
}

fn apply_bulk_hidden(filters: &Filters, field: &str, value: u8, keywords: &[String]) -> Result<()> {
    let sql = get_conn()?;
    let media_types = match filters.series_id.is_some() {
        true => vec![1],
        false => filters
            .media_types
            .clone()
            .context("media types not found")?,
    };

    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();

    let own = edits::find(keywords);
    let sql_query_channels = format!(
        r#"
        UPDATE channels
        SET {} = {}
        WHERE ({})
        AND media_type IN ({})
        AND source_id IN ({})
        AND url IS NOT NULL
        AND hidden = 1
        "#,
        field,
        value,
        get_names_sql(keywords.len(), own.len()),
        generate_placeholders(media_types.len()),
        generate_placeholders(filters.source_ids.len())
    );
    params.extend(to_to_sql(keywords));
    params.extend(to_to_sql(&own));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&filters.source_ids));

    sql.execute(&sql_query_channels, params_from_iter(params))?;

    if field != bulk_action_type::FIELD_FAVORITE {
        let mut params_groups: Vec<&dyn rusqlite::ToSql> = Vec::new();
        let sql_query_groups = format!(
            r#"
            UPDATE groups
            SET hidden = {}
            WHERE ({})
            AND source_id IN ({})
            AND {}
            AND {}
            "#,
            hide_group_for(value == 1, &media_types),
            get_keywords_sql(keywords.len()),
            generate_placeholders(filters.source_ids.len()),
            holds_kinds(&media_types),
            is_group_hidden("", &media_types)
        );
        params_groups.extend(to_to_sql(keywords));
        params_groups.extend(to_to_sql(&filters.source_ids));
        params_groups.extend(to_to_sql(&media_types));
        params_groups.extend(to_to_sql(&media_types));
        sql.execute(&sql_query_groups, params_from_iter(params_groups))?;
    }
    Ok(())
}

fn apply_bulk_channels(
    filters: &Filters,
    field: &str,
    value: u8,
    keywords: &[String],
) -> Result<()> {
    let sql = get_conn()?;
    let (media_types, only) = get_media_types(filters)?;

    let own = edits::find(keywords);
    let mut sql_query = format!(
        r#"
        UPDATE channels
        SET {} = {}
        WHERE ({})
        AND media_type IN ({})
        AND source_id IN ({})
        AND url IS NOT NULL
        AND hidden = 0"#,
        field,
        value,
        get_names_sql(keywords.len(), own.len()),
        generate_placeholders(media_types.len()),
        generate_placeholders(filters.source_ids.len()),
    );

    if filters.view_type == view_type::FAVORITES && filters.series_id.is_none() {
        sql_query += "\nAND favorite = 1";
    }

    if filters.series_id.is_some() {
        sql_query += "\nAND series_id = ?";
    } else if filters.group_id.is_some() {
        sql_query += "\nAND group_id = ?";
    } else {
        sql_query += &format!("\nAND {}", in_shown_group(""));
    }
    if hides_episodes(filters) {
        sql_query += "\nAND series_id IS NULL";
    }
    if filters.season.is_some() {
        sql_query += "\nAND season_id = ?";
    }

    if filters.view_type == view_type::HISTORY {
        sql_query += "\nAND last_watched IS NOT NULL";
    }
    sql_query += only;

    let mut params: Vec<&dyn rusqlite::ToSql> =
        Vec::with_capacity(media_types.len() + filters.source_ids.len() + keywords.len() + own.len() + 3);
    params.extend(to_to_sql(keywords));
    params.extend(to_to_sql(&own));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&filters.source_ids));
    if let Some(ref series_id) = filters.series_id {
        params.push(series_id);
    } else if let Some(ref group) = filters.group_id {
        params.push(group);
    }
    if let Some(ref season) = filters.season {
        params.push(season);
    }

    sql.execute(&sql_query, params_from_iter(params))?;
    Ok(())
}

fn search_hidden(filters: Filters) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    let offset = get_offset(&filters);

    let media_types = match filters.series_id.is_some() {
        true => vec![1],
        false => filters.media_types.clone().unwrap(),
    };

    let query = filters.query.unwrap_or("".to_string());
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };

    let keywords_sql = get_keywords_sql(keywords.len());
    let own = edits::find(&keywords);
    let names_sql = get_names_sql(keywords.len(), own.len());
    let media_placeholders = generate_placeholders(media_types.len());
    let source_placeholders = generate_placeholders(filters.source_ids.len());

    let sql_query = format!(
        r#"
        SELECT id, image, name, series_id, source_id, stream_id, tv_archive, url, episode_num, hidden, media_type, NULL as group_id, NULL as season_id, favorite
        FROM channels
        WHERE ({})
        AND media_type IN ({})
        AND source_id IN ({})
        AND hidden = 1
        UNION ALL
        SELECT id, image, name, NULL as series_id, source_id, NULL as stream_id, NULL as tv_archive, NULL as url, NULL as episode_num, 1 as hidden, 3 as media_type, NULL as group_id, NULL as season_id, 0 as favorite
        FROM groups
        WHERE ({})
        AND source_id IN ({})
        AND {}
        AND {}
        ORDER BY name ASC
        LIMIT ?, ?
        "#,
        names_sql,
        media_placeholders,
        source_placeholders,
        keywords_sql,
        source_placeholders,
        holds_kinds(&media_types),
        is_group_hidden("", &media_types)
    );

    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();

    // Channels params
    params.extend(to_to_sql(&keywords));
    params.extend(to_to_sql(&own));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&filters.source_ids));

    // Groups params
    params.extend(to_to_sql(&keywords));
    params.extend(to_to_sql(&filters.source_ids));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&media_types));

    params.push(&offset);
    params.push(&PAGE_SIZE);

    let channels: Vec<Channel> = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), row_to_channel)?
        .filter_map(Result::ok)
        .collect();

    Ok(channels)
}

pub fn get_group_name(id: i64) -> Result<Option<String>> {
    let sql = get_conn()?;
    let mut query = sql.prepare_cached("SELECT name FROM groups WHERE id = ?")?;
    Ok(query.query_row([id], |row| row.get(0)).optional()?)
}

/// Every live channel that isn't hidden, also not by its category, or in a playlist that is turned off. With its playlist.
pub fn get_live_names() -> Result<Vec<(i64, i64, String)>> {
    let names = get_conn()?
        .prepare(&format!(
            "SELECT id, source_id, name FROM channels
             WHERE media_type = ? AND hidden = 0 AND url IS NOT NULL
               AND source_id IN (SELECT id FROM sources WHERE enabled = 1)
               AND {}",
            in_shown_group("")
        ))?
        .query_map([media_type::LIVESTREAM], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

/// The same ones, with their category.
pub fn get_live_channels() -> Result<Vec<LiveChannel>> {
    let channels = get_conn()?
        .prepare(&format!(
            "SELECT c.id, c.source_id, c.name, g.name, c.tv_archive FROM channels c LEFT JOIN groups g ON g.id = c.group_id
             WHERE c.media_type = ? AND c.hidden = 0 AND c.url IS NOT NULL
               AND c.source_id IN (SELECT id FROM sources WHERE enabled = 1)
               AND {}",
            in_shown_group("c.")
        ))?
        .query_map([media_type::LIVESTREAM], |row| {
            Ok(LiveChannel {
                id: row.get(0)?,
                source_id: row.get(1)?,
                name: row.get(2)?,
                group: row.get(3)?,
                archive: row.get::<_, Option<bool>>(4)?.unwrap_or(false),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(channels)
}

/// Every film and show that isn't hidden, also not by its category, or in a playlist that is turned off. With its kind.
pub fn get_film_names() -> Result<Vec<(i64, String, u8)>> {
    let names = get_conn()?
        .prepare(&format!(
            "SELECT id, name, media_type FROM channels
             WHERE media_type IN (?, ?) AND series_id IS NULL AND hidden = 0 AND url IS NOT NULL
               AND source_id IN (SELECT id FROM sources WHERE enabled = 1)
               AND {}",
            in_shown_group("")
        ))?
        .query_map([media_type::MOVIE, media_type::SERIE], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

/// The films or shows that were added last. Without those in hidden categories, or from the future, as some providers say.
/// The address of a show is its number.
pub fn get_last_added(media_type: u8, limit: usize) -> Result<Vec<Channel>> {
    let channels = get_conn()?
        .prepare(&format!(
            "SELECT * FROM channels
             WHERE media_type = ? AND added IS NOT NULL AND added <= ? AND series_id IS NULL AND hidden = 0 AND url IS NOT NULL
               AND source_id IN (SELECT id FROM sources WHERE enabled = 1)
               AND {}
             ORDER BY added DESC, CAST(url AS INTEGER) DESC, id DESC LIMIT ?",
            in_shown_group("")
        ))?
        .query_map(params![media_type, chrono::Utc::now().timestamp(), limit as i64], row_to_channel)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(channels)
}

/// Leaves out the same as `get_last_added`.
pub fn get_names_added(media_type: u8, since: i64) -> Result<Vec<String>> {
    let names = get_conn()?
        .prepare(&format!(
            "SELECT name FROM channels
             WHERE media_type = ? AND added BETWEEN ? AND ? AND series_id IS NULL AND hidden = 0 AND url IS NOT NULL
               AND source_id IN (SELECT id FROM sources WHERE enabled = 1)
               AND {}",
            in_shown_group("")
        ))?
        .query_map(params![media_type, since, chrono::Utc::now().timestamp()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

/// For voice search. Not the episodes, as those are only listed on the page of their show.
pub fn get_all_names(media_types: &[u8]) -> Result<Vec<String>> {
    let names = get_conn()?
        .prepare(&format!(
            "SELECT DISTINCT name FROM channels
             WHERE media_type IN ({}) AND series_id IS NULL AND hidden = 0 AND source_id IN (SELECT id FROM sources WHERE enabled = 1) AND {}",
            generate_placeholders(media_types.len()),
            in_shown_group("")
        ))?
        .query_map(params_from_iter(media_types), |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(names.into_iter().chain(edits::get_names(media_types)).collect())
}

/// The names and logos of all TV channels.
pub fn get_logos() -> Result<Vec<(String, String)>> {
    let logos = get_conn()?
        .prepare(&format!(
            "SELECT DISTINCT name, image FROM channels WHERE media_type = {} AND image LIKE 'http%'",
            media_type::LIVESTREAM
        ))?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(logos)
}

/// The first one with this name.
pub fn find_by_name(source_id: i64, media_type: u8, name: &str) -> Result<Option<Channel>> {
    let sql = get_conn()?;
    let mut query = sql.prepare_cached("SELECT * FROM channels WHERE name = ? AND source_id = ? AND media_type = ? ORDER BY id LIMIT 1")?;
    Ok(query.query_row(params![name, source_id, media_type], row_to_channel).optional()?)
}

pub fn get_channels_by_ids(ids: &[i64]) -> Result<Vec<Channel>> {
    let query = format!(
        "SELECT * FROM channels WHERE id IN ({})",
        generate_placeholders(ids.len())
    );
    let channels = get_conn()?
        .prepare(&query)?
        .query_map(params_from_iter(ids), row_to_channel)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(channels)
}

fn to_to_sql<T: rusqlite::ToSql>(values: &[T]) -> Vec<&dyn rusqlite::ToSql> {
    values.iter().map(|x| x as &dyn rusqlite::ToSql).collect()
}

fn get_keywords_sql(size: usize) -> String {
    std::iter::repeat("name LIKE ?")
        .take(size)
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Also what the user gave a name that fits, see `edits::find`.
fn get_names_sql(keywords: usize, own: usize) -> String {
    let keywords = get_keywords_sql(keywords);
    if own == 0 { keywords } else { format!("({keywords}) OR name IN ({})", generate_placeholders(own)) }
}

fn generate_placeholders(size: usize) -> String {
    std::iter::repeat("?")
        .take(size)
        .collect::<Vec<_>>()
        .join(",")
}

pub fn series_has_episodes(series_id: u64, source_id: i64) -> Result<bool> {
    let sql = get_conn()?;
    let series_exists = sql
        .query_row(
            r#"
      SELECT 1
      FROM channels
      WHERE series_id = ? AND source_id = ?
      LIMIT 1
    "#,
            params![series_id, source_id],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some();
    Ok(series_exists)
}

/// Whether nothing has to be asked from the provider to show this one's episodes.
pub fn has_all_episodes(series_id: u64, source_id: i64) -> Result<bool> {
    let listed: Option<bool> = get_conn()?
        .query_row(
            "SELECT c.episodes_listed FROM channels c JOIN sources s ON s.id = c.source_id
             WHERE c.source_id = ? AND c.media_type = ? AND c.url = ? AND s.source_type = ?",
            params![source_id, media_type::SERIE, series_id.to_string(), source_type::XTREAM],
            |row| Ok(row.get::<_, Option<bool>>(0)?.unwrap_or(false)),
        )
        .optional()?;
    // Playlists always have all of them.
    listed.map_or_else(|| series_has_episodes(series_id, source_id), Ok)
}

pub fn get_episode_ids(tx: &Transaction, series_id: u64, source_id: i64) -> Result<HashSet<i64>> {
    let ids = tx
        .prepare("SELECT id FROM channels WHERE series_id = ? AND source_id = ?")?
        .query_map(params![series_id, source_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Call when the provider's episodes have been saved. Ones from `before` that now have another
/// address or name are replaced, and pass on that they were watched.
pub fn finish_episodes(
    tx: &Transaction,
    series_id: u64,
    source_id: i64,
    before: &HashSet<i64>,
) -> Result<()> {
    for old in before {
        let new: Option<i64> = tx
            .prepare_cached(
                "SELECT n.id, o.id FROM channels o JOIN channels n
                   ON n.source_id = o.source_id AND n.series_id = o.series_id
                   AND n.season_id = o.season_id AND n.episode_num = o.episode_num
                 WHERE o.id = ? AND n.id <> o.id ORDER BY n.id",
            )?
            .query_map([old], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?
            .into_iter()
            .find(|id| !before.contains(id));
        let Some(new) = new else { continue };
        tx.execute(
            "UPDATE channels SET (favorite, favorite_place, last_watched, hidden) =
               (SELECT favorite, favorite_place, last_watched, hidden FROM channels WHERE id = ?1)
             WHERE id = ?2",
            params![old, new],
        )?;
        tx.execute("DELETE FROM channels WHERE id = ?", [old])?;
    }
    tx.execute(
        "UPDATE channels SET episodes_listed = 1 WHERE source_id = ? AND media_type = ? AND url = ?",
        params![source_id, media_type::SERIE, series_id.to_string()],
    )?;
    Ok(())
}

/// An episode that was watched, or is a favourite or hidden.
pub struct MarkedEpisode {
    show: Option<String>,
    season: Season,
    channel: Channel,
    favorite_place: Option<i64>,
    last_watched: Option<i64>,
}

/// A login only gives episodes when their show is opened, so these would be lost in a refresh.
pub fn get_marked_episodes(tx: &Transaction, source_id: i64) -> Result<Vec<MarkedEpisode>> {
    let episodes = tx
        .prepare(
            "SELECT c.*, s.season_number, s.name AS season_name, s.image AS season_image,
               (SELECT o.name FROM channels o WHERE o.source_id = c.source_id
                AND o.media_type = ?2 AND o.url = CAST(c.series_id AS TEXT)) AS show
             FROM channels c JOIN seasons s ON s.id = c.season_id
             WHERE c.source_id = ?1 AND c.series_id IS NOT NULL
             AND (c.favorite = 1 OR c.last_watched IS NOT NULL OR c.hidden = 1)",
        )?
        .query_map(params![source_id, media_type::SERIE], |row| {
            Ok(MarkedEpisode {
                show: row.get("show")?,
                season: Season {
                    id: None,
                    name: row.get("season_name")?,
                    season_number: row.get("season_number")?,
                    image: row.get("season_image")?,
                    series_id: row.get("series_id")?,
                    source_id,
                },
                channel: row_to_channel(row)?,
                favorite_place: row.get("favorite_place")?,
                last_watched: row.get("last_watched")?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(episodes)
}

pub fn restore_marked_episodes(
    tx: &Transaction,
    source_id: i64,
    episodes: Vec<MarkedEpisode>,
) -> Result<()> {
    for MarkedEpisode { show, mut season, channel, favorite_place, last_watched } in episodes {
        // A show can have another number now.
        let number: Option<String> = tx
            .query_row(
                "SELECT url FROM channels WHERE source_id = ? AND media_type = ? AND name = ?
                 ORDER BY url <> ? LIMIT 1",
                params![source_id, media_type::SERIE, show, season.series_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(number) = number.and_then(|x| x.parse().ok()) {
            season.series_id = number;
        }
        let series_id = season.series_id;
        let season_id = insert_season(tx, season)?;
        tx.execute(
            "INSERT INTO channels (name, image, url, source_id, media_type, series_id, season_id,
               episode_num, stream_id, favorite, favorite_place, last_watched, hidden)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
            params![
                channel.name,
                channel.image,
                channel.url,
                source_id,
                channel.media_type,
                series_id,
                season_id,
                channel.episode_num,
                channel.stream_id,
                channel.favorite,
                favorite_place,
                last_watched,
                channel.hidden.unwrap_or(false)
            ],
        )?;
    }
    Ok(())
}

/// Every channel, film and show, by kind.
pub fn get_names(tx: &Transaction, source_id: i64) -> Result<HashMap<u8, HashSet<String>>> {
    let mut query = tx.prepare(
        "SELECT media_type, name FROM channels WHERE source_id = ? AND series_id IS NULL",
    )?;
    let mut rows = query.query([source_id])?;
    let mut names: HashMap<u8, HashSet<String>> = HashMap::new();
    while let Some(row) = rows.next()? {
        names.entry(row.get(0)?).or_default().insert(row.get(1)?);
    }
    Ok(names)
}

/// Turns a playlist from a link into one with the login from that link.
pub fn make_login(tx: &Transaction, source: &Source) -> Result<()> {
    tx.execute(
        "UPDATE sources SET source_type = ?, url = ?, username = ?, password = ?, use_tvg_id = NULL
         WHERE id = ?",
        params![source_type::XTREAM, source.url, source.username, source.password, source.id],
    )?;
    Ok(())
}

fn to_sql_like(query: Option<String>) -> String {
    query.map(|x| format!("%{x}%")).unwrap_or("%".to_string())
}

pub fn search_group(filters: Filters) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    let offset = get_offset(&filters);
    let query = filters.query.unwrap_or("".to_string());
    let media_types = filters.media_types.context("no media types")?;
    let keywords: Vec<String> = match filters.use_keywords {
        true => query
            .split(" ")
            .map(|f| format!("%{f}%").to_string())
            .collect(),
        false => vec![format!("%{query}%")],
    };
    let hidden = is_group_hidden("", &media_types);
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(2 + filters.source_ids.len());
    let mut sql_query = format!(
        r#"
        SELECT id, name, image, source_id, {hidden} AS hidden
        FROM groups
        WHERE ({})
        AND source_id in ({})
        AND {}
    "#,
        get_keywords_sql(keywords.len()),
        generate_placeholders(filters.source_ids.len()),
        holds_kinds(&media_types),
    );
    if !filters.with_hidden {
        sql_query += &format!("\nAND NOT {hidden}");
    }
    if filters.sort != sort_type::PROVIDER {
        let order = match filters.sort {
            sort_type::ALPHABETICAL_ASC => "ASC",
            sort_type::ALPHABETICAL_DESC => "DESC",
            _ => "ASC",
        };
        sql_query += &format!("\nORDER BY name {}", order);
    }
    sql_query += "\nLIMIT ?, ?";
    params.extend(to_to_sql(&keywords));
    params.extend(to_to_sql(&filters.source_ids));
    params.extend(to_to_sql(&media_types));
    params.extend(to_to_sql(&media_types));
    params.push(&offset);
    params.push(&PAGE_SIZE);
    let channels: Vec<Channel> = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), row_to_group)?
        .filter_map(Result::ok)
        .collect();
    Ok(channels)
}

fn row_to_group(row: &Row) -> std::result::Result<Channel, rusqlite::Error> {
    let channel = Channel {
        id: row.get("id")?,
        name: row.get("name")?,
        group: None,
        image: row.get("image")?,
        media_type: media_type::GROUP,
        url: None,
        series_id: None,
        group_id: None,
        favorite: false,
        source_id: row.get("source_id")?,
        stream_id: None,
        tv_archive: None,
        season_id: None,
        episode_num: None,
        hidden: row.get("hidden")?,
    };
    Ok(channel)
}

pub fn row_to_channel(row: &Row) -> std::result::Result<Channel, rusqlite::Error> {
    let channel = Channel {
        id: row.get("id")?,
        name: row.get("name")?,
        group_id: row.get("group_id")?,
        image: row.get("image")?,
        media_type: row.get("media_type")?,
        source_id: row.get("source_id")?,
        url: row.get("url")?,
        favorite: row.get("favorite")?,
        episode_num: row.get("episode_num")?,
        series_id: row.get("series_id")?,
        group: None,
        stream_id: row.get("stream_id")?,
        tv_archive: row.get("tv_archive")?,
        season_id: row.get("season_id")?,
        hidden: row.get("hidden")?,
    };
    Ok(channel)
}

pub fn delete_channels_by_source(tx: &Transaction, source_id: i64) -> Result<()> {
    tx.execute(
        r#"
        DELETE FROM channels
        WHERE source_id = ?
    "#,
        params![source_id.to_string()],
    )?;
    Ok(())
}

pub fn delete_seasons_by_source(tx: &Transaction, source_id: i64) -> Result<()> {
    tx.execute(
        r#"
        DELETE FROM seasons
        WHERE source_id = ?
    "#,
        params![source_id],
    )?;
    Ok(())
}

pub fn delete_groups_by_source(tx: &Transaction, source_id: i64) -> Result<()> {
    tx.execute(
        r#"
        DELETE FROM groups
        WHERE source_id = ?
    "#,
        params!(source_id),
    )?;
    Ok(())
}

pub fn delete_source(id: i64) -> Result<()> {
    // All of it or nothing, also when the app is closed halfway.
    do_tx(|tx| {
        wipe(tx, id)?;
        tx.execute("DELETE FROM progress WHERE source_id = ?", [id])?;
        tx.execute("DELETE FROM scheduled WHERE source_id = ?", [id])?;
        tx.execute("DELETE FROM added_guides WHERE source_id = ?", [id])?;
        tx.execute("DELETE FROM edits WHERE source_id = ?", [id])?;
        if tx.execute("DELETE FROM sources WHERE id = ?", [id])? != 1 {
            return Err(anyhow!("No sources were deleted"));
        }
        analyze(tx)
    })?;
    edits::forget_source(id);
    Ok(())
}

pub fn get_channel_count_by_source(id: i64) -> Result<u64> {
    let sql = get_conn()?;
    let count = sql.query_row(
        "SELECT COUNT(*) FROM channels WHERE source_id = ?",
        params![id],
        |row| row.get::<_, u64>(0),
    )?;
    Ok(count)
}

pub fn source_name_exists(name: &str) -> Result<bool> {
    let sql = get_conn()?;
    Ok(sql
        .query_row(
            r#"
    SELECT 1
    FROM sources
    WHERE name = ?1
    "#,
            [name],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some())
}

pub fn get_source_id(name: &str) -> Result<i64> {
    let sql = get_conn()?;
    Ok(sql.query_row("SELECT id FROM sources WHERE name = ?1", [name], |row| row.get(0))?)
}

pub fn favorite_channel(channel_id: i64, favorite: bool) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE channels
        SET favorite = ?1, favorite_place = NULL
        WHERE id = ?2
    "#,
        params![favorite, channel_id],
    )?;
    Ok(())
}

/// Puts the favourites in the order of `ids`. Any others that `filters` finds stay in the order
/// they have, after these.
pub fn reorder_favorites(mut ids: Vec<i64>, mut filters: Filters) -> Result<()> {
    let mut placed: HashSet<i64> = ids.iter().copied().collect();
    filters.page = 1;
    loop {
        let found = search(filters.clone())?;
        if found.is_empty() {
            break;
        }
        ids.extend(found.iter().filter_map(|x| x.id).filter(|id| placed.insert(*id)));
        filters.page += 1;
    }
    let mut sql = get_conn()?;
    let tx = sql.transaction()?;
    place_favorites(&tx, &ids)?;
    tx.commit()?;
    Ok(())
}

fn place_favorites(tx: &Transaction, ids: &[i64]) -> Result<()> {
    let mut statement = tx.prepare("UPDATE channels SET favorite_place = ?1 WHERE id = ?2")?;
    for (place, id) in ids.iter().enumerate() {
        statement.execute(params![place as i64, id])?;
    }
    Ok(())
}

pub fn hide_channel(channel_id: i64, hidden: bool) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE channels
        SET hidden = ?1
        WHERE id = ?2
    "#,
        params![hidden, channel_id],
    )?;
    Ok(())
}

/// With everything in it, for one kind.
pub fn hide_group(group_id: i64, hidden: bool, media_type: u8) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(&format!("UPDATE groups SET hidden = {} WHERE id = ?", hide_group_for(hidden, &[media_type])), [group_id])?;
    Ok(())
}

pub fn remove_last_watched(channel_id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE channels
        SET last_watched = NULL
        WHERE id = ?1
    "#,
        params![channel_id],
    )?;
    Ok(())
}

pub fn get_sources() -> Result<Vec<Source>> {
    let sql = get_conn()?;
    let sources: Vec<Source> = sql
        .prepare("SELECT * FROM sources")?
        .query_map([], row_to_source)?
        .filter_map(Result::ok)
        .collect();
    Ok(sources)
}

pub fn get_enabled_sources() -> Result<Vec<Source>> {
    let sql = get_conn()?;
    let sources: Vec<Source> = sql
        .prepare("SELECT * FROM sources WHERE enabled = 1")?
        .query_map([], row_to_source)?
        .filter_map(Result::ok)
        .collect();
    Ok(sources)
}

fn row_to_source(row: &Row) -> std::result::Result<Source, rusqlite::Error> {
    Ok(Source {
        id: row.get("id")?,
        name: row.get("name")?,
        username: row.get("username")?,
        password: row.get("password")?,
        url: row.get("url")?,
        source_type: row.get("source_type")?,
        url_origin: None,
        enabled: row.get("enabled")?,
        use_tvg_id: row.get("use_tvg_id")?,
        user_agent: row.get("user_agent")?,
        max_streams: row.get("max_streams")?,
        stream_user_agent: row.get("stream_user_agent")?,
        last_updated: row.get("last_updated")?,
    })
}

pub fn get_source_from_id(source_id: i64) -> Result<Source> {
    let sql = get_conn()?;
    Ok(sql.query_row(
        r#"
    SELECT * FROM sources where id = ?"#,
        [source_id],
        row_to_source,
    )?)
}

pub fn set_source_enabled(value: bool, source_id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE sources
        SET enabled = ?
        WHERE id = ?
    "#,
        params![value, source_id],
    )?;
    Ok(())
}

pub fn add_custom_channel(tx: &Transaction, channel: CustomChannel) -> Result<()> {
    insert_channel(tx, channel.data)?;
    if let Some(mut headers) = channel.headers {
        if channel_headers_empty(&headers) {
            return Ok(());
        }
        headers.channel_id = Some(tx.last_insert_rowid());
        insert_channel_headers(tx, headers)?;
    }
    Ok(())
}

fn channel_headers_empty(headers: &ChannelHttpHeaders) -> bool {
    return headers.ignore_ssl.is_none()
        && headers.http_origin.is_none()
        && headers.referrer.is_none()
        && headers.user_agent.is_none();
}

pub fn get_custom_source(name: String) -> Source {
    Source {
        id: None,
        name: name.to_string(),
        enabled: true,
        username: None,
        password: None,
        source_type: source_type::CUSTOM,
        url: None,
        url_origin: None,
        use_tvg_id: None,
        user_agent: None,
        max_streams: None,
        stream_user_agent: None,
        last_updated: None,
    }
}

pub fn edit_custom_channel(channel: CustomChannel) -> Result<()> {
    let mut sql = get_conn()?;
    let tx = sql.transaction()?;
    match edit_custom_channel_tx(channel, &tx) {
        Ok(_) => {
            tx.commit()?;
            Ok(())
        }
        Err(e) => {
            tx.rollback().unwrap_or_else(|e| log(format!("{:?}", e)));
            return Err(e);
        }
    }
}

fn edit_custom_channel_tx(channel: CustomChannel, tx: &Transaction) -> Result<()> {
    tx.execute(
        r#"
        UPDATE channels
        SET name = ?, image = ?, url = ?, media_type = ?, group_id = ?
        WHERE id = ?
    "#,
        params![
            channel.data.name,
            channel.data.image,
            channel.data.url,
            channel.data.media_type,
            channel.data.group_id,
            channel.data.id
        ],
    )?;
    if let Some(mut headers) = channel.headers {
        headers.channel_id = channel.data.id;
        tx.execute(
            r#"
            INSERT INTO channel_http_headers (referrer, user_agent, http_origin, ignore_ssl, channel_id)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(channel_id) DO UPDATE SET
                referrer = ?1,
                user_agent = ?2,
                http_origin = ?3,
                ignore_ssl = ?4
        "#,
            params![
                headers.referrer,
                headers.user_agent,
                headers.http_origin,
                headers.ignore_ssl,
                headers.channel_id
            ],
        )?;
    } else {
        tx.execute(
            "DELETE FROM channel_http_headers WHERE channel_id = ?",
            params![channel.data.id],
        )?;
    }
    Ok(())
}

pub fn delete_custom_channel(id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute("DELETE FROM channels WHERE id = ?", params![id])?;
    Ok(())
}

pub fn group_exists(name: &str, source_id: i64) -> Result<bool> {
    let sql = get_conn()?;
    Ok(sql
        .query_row(
            r#"
            SELECT 1
            FROM groups
            WHERE name = ? AND source_id = ?
        "#,
            params![name, source_id],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some())
}

pub fn channel_exists(name: &str, url: &str, source_id: i64) -> Result<bool> {
    let sql = get_conn()?;
    Ok(sql
        .query_row(
            r#"
            SELECT 1
            FROM channels
            WHERE name = ? AND source_id = ? AND url = ?
        "#,
            params![name, source_id, url],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some())
}

pub fn add_custom_group(tx: &Transaction, group: Group) -> Result<i64> {
    tx.execute(
        r#"
        INSERT INTO groups (name, image, source_id)
        VALUES (?, ?, ?)
    "#,
        params!(group.name, group.image, group.source_id),
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn group_auto_complete(query: Option<String>, source_id: i64) -> Result<Vec<IdName>> {
    let sql = get_conn()?;
    let groups = sql
        .prepare(
            r#"
        SELECT id, name
        FROM groups
        WHERE name LIKE ?
        AND source_id = ?
    "#,
        )?
        .query_map(params![to_sql_like(query), source_id], row_to_id_name)?
        .filter_map(Result::ok)
        .collect();
    Ok(groups)
}

fn row_to_id_name(row: &Row) -> Result<IdName, rusqlite::Error> {
    Ok(IdName {
        id: row.get("id")?,
        name: row.get("name")?,
    })
}

pub fn edit_custom_group(group: Group) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE groups
        SET name = ?, image = ?
        WHERE id = ?
    "#,
        params![group.name, group.image, group.id],
    )?;
    Ok(())
}

fn get_group_by_id(id: i64) -> Result<Option<Group>> {
    let sql = get_conn()?;
    let group: Option<Group> = sql
        .query_row(
            "SELECT * FROM groups WHERE id = ?",
            params![id],
            row_to_custom_group,
        )
        .optional()?;
    Ok(group)
}

fn row_to_custom_group(row: &Row) -> Result<Group, rusqlite::Error> {
    Ok(Group {
        id: row.get("id")?,
        name: row.get("name")?,
        image: row.get("image")?,
        source_id: row.get("source_id")?,
        hidden: row.get("hidden")?,
    })
}

pub fn get_custom_channel_extra_data(
    id: i64,
    group_id: Option<i64>,
) -> Result<CustomChannelExtraData> {
    Ok(CustomChannelExtraData {
        headers: get_channel_headers_by_id(id)?,
        group: match group_id {
            None => None,
            Some(group) => get_group_by_id(group)?,
        },
    })
}

pub fn delete_custom_group(id: i64, new_id: Option<i64>, do_channels_update: bool) -> Result<()> {
    let sql = get_conn()?;
    if do_channels_update {
        sql.execute(
            r#"
        UPDATE channels
        SET group_id = ?
        WHERE group_id = ?
    "#,
            params![new_id, id],
        )?;
    }
    sql.execute(
        r#"
        DELETE FROM groups
        WHERE id = ?
    "#,
        params![id],
    )?;
    Ok(())
}

pub fn group_not_empty(id: i64) -> Result<bool> {
    let sql = get_conn()?;
    Ok(sql
        .query_row(
            r#"
                SELECT 1
                FROM channels
                WHERE group_id = ?
            "#,
            params![id],
            |row| row.get::<_, u8>(0),
        )
        .optional()?
        .is_some())
}

pub fn get_custom_channels(group_id: Option<i64>, source_id: i64) -> Result<Vec<CustomChannel>> {
    let sql = get_conn()?;
    let mut sql_query = r#"
        SELECT c.name, c.image, c.url, c.media_type, ch.referrer, ch.user_agent, ch.http_origin, ch.ignore_ssl
        FROM channels c
        LEFT JOIN channel_http_headers ch on ch.channel_id = c.id
        WHERE source_id = ?
    "#.to_string();
    let mut params: Vec<i64> = Vec::with_capacity(2);
    params.push(source_id);
    if let Some(id) = group_id {
        sql_query.push_str("\nAND group_id = ?");
        params.push(id);
    } else {
        sql_query.push_str("\nAND group_id IS NULL");
    }
    let result = sql
        .prepare(&sql_query)?
        .query_map(params_from_iter(params), row_to_custom_channel)?
        .filter_map(Result::ok)
        .collect();
    Ok(result)
}

fn row_to_custom_channel(row: &Row) -> Result<CustomChannel, rusqlite::Error> {
    Ok(CustomChannel {
        data: Channel {
            name: row.get("name")?,
            image: row.get("image")?,
            url: row.get("url")?,
            media_type: row.get("media_type")?,
            favorite: false,
            group_id: None,
            group: None,
            id: None,
            series_id: None,
            source_id: None,
            stream_id: None,
            tv_archive: None,
            season_id: None,
            episode_num: None,
            hidden: Some(false),
        },
        headers: Some(ChannelHttpHeaders {
            http_origin: row.get("http_origin")?,
            ignore_ssl: row.get("ignore_ssl")?,
            referrer: row.get("referrer")?,
            user_agent: row.get("user_agent")?,
            channel_id: None,
            id: None,
        }),
    })
}

fn get_groups_by_source_id(id: i64) -> Result<Vec<Group>> {
    let sql = get_conn()?;
    let result = sql
        .prepare(
            r#"
        SELECT *
        FROM groups
        WHERE source_id = ?
    "#,
        )?
        .query_map(params![id], row_to_custom_group)?
        .filter_map(Result::ok)
        .collect();
    Ok(result)
}

pub fn get_custom_groups(source_id: i64) -> Result<Vec<ExportedGroup>> {
    let groups = get_groups_by_source_id(source_id)?;
    let mut export: Vec<ExportedGroup> = Vec::new();
    for group in groups {
        export.push(ExportedGroup {
            group: Group {
                name: group.name,
                image: group.image,
                source_id: None,
                id: None,
                hidden: Some(false),
            },
            channels: get_custom_channels(group.id, source_id)?,
        });
    }
    Ok(export)
}

pub fn do_tx<F, T>(f: F) -> Result<T>
where
    F: FnOnce(&Transaction) -> Result<T>,
{
    let mut sql = get_conn()?;
    let tx = sql.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = f(&tx)?;
    tx.commit()?;
    Ok(result)
}

pub fn update_source(source: Source) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
        UPDATE sources
        SET username = ?, password = ?, url = ?, use_tvg_id = ?, user_agent = ?, max_streams = ?, stream_user_agent = ?
        WHERE id = ?"#,
        params![
            source.username,
            source.password,
            source.url,
            source.use_tvg_id,
            source.user_agent,
            source.max_streams,
            source.stream_user_agent,
            source.id
        ],
    )?;
    Ok(())
}

pub fn count_channels_by_media_type(
    tx: &Transaction,
    source_id: i64,
) -> Result<HashMap<u8, usize>> {
    let counts = tx
        .prepare(
            r#"
              SELECT media_type, COUNT(*)
              FROM channels
              WHERE source_id = ?
              AND series_id IS NULL
              GROUP BY media_type
            "#,
        )?
        .query_map(params![source_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<HashMap<u8, usize>, rusqlite::Error>>()?;
    Ok(counts)
}

pub fn wipe(tx: &Transaction, id: i64) -> Result<()> {
    delete_seasons_by_source(tx, id)?;
    delete_channels_by_source(tx, id)?;
    delete_groups_by_source(tx, id)?;
    Ok(())
}

pub fn clean_epgs() -> Result<()> {
    let sql = get_conn()?;
    sql.execute_batch(
        r#"
          DELETE FROM epg
          WHERE start_timestamp < strftime('%s', 'now')
        "#,
    )?;
    Ok(())
}

/// Also changes the one there was.
pub fn add_epg(epg: EPGNotify) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        "INSERT OR REPLACE INTO epg (epg_id, channel_name, title, start_timestamp, minutes_before) VALUES (?,?,?,?,?)",
        params![epg.epg_id, epg.channel_name, epg.title, epg.start_timestamp, epg.minutes_before],
    )?;
    Ok(())
}

pub fn remove_epg(epg_id: String) -> Result<()> {
    let sql = get_conn()?;
    sql.execute("DELETE FROM epg WHERE epg_id = ?", params![epg_id])?;
    Ok(())
}

pub fn get_epgs() -> Result<Vec<EPGNotify>> {
    let sql = get_conn()?;
    let epgs = sql
        .prepare("SELECT * FROM epg")?
        .query_map(params![], row_to_epg)?
        .filter_map(Result::ok)
        .collect();
    Ok(epgs)
}

fn row_to_epg(row: &Row) -> Result<EPGNotify, rusqlite::Error> {
    Ok(EPGNotify {
        epg_id: row.get("epg_id")?,
        channel_name: row.get("channel_name")?,
        start_timestamp: row.get("start_timestamp")?,
        title: row.get("title")?,
        minutes_before: row.get("minutes_before")?,
    })
}

/// `episodes` when these are listed again by the time everything is restored.
pub fn get_preserve(
    tx: &Transaction,
    source_id: i64,
    episodes: bool,
) -> Result<Vec<ChannelPreserve>> {
    let mut channels: Vec<ChannelPreserve> = tx
        .prepare(
            r#"
              SELECT c.name, c.favorite, c.favorite_place, c.last_watched, c.hidden, c.media_type, g.name AS group_name,
                (SELECT COUNT(*) FROM channels o
                 WHERE o.name = c.name AND o.source_id = c.source_id
                 AND o.media_type = c.media_type AND o.group_id IS c.group_id
                 AND o.id < c.id) AS place
              FROM channels c
              LEFT JOIN groups g ON g.id = c.group_id
              WHERE (c.favorite = 1 OR c.last_watched IS NOT NULL OR c.hidden = 1)
              AND (c.series_id IS NULL OR ?2)
              AND c.source_id = ?1
            "#,
        )?
        .query_map(params![source_id, episodes], row_to_channel_preserve)?
        .filter_map(Result::ok)
        .collect();

    let groups: Vec<ChannelPreserve> = tx
        .prepare(
            r#"
              SELECT name, hidden
              FROM groups
              WHERE hidden != 0
              AND source_id = ?
            "#,
        )?
        .query_map(params![source_id], row_to_group_preserve)?
        .filter_map(Result::ok)
        .collect();

    channels.extend(groups);
    Ok(channels)
}

fn row_to_channel_preserve(row: &Row) -> Result<ChannelPreserve, rusqlite::Error> {
    Ok(ChannelPreserve {
        name: row.get("name")?,
        favorite: row.get("favorite")?,
        favorite_place: row.get("favorite_place")?,
        last_watched: row.get("last_watched")?,
        hidden: row.get("hidden")?,
        hidden_kinds: None,
        is_group: false,
        media_type: row.get("media_type")?,
        group: row.get("group_name")?,
        place: row.get("place")?,
    })
}

fn row_to_group_preserve(row: &Row) -> Result<ChannelPreserve, rusqlite::Error> {
    Ok(ChannelPreserve {
        name: row.get("name")?,
        hidden: Some(true),
        hidden_kinds: row.get("hidden")?,
        favorite: false,
        favorite_place: None,
        last_watched: None,
        is_group: true,
        media_type: None,
        group: None,
        place: 0,
    })
}

pub fn restore_preserve(
    tx: &Transaction,
    source_id: i64,
    preserve: Vec<ChannelPreserve>,
) -> Result<()> {
    for item in preserve {
        if item.is_group {
            tx.execute(
                r#"
                  UPDATE groups
                  SET hidden = ?
                  WHERE name = ?
                  AND source_id = ?
                "#,
                params![item.hidden_kinds.unwrap_or(item.hidden.unwrap_or(false) as i64), item.name, source_id],
            )?;
        } else {
            tx.execute(
                r#"
                  UPDATE channels
                  SET favorite = ?1, last_watched = ?2, hidden = ?3, favorite_place = ?9
                  WHERE name = ?4
                  AND source_id = ?5
                  AND (?6 IS NULL OR id = (
                    SELECT c.id FROM channels c
                    LEFT JOIN groups g ON g.id = c.group_id
                    WHERE c.name = ?4 AND c.source_id = ?5 AND c.media_type = ?6
                    ORDER BY g.name IS NOT ?7, (
                      SELECT COUNT(*) FROM channels o
                      WHERE o.name = c.name AND o.source_id = c.source_id
                      AND o.media_type = c.media_type AND o.group_id IS c.group_id
                      AND o.id < c.id
                    ) <> ?8, c.id
                    LIMIT 1
                  ))
                "#,
                params![
                    item.favorite,
                    item.last_watched,
                    item.hidden.unwrap_or(false),
                    item.name,
                    source_id,
                    item.media_type,
                    item.group,
                    item.place,
                    item.favorite_place
                ],
            )?;
        }
    }
    Ok(())
}

pub fn analyze(tx: &Transaction) -> Result<()> {
    tx.execute("ANALYZE;", params![])?;
    Ok(())
}

pub fn add_last_watched(id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
          UPDATE channels
          SET last_watched = strftime('%s', 'now')
          WHERE id = ?
        "#,
        params![id],
    )?;
    sql.execute(
        r#"
		  UPDATE channels
          SET last_watched = NULL
          WHERE last_watched IS NOT NULL
		  AND id NOT IN (
				SELECT id
				FROM channels
				WHERE last_watched IS NOT NULL
				ORDER BY last_watched DESC
				LIMIT 36
		  )
        "#,
        params![],
    )?;
    Ok(())
}

pub fn clear_history() -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        r#"
          UPDATE channels
          SET last_watched = NULL
          WHERE last_watched IS NOT NULL
        "#,
        params![],
    )?;
    Ok(())
}

/// The rest of the season and the seasons after it. Not everything of very long shows, as Windows
/// limits how much can be handed to a player.
pub fn find_all_episodes_after(channel: &Channel) -> Result<Vec<Channel>> {
    let sql = get_conn()?;
    let episodes = sql
        .prepare(
            r#"
        SELECT c.* FROM channels c
        JOIN seasons s ON s.id = c.season_id
        JOIN seasons current ON current.id = ?1
        WHERE c.series_id = ?2
        AND c.source_id = ?3
        AND c.url IS NOT NULL
        AND (s.season_number, c.episode_num) > (current.season_number, ?4)
        ORDER BY s.season_number, c.episode_num
        LIMIT 50
      "#,
        )?
        .query_map(
            params![channel.season_id, channel.series_id, channel.source_id, channel.episode_num],
            row_to_channel,
        )?
        .filter_map(Result::ok)
        .collect();
    Ok(episodes)
}

pub fn update_source_last_updated(source_id: i64) -> Result<()> {
    let sql = get_conn()?;
    sql.execute(
        "UPDATE sources SET last_updated = ? WHERE id = ?",
        params![chrono::Utc::now().timestamp(), source_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod test_sql {
    use super::*;

    const CHANNELS: &str = "
        INSERT INTO groups (id, name, source_id) VALUES (1, 'UK', 1), (2, 'Backup', 1);
        INSERT INTO channels (name, media_type, group_id, source_id) VALUES
          ('One', 0, 1, 1), ('One', 0, 2, 1), ('One', 0, 2, 1), ('One', 1, NULL, 1), ('Two', 0, 1, 1);";

    fn get_favorites(tx: &Transaction) -> Vec<i64> {
        tx.prepare("SELECT id FROM channels WHERE favorite = 1 ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn restores_only_the_same_channel() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE groups (id INTEGER PRIMARY KEY, name, source_id, hidden DEFAULT 0);
             CREATE TABLE channels (id INTEGER PRIMARY KEY, name, media_type INTEGER, group_id INTEGER,
               source_id INTEGER, series_id, favorite DEFAULT 0, favorite_place INTEGER, last_watched, hidden DEFAULT 0);",
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        for favorite in 1..=5 {
            tx.execute_batch("DELETE FROM channels; DELETE FROM groups;").unwrap();
            tx.execute_batch(CHANNELS).unwrap();
            tx.execute("UPDATE channels SET favorite = 1 WHERE id = ?", [favorite]).unwrap();
            place_favorites(&tx, &[99, favorite]).unwrap();
            let preserve = get_preserve(&tx, 1, true).unwrap();
            tx.execute_batch("DELETE FROM channels; DELETE FROM groups;").unwrap();
            tx.execute_batch(CHANNELS).unwrap();
            restore_preserve(&tx, 1, preserve).unwrap();
            assert_eq!(get_favorites(&tx), [favorite]);
            let place: i64 = tx
                .query_row("SELECT favorite_place FROM channels WHERE favorite = 1", [], |row| row.get(0))
                .unwrap();
            assert_eq!(place, 1);
        }

        // It moved to another category.
        let mut preserve = get_preserve(&tx, 1, true).unwrap();
        preserve[0].group = Some("Gone".into());
        tx.execute("UPDATE channels SET favorite = 0", []).unwrap();
        restore_preserve(&tx, 1, preserve).unwrap();
        assert_eq!(get_favorites(&tx), [5]);

        // Files from Fred TV only have names.
        let old = r#"[{"name": "One", "favorite": true, "last_watched": null, "hidden": false}]"#;
        restore_preserve(&tx, 1, serde_json::from_str(old).unwrap()).unwrap();
        assert_eq!(get_favorites(&tx), [1, 2, 3, 4, 5]);
    }

    #[test]
    fn watched_episodes_survive_a_refresh() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE channels (id INTEGER PRIMARY KEY, name, image, url, source_id INTEGER, media_type INTEGER,
               group_id INTEGER, series_id INTEGER, season_id INTEGER, episode_num INTEGER, stream_id INTEGER, tv_archive,
               favorite DEFAULT 0, favorite_place INTEGER, last_watched INTEGER, hidden DEFAULT 0, episodes_listed INTEGER);
             CREATE TABLE seasons (id INTEGER PRIMARY KEY, name, season_number INTEGER, series_id INTEGER, source_id INTEGER, image);
             CREATE UNIQUE INDEX unique_seasons ON seasons(season_number, series_id, source_id);
             INSERT INTO seasons VALUES (1, 'Season 2', 2, 700, 1, NULL);
             INSERT INTO channels (name, url, source_id, media_type) VALUES ('Show', '700', 1, 2);
             INSERT INTO channels (name, url, source_id, media_type, series_id, season_id, episode_num, last_watched)
             VALUES ('Show S02 E05', 'old5', 1, 1, 700, 1, 5, 1234), ('Show S02 E06', 'old6', 1, 1, 700, 1, 6, NULL);",
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        let marked = get_marked_episodes(&tx, 1).unwrap();
        assert_eq!(marked.len(), 1);
        // The show has another number now.
        tx.execute_batch(
            "DELETE FROM channels; DELETE FROM seasons;
             INSERT INTO channels (name, url, source_id, media_type) VALUES ('Show', '42', 1, 2);",
        )
        .unwrap();
        restore_marked_episodes(&tx, 1, marked).unwrap();
        let before = get_episode_ids(&tx, 42, 1).unwrap();
        assert_eq!(before.len(), 1);
        // The provider has other names and addresses for the same episodes.
        tx.execute_batch(
            "INSERT INTO channels (name, url, source_id, media_type, series_id, season_id, episode_num)
             SELECT 'Five', 'new5', 1, 1, 42, id, 5 FROM seasons UNION ALL
             SELECT 'Six', 'new6', 1, 1, 42, id, 6 FROM seasons;",
        )
        .unwrap();
        finish_episodes(&tx, 42, 1, &before).unwrap();
        let episodes: Vec<(String, Option<i64>)> = tx
            .prepare("SELECT name, last_watched FROM channels WHERE series_id = 42 ORDER BY name")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(episodes, [("Five".into(), Some(1234)), ("Six".into(), None)]);
    }

    /// A category called Sport with a channel, a film and a show with an episode.
    #[test]
    fn hides_what_is_in_a_category() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE groups (id INTEGER PRIMARY KEY, name, source_id, media_type INTEGER, hidden INTEGER DEFAULT 0);
             CREATE TABLE channels (name, media_type INTEGER, group_id INTEGER, series_id INTEGER);
             INSERT INTO groups (id, name, source_id) VALUES (1, 'Sport', 1);
             INSERT INTO groups (id, name, source_id, media_type) VALUES (2, 'News', 1, 0);
             INSERT INTO channels VALUES ('channel', 0, 1, NULL), ('film', 1, 1, NULL), ('show', 2, 1, NULL), ('episode', 1, 1, 42),
               ('news', 0, 2, NULL), ('loose', 0, NULL, NULL);",
        )
        .unwrap();
        let gone = || -> String {
            conn.prepare(&format!("SELECT name FROM channels WHERE NOT {}", in_shown_group("")))
                .unwrap()
                .query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .map(Result::unwrap)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let hide = |hidden: bool, kinds: &[u8]| {
            conn.execute(&format!("UPDATE groups SET hidden = {} WHERE id = 1", hide_group_for(hidden, kinds)), []).unwrap();
        };
        let is_hidden = |kinds: &[u8]| -> bool {
            conn.query_row(&format!("SELECT {} FROM groups WHERE id = 1", is_group_hidden("", kinds)), [], |row| row.get(0)).unwrap()
        };
        assert_eq!(gone(), "");
        hide(true, &[0]);
        hide(true, &[0]);
        assert_eq!(gone(), "channel");
        assert!(is_hidden(&[0]) && !is_hidden(&[1]) && !is_hidden(&[2]));
        // The episodes go with the shows, not with the films.
        hide(true, &[2]);
        assert_eq!(gone(), "channel show episode");
        hide(false, &[0]);
        assert_eq!(gone(), "show episode");
        hide(false, &[2]);
        assert_eq!(gone(), "");
        // From before there was a choice.
        conn.execute("UPDATE groups SET hidden = 1 WHERE id = 1", []).unwrap();
        assert_eq!(gone(), "channel film show episode");
        hide(true, &[0]);
        assert_eq!(gone(), "channel film show episode");
        hide(false, &[1]);
        assert_eq!(gone(), "channel show episode");
    }

    #[test]
    fn hidden_categories_survive_a_refresh() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE groups (id INTEGER PRIMARY KEY, name, source_id, hidden INTEGER DEFAULT 0);
             CREATE TABLE channels (id INTEGER PRIMARY KEY, name, media_type INTEGER, group_id INTEGER,
               source_id INTEGER, series_id, favorite DEFAULT 0, favorite_place INTEGER, last_watched, hidden DEFAULT 0);",
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        let add = "INSERT INTO groups (name, source_id) VALUES ('UK', 1), ('Backup', 1), ('Old', 1)";
        tx.execute(add, []).unwrap();
        tx.execute("UPDATE groups SET hidden = 4 WHERE name = 'UK'", []).unwrap();
        tx.execute("UPDATE groups SET hidden = 1 WHERE name = 'Old'", []).unwrap();
        let preserve = get_preserve(&tx, 1, true).unwrap();
        tx.execute("DELETE FROM groups", []).unwrap();
        tx.execute(add, []).unwrap();
        restore_preserve(&tx, 1, preserve).unwrap();
        let read = || -> Vec<i64> {
            tx.prepare("SELECT hidden FROM groups ORDER BY id").unwrap().query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect()
        };
        assert_eq!(read(), [4, 0, 1]);
        // Files from before.
        let old = r#"[{"name": "Backup", "favorite": false, "last_watched": null, "hidden": true, "is_group": true}]"#;
        restore_preserve(&tx, 1, serde_json::from_str(old).unwrap()).unwrap();
        assert_eq!(read(), [4, 1, 1]);
    }
}
