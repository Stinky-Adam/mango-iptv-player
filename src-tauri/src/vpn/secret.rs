//! Keeps something in a way that only this Windows user can read back.

use std::ptr::{null, null_mut};

use anyhow::{Context, Result, bail};
use base64::{Engine, prelude::BASE64_STANDARD};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

pub fn protect(text: &str) -> Result<String> {
    Ok(BASE64_STANDARD.encode(convert(text.as_bytes(), true)?))
}

/// Doesn't work anymore on another PC.
pub fn unprotect(text: &str) -> Result<String> {
    Ok(String::from_utf8(convert(&BASE64_STANDARD.decode(text)?, false)?)?)
}

/// Nothing to clean up: Windows keeps nothing itself.
pub fn forget(_: &str) {}

fn convert(data: &[u8], protect: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into().context("too long")?, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: the input is only read, and Windows makes the output.
    let worked = unsafe {
        if protect {
            CryptProtectData(&input, null(), null(), null(), null(), flags, &mut output)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), flags, &mut output)
        }
    };
    if worked == 0 || output.pbData.is_null() {
        bail!("Windows can't protect this");
    }
    // SAFETY: Windows filled this, and leaves it to us to free it.
    unsafe {
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

#[cfg(test)]
mod test_secret {
    use super::*;

    #[test]
    fn comes_back() {
        let hidden = protect("pässword").unwrap();
        assert!(!hidden.contains("word"));
        assert_eq!(unprotect(&hidden).unwrap(), "pässword");
        assert!(unprotect("AAAA").is_err());
    }
}
