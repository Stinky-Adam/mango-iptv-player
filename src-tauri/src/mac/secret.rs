//! The Mac's version of secret.rs: keeps something in the Keychain. The app's own file only gets the name it has there.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError, mpsc::sync_channel},
    time::Duration,
};

use anyhow::{Result, anyhow, bail};
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

use super::tunnel::random;

/// What the Keychain shows it as.
const SERVICE: &str = "Mango IPTV Player VPN";

/// Mostly the Keychain answers at once. It takes longer when the Mac first asks the user.
const AT_ONCE: Duration = Duration::from_millis(300);

/// What was read already. The Mac may ask the user every time the app looks in the Keychain.
static KNOWN: LazyLock<Mutex<HashMap<String, Known>>> = LazyLock::new(Mutex::default);

#[derive(Clone)]
enum Known {
    Text(String),
    /// The Mac may be asking the user about it.
    Asking,
    /// The user said no, or it's gone.
    Refused,
}

fn known() -> MutexGuard<'static, HashMap<String, Known>> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn protect(text: &str) -> Result<String> {
    let name = format!("{:016x}{:016x}", random(), random());
    set_generic_password(SERVICE, &name, text.as_bytes()).map_err(|e| anyhow!("Your Mac's Keychain can't keep this: {e}"))?;
    known().insert(name.clone(), Known::Text(text.to_string()));
    Ok(name)
}

/// Whether the user still has to answer the Mac's question about it. `answered` is called after that. Always call this before
/// `unprotect`, so the rest of the app never has to wait.
pub fn is_asking(name: &str, answered: fn()) -> bool {
    let before = known().get(name).cloned();
    match before {
        Some(Known::Asking) => return true,
        Some(_) => return false,
        None => {}
    }
    known().insert(name.to_string(), Known::Asking);
    let (to, done) = sync_channel(0);
    let own_name = name.to_string();
    std::thread::spawn(move || {
        let text = get_generic_password(SERVICE, &own_name).ok().and_then(|x| String::from_utf8(x).ok());
        // It can have been removed meanwhile.
        if let Some(x) = known().get_mut(&own_name) {
            *x = text.map_or(Known::Refused, Known::Text);
        }
        if to.send(()).is_err() {
            answered();
        }
    });
    done.recv_timeout(AT_ONCE).is_err()
}

/// Doesn't work on another Mac.
pub fn unprotect(name: &str) -> Result<String> {
    let mut known = known();
    match known.get(name) {
        Some(Known::Text(text)) => Ok(text.clone()),
        Some(Known::Refused) => {
            // The next time, the Mac may ask again.
            known.remove(name);
            bail!("not in the Keychain, or not allowed")
        }
        Some(Known::Asking) | None => bail!("not known yet"),
    }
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
        assert!(!is_asking(&name, || {}));
        assert_eq!(unprotect(&name).unwrap(), "pässword");
        forget(&name);
        assert!(!is_asking(&name, || {}));
        assert!(unprotect(&name).is_err());
    }
}
