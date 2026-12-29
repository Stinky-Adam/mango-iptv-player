//! Looks whether there is a newer version on GitHub. Only asks which one is the newest, and tells nothing.

use std::time::Duration;

use anyhow::{Context, Result};
use tauri::AppHandle;

/// Leads to the page of the newest version.
const LATEST: &str = "https://github.com/Stinky-Adam/mango-iptv-player/releases/latest";
const TIME_LIMIT: Duration = Duration::from_secs(20);

/// The number of the newest version, if this one is older.
pub async fn find(app: &AppHandle) -> Result<Option<String>> {
    let newest = get_newest().await?;
    let own = app.package_info().version.to_string();
    // To try this before there is a newer one.
    #[cfg(debug_assertions)]
    let own = std::env::var("MANGOIPTV_VERSION").unwrap_or(own);
    Ok(is_newer(&newest, &own)?.then_some(newest))
}

/// Follows where GitHub leads, as the project's page can also have moved to another name.
async fn get_newest() -> Result<String> {
    let client = crate::vpn::client()?.timeout(TIME_LIMIT).user_agent("MangoIPTV").build()?;
    let response = client.head(LATEST).send().await?.error_for_status()?;
    let (_, version) = response.url().path().split_once("/releases/tag/v").context("GitHub didn't say what the newest version is")?;
    Ok(version.to_string())
}

fn is_newer(version: &str, than: &str) -> Result<bool> {
    Ok(parse(version)? > parse(than)?)
}

/// Such as 1.10.0, as three numbers.
fn parse(version: &str) -> Result<Vec<u32>> {
    let numbers = version.split('.').map(|x| x.parse().ok()).collect::<Option<Vec<u32>>>();
    numbers.filter(|x| x.len() == 3).with_context(|| format!("{version} isn't a version"))
}

#[cfg(test)]
mod test_update {
    use super::*;

    #[tokio::test]
    #[ignore = "asks GitHub"]
    async fn real_newest() {
        let newest = get_newest().await.unwrap();
        println!("newest: {newest}");
        assert!(parse(&newest).is_ok());
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.0.1", "1.0.0").unwrap());
        assert!(is_newer("1.10.0", "1.9.3").unwrap());
        assert!(!is_newer("1.0.0", "1.0.0").unwrap());
        assert!(!is_newer("0.9.9", "1.0.0").unwrap());
        assert!(is_newer("releases", "1.0.0").is_err(), "when there is no release");
    }
}
