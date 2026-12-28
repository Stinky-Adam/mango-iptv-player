use anyhow::{Context, Result};
use directories::ProjectDirs;

pub const APP_NAME: &str = "MangoIPTV";

/// Development builds can be tried out with their own, empty data.
fn get_folder_name() -> String {
    match std::env::var("MANGOIPTV_TEST_DATA") {
        Ok(name) if cfg!(debug_assertions) && !name.is_empty() => format!("{APP_NAME}-{name}"),
        _ => APP_NAME.to_string(),
    }
}

/// The only place that decides where the app keeps its data, cache and logs.
/// Kept separate from Fred TV's folders so both apps can be installed together.
pub fn project_dirs() -> Result<ProjectDirs> {
    ProjectDirs::from("", "", &get_folder_name()).context("project dir not found")
}
