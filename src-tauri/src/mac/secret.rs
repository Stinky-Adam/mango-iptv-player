//! The Mac's version of secret.rs. It will use the Keychain, in stage 3 of the Mac version. Until then no password is kept,
//! rather than one that anybody can read.

use anyhow::{Result, bail};

pub fn protect(_: &str) -> Result<String> {
    bail!("The Mac version can't keep passwords yet")
}

pub fn unprotect(_: &str) -> Result<String> {
    bail!("The Mac version can't keep passwords yet")
}
