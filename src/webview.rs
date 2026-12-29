//! Extension panels share the same resource policy and message bridge on
//! WKWebView, WebView2 and an installed browser. Each platform hosts the browser
//! in a GPUI element.
use anyhow::Result;
use gpui::{AnyElement, App, Window};
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};

pub const MAX_STATE_BYTES: usize = 1024 * 1024;

#[allow(dead_code)]
#[path = "webview/asks.rs"]
mod asks;
#[allow(unused_imports)]
pub use asks::{
    Download, End, Message, Notice, Paste, Request, Right, SignIn, Speech, Verdict, origin,
};
// The standalone panel example does not use browser tabs.
#[allow(dead_code)]
#[path = "webview/browser.rs"]
mod browser;
#[cfg(windows)]
#[path = "webview/calm.rs"]
mod calm;
#[cfg(windows)]
use calm::calmly;
/// Only WebView2 takes messages while a page starts.
#[cfg(target_os = "macos")]
fn calmly<T>(run: impl FnOnce() -> T) -> T {
    run()
}
#[allow(unused_imports)]
pub use browser::{
    Ask, Browser, Certificate, Failure, Files, News, PageMenu, Phase, Reporter, Start, Storage,
    Trust, Work, browser_url, file_path, now,
};
#[allow(dead_code)] // The standalone example has no debugger.
#[path = "webview/debugged.rs"]
mod debugged;
#[allow(unused_imports)]
pub use debugged::obey as debug_pages;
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
    /// What the page is. Those that are the same share what they store.
    pub storage: Option<String>,
    /// Where that is. Without it, everything goes away with the page.
    #[serde(skip)]
    pub place: Option<PathBuf>,
}

impl Access {
    /// Keep what the page stores in this folder, next to that of other ones.
    #[allow(dead_code)] // The standalone example stores nothing.
    pub fn stored_in(mut self, folder: Option<PathBuf>) -> Self {
        use sha2::{Digest, Sha256};
        self.place = self.storage.as_ref().zip(folder).map(|(name, folder)| {
            let digest = Sha256::digest(name.as_bytes());
            let name = digest[..12].iter().map(|byte| format!("{byte:02x}"));
            folder.join(name.collect::<String>())
        });
        self
    }
}

/// What a page of the app itself gets. It never has the internet.
#[derive(Clone, Default)]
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
#[cfg(not(target_os = "macos"))]
#[path = "webview/keys.rs"]
mod keys;
#[cfg(target_os = "macos")]
#[path = "webview/mac.rs"]
mod mac;
#[cfg(all(not(target_os = "macos"), feature = "smoke"))]
#[allow(unused_imports)] // The standalone example has no checks.
pub use keys::AT_ONCE;
#[cfg(not(target_os = "macos"))]
#[allow(unused_imports)] // The standalone example has no shortcuts.
pub use keys::{follow_chords, page_comes_first};
#[path = "webview/panel.rs"]
mod panel;
#[cfg(native_pages)]
#[cfg_attr(target_os = "macos", path = "webview/pdf_mac.rs")]
#[cfg_attr(windows, path = "webview/pdf.rs")]
#[allow(dead_code)] // The standalone example does not look for text.
mod pdf;
#[path = "webview/ports.rs"]
mod ports;
#[cfg(any(test, target_os = "macos"))]
#[path = "webview/saved.rs"]
mod saved;
#[path = "webview/shown.rs"]
mod shown;
#[allow(dead_code)] // Neither in the example nor on macOS.
#[path = "webview/tools.rs"]
mod tools;
#[allow(unused_imports)] // The standalone example has no such pages.
pub use shown::shows_files;
#[allow(unused_imports)]
pub use tools::Tools;
#[cfg(drawn_pages)]
#[path = "webview/drawn.rs"]
mod drawn;
#[cfg(all(drawn_pages, native_pages, feature = "smoke"))]
#[allow(unused_imports)]
pub use drawn::INSTEAD;
#[cfg(drawn_pages)]
#[allow(unused_imports)] // The standalone example has no clipboard of its own.
pub use drawn::PageClipboard;
#[cfg(all(drawn_pages, feature = "smoke"))]
#[allow(unused_imports)]
pub use drawn::{HIDDEN, alive};
/// Whether a browser draws the pages here.
#[allow(dead_code)] // The standalone example has no tabs.
pub fn draws() -> bool {
    #[cfg(drawn_pages)]
    return drawn::instead();
    #[cfg(not(drawn_pages))]
    false
}
#[cfg(windows)]
#[path = "webview/windows.rs"]
mod windows;
#[cfg(native_pages)]
#[allow(unused_imports)]
pub use pdf::Finder;
#[cfg(all(windows, feature = "smoke"))]
#[allow(unused_imports)] // The standalone example has no checks.
pub use windows::Child;
#[cfg(windows)]
#[allow(unused_imports)]
pub use windows::{cleanup_profiles, display_scale, handle, zoom};

#[cfg(all(not(target_os = "macos"), feature = "smoke"))]
#[allow(unused_imports)] // The standalone example has no sessions.
pub use dom::WITHOUT_NATIVE_BOXES;
#[cfg(all(windows, feature = "smoke"))]
#[allow(unused_imports)] // The standalone example has no find widget.
pub use panel::WITHOUT_NATIVE_FIND;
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
