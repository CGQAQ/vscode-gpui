//! The window for an extension that somebody works on. A debugger can load it
//! again and close it, and it ends with the tests of the extension.
use super::*;
use crate::cli::session;
use gpui::App;
use std::{
    io,
    sync::atomic::{AtomicI32, Ordering},
    thread,
};

/// What the title of the window starts with.
const TITLE: &str = "[Extension Development Host]";
/// The same key opens a recent folder in other windows.
const RELOAD_KEY: (&str, &str) = ("secondary-r", "!Terminal");

/// What a debugger writes to standard input.
const RELOAD: &str = "reload";
const CLOSE: &str = "close";

/// What the process of the window ends with.
static CODE: AtomicI32 = AtomicI32::new(0);

/// How the process ends if its tests have failed.
pub(crate) fn exit_code() -> Option<i32> {
    session().develop.wait_for_output();
    Some(CODE.load(Ordering::Relaxed)).filter(|code| *code != 0)
}

/// The key that loads the window again, and where it works.
pub(crate) fn key() -> Option<(&'static str, &'static str, &'static str)> {
    let (key, place) = RELOAD_KEY;
    let develops = session().develop.is_on();
    develops.then_some((key, windows::RELOAD, place))
}

/// Do what the debugger says. Nobody needs the window after it is gone.
pub(crate) fn listen(cx: &mut App) {
    if !session().develop.led {
        return;
    }
    let (said, words) = async_channel::unbounded();
    thread::spawn(move || {
        for line in io::stdin().lines().map_while(Result::ok) {
            let _ = said.send_blocking(line);
        }
        let _ = said.send_blocking(CLOSE.into());
    });
    cx.spawn(async move |cx| {
        while let Ok(word) = words.recv().await {
            cx.update(|cx| obey(&word, cx));
        }
    })
    .detach();
}

pub(super) fn obey(word: &str, cx: &mut App) {
    match word {
        CLOSE => windows::quit(cx),
        RELOAD => {
            for (handle, view) in windows::views(cx) {
                let _ = handle.update(cx, |_, w, cx| {
                    view.update(cx, |app, cx| {
                        if app.develops() {
                            app.windows_command(windows::RELOAD, w, cx);
                        }
                    })
                });
            }
        }
        // The debugger also wants to know the pages of the extensions.
        word => {
            if let Ok(message) = serde_json::from_str(word) {
                crate::webview::debug_pages(message);
            }
        }
    }
}

impl Workbench {
    /// Whether somebody works on an extension of this window.
    pub(super) fn develops(&self) -> bool {
        session().develop.is_in(&self.extension_paths)
    }

    /// The words that every window of an extension's author has in its title.
    pub(super) fn title_of_development(&self, title: String) -> String {
        match self.develops() {
            true => format!("{TITLE} {title}"),
            false => title,
        }
    }

    /// The tests of the extension are over, or their host is.
    pub(super) fn end_tests(&mut self, code: Option<i32>, cx: &mut Context<Self>) {
        let code = code.unwrap_or_else(|| {
            let host = self.host.as_ref().and_then(host::Host::exit_code);
            host.unwrap_or(1)
        });
        CODE.store(code, Ordering::Relaxed);
        self.host_task = None;
        self.host = None;
        cx.defer(|cx| {
            // The app of macOS ends without coming back to its start.
            #[cfg(target_os = "macos")]
            if let Some(code) = exit_code() {
                cx.on_app_quit(move |_| async move { std::process::exit(code) })
                    .detach();
            }
            windows::end(cx);
        });
    }
}
