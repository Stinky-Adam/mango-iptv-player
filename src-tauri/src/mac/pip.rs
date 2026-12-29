//! The Mac's version of pip.rs. Picture in Picture isn't there yet: whether it comes is decided after the video test.

use anyhow::{Result, bail};
use serde_json::Value;
use tauri::{AppHandle, WebviewWindow};

pub const LABEL: &str = "pip";

pub fn open(_: &AppHandle) -> Result<()> {
    bail!("Picture in Picture doesn't work in the Mac version yet")
}

pub fn close(_: &AppHandle) -> Result<()> {
    Ok(())
}

pub fn resize(_: &WebviewWindow, _: f64, _: bool, _: bool) -> Result<()> {
    Ok(())
}

pub fn set_state(_: &AppHandle, _: Value) -> Result<()> {
    Ok(())
}

pub fn get_state() -> Value {
    Value::Null
}

pub fn act(_: &AppHandle, _: &str) -> Result<()> {
    Ok(())
}

pub fn main_resized(_: &tauri::Window) {}
