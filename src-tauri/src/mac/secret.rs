//! The Mac's version of secret.rs: keeps something in the Keychain. The app's own file only gets the name it has there.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
};

use anyhow::{Context, Result, anyhow};
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

use super::tunnel::random;

/// What the Keychain shows it as.
const SERVICE: &str = "Mango IPTV Player VPN";

/// What was read already. The Mac may ask the user every time the app looks in the Keychain.
static KNOWN: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

fn known() -> MutexGuard<'static, HashMap<String, String>> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn protect(text: &str) -> Result<String> {
    let name = format!("{:016x}{:016x}", random(), random());
    set_generic_password(SERVICE, &name, text.as_bytes()).map_err(|e| anyhow!("Your Mac's Keychain can't keep this: {e}"))?;
    known().insert(name.clone(), text.to_string());
    Ok(name)
}

/// Doesn't work on another Mac.
pub fn unprotect(name: &str) -> Result<String> {
    if let Some(text) = known().get(name) {
        return Ok(text.clone());
    }
    let data = get_generic_password(SERVICE, name).context("not in the Keychain")?;
    let text = String::from_utf8(data)?;
    known().insert(name.to_string(), text.clone());
    Ok(text)
}

/// Call when it isn't needed anymore, as the Keychain would otherwise keep it for ever.
pub fn forget(name: &str) {
    known().remove(name);
    _ = delete_generic_password(SERVICE, name);
}

#[cfg(test)]
mod test_secret {
    use super::*;

    #[test]
    fn comes_back() {
        let name = protect("pässword").unwrap();
        assert!(!name.contains("word"));
        known().clear();
        assert_eq!(unprotect(&name).unwrap(), "pässword");
        forget(&name);
        assert!(unprotect(&name).is_err());
    }
}
