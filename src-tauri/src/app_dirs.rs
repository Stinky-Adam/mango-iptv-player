use anyhow::{Context, Result};
use directories::ProjectDirs;

pub const APP_NAME: &str = "MangoIPTV";

/// The only place that decides where the app keeps its data, cache and logs.
/// Kept separate from Fred TV's folders so both apps can be installed together.
pub fn project_dirs() -> Result<ProjectDirs> {
    ProjectDirs::from("", "", APP_NAME).context("project dir not found")
}
