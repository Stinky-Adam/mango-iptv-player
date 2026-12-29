//! Everything the app knows in one file: playlists with their logins, favourites, history and settings.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags};

use crate::{app_dirs, sql};

/// Waits here until the app starts again, as the data can't be replaced while it's in use.
const RESTORE_NAME: &str = "restore.sqlite";
/// What the app had before a backup was put back.
const REPLACED_NAME: &str = "before-restore.sqlite";
/// SQLite keeps the newest changes next to the file itself.
const SUFFIXES: [&str; 3] = ["", "-wal", "-shm"];
const CLOSING_TIME: Duration = Duration::from_secs(10);
const RETRY_EVERY: Duration = Duration::from_millis(100);

pub fn create(path: &str) -> Result<()> {
    let path = Path::new(path);
    // So an older backup is only replaced by one that is complete.
    let unfinished = path.with_extension("unfinished");
    remove(&unfinished)?;
    sql::get_conn()?
        .execute("VACUUM INTO ?1", [unfinished.to_string_lossy()])
        .context("Couldn't write the backup")?;
    fs::rename(&unfinished, path)?;
    Ok(())
}

/// Puts a backup back the next time that the app starts.
pub fn request_restore(path: &str) -> Result<()> {
    check(Path::new(path), get_version(&*sql::get_conn()?)?)?;
    fs::copy(path, get_folder()?.join(RESTORE_NAME))?;
    Ok(())
}

/// Call before the data is opened.
pub fn finish_restore() -> Result<()> {
    replace(&get_folder()?)
}

/// Removes all data, also what was replaced by a backup. Call before it is opened.
pub fn delete_data() -> Result<()> {
    let folder = get_folder()?;
    [sql::DB_NAME, REPLACED_NAME, RESTORE_NAME, crate::vpn::FILE_NAME].iter().try_for_each(|name| remove(&folder.join(name)))
}

fn replace(folder: &Path) -> Result<()> {
    let restore = folder.join(RESTORE_NAME);
    if !restore.exists() {
        return Ok(());
    }
    let (current, replaced) = (folder.join(sql::DB_NAME), folder.join(REPLACED_NAME));
    remove(&replaced)?;
    let result = move_data(&current, &replaced).and_then(|()| move_file(&restore, &current));
    if result.is_err() {
        // Better the old data than none.
        move_data(&replaced, &current)?;
    }
    result
}

fn move_data(from: &Path, to: &Path) -> Result<()> {
    for suffix in SUFFIXES {
        let file = add_suffix(from, suffix);
        if file.exists() {
            move_file(&file, &add_suffix(to, suffix))?;
        }
    }
    Ok(())
}

/// After a restart, the app that is closing can still have its data open for a moment.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    keep_trying(|| fs::rename(from, to)).with_context(|| format!("Couldn't move {}", from.display()))
}

fn keep_trying(action: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    let started = Instant::now();
    loop {
        match action() {
            Err(_) if started.elapsed() < CLOSING_TIME => std::thread::sleep(RETRY_EVERY),
            result => return result,
        }
    }
}

fn check(path: &Path, newest: i64) -> Result<()> {
    let backup = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    for table in ["sources", "channels", "groups", "settings"] {
        backup
            .prepare(&format!("SELECT 1 FROM {table} LIMIT 1"))
            .context("This isn't a Mango IPTV Player backup")?;
    }
    ensure!(get_version(&backup)? <= newest, "This backup is from a newer version of Mango IPTV Player");
    let state: String = backup.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    ensure!(state == "ok", "This backup is damaged");
    Ok(())
}

fn get_version(connection: &Connection) -> Result<i64> {
    Ok(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

fn remove(database: &Path) -> Result<()> {
    for path in SUFFIXES.map(|suffix| add_suffix(database, suffix)) {
        if path.exists() {
            // The app that is closing may still have it open.
            keep_trying(|| fs::remove_file(&path)).with_context(|| format!("Couldn't remove {}", path.display()))?;
        }
    }
    Ok(())
}

fn add_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(suffix);
    path.into()
}

fn get_folder() -> Result<PathBuf> {
    Ok(app_dirs::project_dirs()?.data_dir().to_owned())
}

#[cfg(test)]
mod test_backup {
    use super::*;

    fn database(path: &Path, name: &str) -> Connection {
        let connection = Connection::open(path).unwrap();
        connection
            .execute_batch(&format!(
                "PRAGMA journal_mode = WAL; PRAGMA user_version = 3;
                 CREATE TABLE sources (name); CREATE TABLE channels (id); CREATE TABLE groups (id);
                 CREATE TABLE settings (key); INSERT INTO sources VALUES ('{name}');"
            ))
            .unwrap();
        connection
    }

    fn get_name(path: &Path) -> String {
        let connection = Connection::open(path).unwrap();
        connection.query_row("SELECT name FROM sources", [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn puts_a_backup_back_and_keeps_the_old_data() {
        let folder = std::env::temp_dir().join(format!("mangoiptv-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        // Left open, so its newest changes are still in a separate file.
        std::mem::forget(database(&folder.join("other.sqlite"), "old"));
        for suffix in SUFFIXES {
            let from = add_suffix(&folder.join("other.sqlite"), suffix);
            fs::copy(from, add_suffix(&folder.join(sql::DB_NAME), suffix)).unwrap();
        }
        replace(&folder).unwrap();
        assert_eq!(get_name(&folder.join(sql::DB_NAME)), "old");

        let backup = folder.join(RESTORE_NAME);
        drop(database(&backup, "new"));
        assert!(check(&backup, 3).is_ok());
        assert!(check(&backup, 2).is_err());
        replace(&folder).unwrap();
        assert_eq!(get_name(&folder.join(sql::DB_NAME)), "new");
        assert_eq!(get_name(&folder.join(REPLACED_NAME)), "old");
        assert!(!backup.exists());

        // Still in use by the app that is closing.
        drop(database(&backup, "newest"));
        let current = folder.join(sql::DB_NAME);
        let in_use = Connection::open(&current).unwrap();
        in_use.query_row("SELECT name FROM sources", [], |_| Ok(())).unwrap();
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(in_use);
        });
        replace(&folder).unwrap();
        closing.join().unwrap();
        assert_eq!(get_name(&current), "newest");

        fs::write(&backup, "not a database").unwrap();
        assert!(check(&backup, 3).is_err());
        _ = fs::remove_dir_all(folder);
    }
}
