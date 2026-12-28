//! Extension panels share the same resource policy and message bridge on
//! WKWebView and WebView2. Each platform hosts the browser in a GPUI element.
use anyhow::Result;
use gpui::{AnyElement, App, Window};
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};

pub const MAX_STATE_BYTES: usize = 1024 * 1024;

#[allow(dead_code)]
#[path = "webview/asks.rs"]
mod asks;
#[allow(unused_imports)]
pub use asks::{Download, Request, Right, Verdict, origin};
// The standalone panel example does not use browser tabs.
#[allow(dead_code)]
#[path = "webview/browser.rs"]
mod browser;
#[allow(unused_imports)]
pub use browser::{
    Ask, Browser, Certificate, Failure, Files, News, PageMenu, Phase, Reporter, Start, Storage,
    Trust, Work, browser_url, file_path, now,
};
#[allow(dead_code)]
#[path = "webview/device.rs"]
mod device;
#[cfg(all(windows, feature = "smoke"))]
#[allow(unused_imports)]
pub use device::WITHOUT_NATIVE_DEVICE;
#[allow(unused_imports)]
pub use device::{Device, Screen, by_script as device_by_script};
#[allow(dead_code)]
#[path = "webview/dom.rs"]
mod dom;
#[allow(unused_imports)]
pub use dom::{DomQuery, PATIENCE, dom_reply, page_origin};

/// Reads files that aren't on a disk of this computer. The page names them, and
/// says where to begin and how many bytes there may be. A place below zero
/// counts from the end. The answer has the size of the whole file, too.
pub type Far = Arc<dyn Fn(&str, i64, u64) -> Option<(Vec<u8>, u64)> + Send + Sync>;

/// What an extension allows its page.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Access {
    pub enable_scripts: bool,
    pub enable_forms: bool,
    pub roots: Vec<PathBuf>,
    /// Folders of other file systems. The extension host reads their files.
    pub folders: Vec<String>,
    /// Ports of this computer as the page names them, and those that it gets.
    pub ports: Vec<(u16, u16)>,
}

/// What a page of the app itself gets. It never has the internet.
#[derive(Clone, Default)]
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub struct Offline {
    pub scripts: bool,
    pub roots: Vec<PathBuf>,
    pub far: Option<Far>,
    /// What all files are, whatever their names say.
    pub mime: Option<&'static str>,
}

type Answer = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;

/// A page wants a file that is not on this computer.
#[allow(dead_code)] // The standalone example has files only.
pub struct FileAsk {
    pub url: String,
    answer: Option<Answer>,
}

#[allow(dead_code)]
impl FileAsk {
    fn new(url: String, answer: impl FnOnce(Option<Vec<u8>>) + Send + 'static) -> Self {
        let answer: Answer = Box::new(answer);
        Self {
            url,
            answer: Some(answer),
        }
    }

    /// Nothing means that the page may not have it, or that there is none.
    pub fn answer(mut self, bytes: Option<Vec<u8>>) {
        if let Some(answer) = self.answer.take() {
            answer(bytes);
        }
    }
}

impl Drop for FileAsk {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            answer(None);
        }
    }
}

pub struct WebTheme(pub Value);
impl gpui::Global for WebTheme {}

/// What a page asks of the workbench, apart from the messages for its extension.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
#[allow(dead_code)] // The standalone example has no links to follow.
pub enum PageEvent {
    /// A click on a link that leads away from the page.
    Link { href: String },
    /// A click for the context menu, and what the elements there say.
    Menu {
        x: f32,
        y: f32,
        context: serde_json::Map<String, Value>,
    },
    /// Whether the page has the text that was looked for.
    #[serde(skip)]
    Found(bool),
    /// It has saved another state.
    #[serde(skip)]
    State,
}

/// The match that is marked, counted from one, and how many there are. A
/// runtime that can't count leaves out the first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hits {
    pub at: usize,
    pub count: usize,
}

#[cfg(target_os = "macos")]
#[path = "webview/guard.rs"]
mod guard;
#[cfg(target_os = "macos")]
#[path = "webview/inspector.rs"]
mod inspector;
#[cfg(target_os = "macos")]
#[path = "webview/mac.rs"]
mod mac;
#[cfg(any(target_os = "macos", windows))]
#[path = "webview/panel.rs"]
mod panel;
#[cfg(any(target_os = "macos", windows))]
#[cfg_attr(target_os = "macos", path = "webview/pdf_mac.rs")]
#[cfg_attr(windows, path = "webview/pdf.rs")]
#[allow(dead_code)] // The standalone example does not look for text.
mod pdf;
#[cfg(any(target_os = "macos", windows))]
#[path = "webview/ports.rs"]
mod ports;
#[cfg(windows)]
#[path = "webview/windows.rs"]
mod windows;
#[cfg(any(target_os = "macos", windows))]
#[allow(unused_imports)]
pub use pdf::Finder;
#[cfg(windows)]
#[allow(unused_imports)]
pub use windows::{cleanup_profiles, display_scale, handle, zoom};

#[cfg(all(windows, feature = "smoke"))]
#[allow(unused_imports)] // The standalone example has no sessions.
pub use dom::WITHOUT_NATIVE_BOXES;
#[cfg(all(windows, feature = "smoke"))]
#[allow(unused_imports)] // The standalone example has no find widget.
pub use panel::WITHOUT_NATIVE_FIND;
#[cfg(any(target_os = "macos", windows))]
#[allow(unused_imports)]
pub use panel::{Panel, Search, far_address, file_address};

/// How much larger this window draws than its display asks for.
#[cfg(not(windows))]
#[allow(dead_code)] // The standalone example never zooms.
pub fn zoom(window: &gpui::Window) -> f64 {
    crate::system::zoomed::of(window).into()
}

/// What a menu does with the selection of a page.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // The standalone example has no menus.
pub enum Clipboard {
    Cut,
    Copy,
    Paste,
}

#[cfg(not(any(target_os = "macos", windows)))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    Text,
    Next,
    Previous,
}

#[cfg(not(any(target_os = "macos", windows)))]
#[allow(dead_code)]
pub fn file_address(_: &std::path::Path) -> Option<(&'static str, String)> {
    None
}

#[cfg(not(any(target_os = "macos", windows)))]
#[allow(dead_code)]
pub fn far_address(_: &str) -> Option<(&'static str, String)> {
    None
}

#[cfg(not(any(target_os = "macos", windows)))]
pub enum Panel {}

#[cfg(not(any(target_os = "macos", windows)))]
#[allow(dead_code)]
impl Panel {
    pub fn set_activity_sender(&self, _: async_channel::Sender<()>) {
        match *self {}
    }

    pub fn set_event_sender(&self, _: async_channel::Sender<PageEvent>) {
        match *self {}
    }

    pub fn set_file_sender(&self, _: async_channel::Sender<FileAsk>) {
        match *self {}
    }

    pub fn set_module_sender(&self, _: async_channel::Sender<FileAsk>) {
        match *self {}
    }

    pub fn search(&self, _: &str, _: Search) -> Result<()> {
        match *self {}
    }

    pub fn end_search(&self, _: bool) -> Result<()> {
        match *self {}
    }

    pub fn origin(&self) -> gpui::Point<gpui::Pixels> {
        match *self {}
    }

    pub fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        match *self {}
    }

    pub fn visible(&self) -> bool {
        match *self {}
    }

    pub fn enter(&mut self, _: &mut Window, _: &mut App) -> Result<bool> {
        match *self {}
    }

    pub fn open_tools(&self) -> Result<()> {
        match *self {}
    }

    #[cfg(feature = "smoke")]
    pub fn probe(&self, _: &str, _: impl Fn(String) + Send + 'static) -> Result<()> {
        match *self {}
    }

    pub fn clipboard(&self, _: Clipboard) -> Result<()> {
        match *self {}
    }

    pub fn new(
        _: &mut Window,
        _: &mut App,
        _: &str,
        _: bool,
        _: Vec<PathBuf>,
        _: impl Fn(Value) + 'static,
    ) -> Result<Self> {
        anyhow::bail!("Native webview panels require macOS or Windows")
    }

    pub fn allow_module(&self, _: &std::path::Path, _: &str) -> Result<()> {
        match *self {}
    }

    pub fn new_with_buffers(
        _: &mut Window,
        _: &mut App,
        _: &str,
        _: bool,
        _: Vec<PathBuf>,
        _: impl Fn(Value, Vec<String>) + 'static,
    ) -> Result<Self> {
        anyhow::bail!("Native webview panels require macOS or Windows")
    }

    pub fn new_with_state(
        _: &mut Window,
        _: &mut App,
        _: &str,
        _: Access,
        _: Option<gpui::SharedString>,
        _: impl Fn(Value, Vec<String>) + 'static,
    ) -> Result<Self> {
        anyhow::bail!("Native webview panels require macOS or Windows")
    }

    pub fn offline(
        _: &mut Window,
        _: &mut App,
        _: &str,
        _: Offline,
        _: async_channel::Sender<String>,
        _: impl Fn(Value) + 'static,
    ) -> Result<Self> {
        anyhow::bail!("Native webview panels require macOS or Windows")
    }

    pub fn state(&self) -> Option<gpui::SharedString> {
        match *self {}
    }

    pub fn set_html(&mut self, _: &str) -> Result<()> {
        match *self {}
    }

    pub fn reload(&mut self) -> Result<()> {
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
