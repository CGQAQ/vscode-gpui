//! A panel is a GPUI element. GPUI handles clipping, keyboard routing, overlays,
//! and hiding the underlying NSView when a different tab is selected.
use anyhow::Result;
use gpui::{AnyElement, App, Window};
use serde_json::Value;
use std::path::PathBuf;

pub struct WebTheme(pub Value);
impl gpui::Global for WebTheme {}

#[cfg(target_os = "macos")]
#[path = "webview/macos.rs"]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::Panel;

#[cfg(not(target_os = "macos"))]
pub enum Panel {}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
impl Panel {
    pub fn new(
        _: &mut Window,
        _: &mut App,
        _: &str,
        _: bool,
        _: Vec<PathBuf>,
        _: impl Fn(Value) + 'static,
    ) -> Result<Self> {
        anyhow::bail!("Native webview panels currently require macOS")
    }

    pub fn new_with_buffers(
        _: &mut Window,
        _: &mut App,
        _: &str,
        _: bool,
        _: Vec<PathBuf>,
        _: impl Fn(Value, Vec<String>) + 'static,
    ) -> Result<Self> {
        anyhow::bail!("Native webview panels currently require macOS")
    }

    pub fn set_html(&mut self, _: &str) -> Result<()> {
        match *self {}
    }

    pub fn element(&self) -> AnyElement {
        match *self {}
    }

    pub fn post_message(&self, _: &Value) -> Result<()> {
        match *self {}
    }

    pub fn post_message_with_buffers(&self, _: &Value, _: &[String]) -> Result<()> {
        match *self {}
    }
}
