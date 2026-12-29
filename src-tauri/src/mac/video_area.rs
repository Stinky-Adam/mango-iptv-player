//! The Mac's version of video_area.rs. There is no video inside the window yet: that is stage 2 of the Mac version.

use anyhow::{Result, bail};
use serde::Deserialize;
use tauri::AppHandle;

/// Position and size as fractions of the window, so it keeps its place when that is resized.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// Lies on top of the other video.
    front: bool,
}

pub fn create(_: &AppHandle, _: &'static str, _: Area) -> Result<i64> {
    bail!("Video doesn't work in the Mac version yet")
}

pub fn place(_: &AppHandle, _: Vec<(&'static str, Area)>) -> Result<()> {
    Ok(())
}

pub fn destroy(_: &AppHandle, _: &'static str) -> Result<()> {
    Ok(())
}

pub fn window_resized(_: &tauri::Window) {}
