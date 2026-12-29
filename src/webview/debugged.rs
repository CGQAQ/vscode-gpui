//! Pages of extensions for a debugger that has started this app. It names a page
//! by a number, and speaks the protocol of Chromium with it. Its lines come over
//! standard input, and ours go over standard output.
use super::{shown::View, tools::Tools};
use gpui::App;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::HashMap,
    io::{self, Write},
    rc::Rc,
    time::Duration,
};

/// What our lines start with, as in `webviews.mjs`.
const MARK: &str = "Webview debugger ";
/// So long a page waits for a debugger that doesn't say when it is ready.
const PATIENCE: Duration = Duration::from_secs(10);

type Later = Box<dyn FnOnce()>;

/// A page gets its text when the debugger knows where to stop in it.
#[derive(Clone, Default)]
pub(super) struct Hold(Rc<RefCell<Option<Vec<Later>>>>);

impl Hold {
    /// Pages only wait if somebody wants to debug them.
    pub fn new() -> Self {
        let on = RELAY.with_borrow(|relay| relay.on);
        Self(Rc::new(RefCell::new(on.then(Vec::new))))
    }

    /// Do this once the page may go on.
    pub fn when_ready(&self, run: impl FnOnce() + 'static) {
        if let Some(waiting) = &mut *self.0.borrow_mut() {
            return waiting.push(Box::new(run));
        }
        run();
    }

    fn release(&self) {
        let waiting = self.0.take();
        for run in waiting.into_iter().flatten() {
            run();
        }
    }
}

struct Seen {
    tools: Tools,
    hold: Hold,
}

#[derive(Default)]
struct Relay {
    on: bool,
    last: u64,
    pages: HashMap<u64, Rc<Seen>>,
}

thread_local! {
    static RELAY: RefCell<Relay> = RefCell::default();
}

/// A page that the debugger knows. It hears when this goes.
pub(super) struct Debugged(u64);

impl Drop for Debugged {
    fn drop(&mut self) {
        drop(RELAY.with_borrow_mut(|relay| relay.pages.remove(&self.0)));
    }
}

/// Tell the debugger of a page, if there is one.
pub(super) fn follow(view: &View, hold: Hold, cx: &mut App) -> Option<Debugged> {
    if !RELAY.with_borrow(|relay| relay.on) {
        return None;
    }
    let (said, hears) = async_channel::unbounded();
    let Ok(tools) = view.tools(said) else {
        hold.release();
        return None;
    };
    let seen = Rc::new(Seen {
        tools,
        hold: hold.clone(),
    });
    let id = RELAY.with_borrow_mut(|relay| {
        relay.last += 1;
        relay.pages.insert(relay.last, seen);
        relay.last
    });
    let relay = async move {
        tell(&json!({"page": id, "open": true}));
        while let Ok(message) = hears.recv().await {
            tell(&json!({"page": id, "message": message}));
        }
        tell(&json!({"page": id}));
    };
    cx.background_executor().spawn(relay).detach();
    let patience = cx.background_executor().timer(PATIENCE);
    cx.spawn(async move |_| {
        patience.await;
        hold.release();
    })
    .detach();
    Some(Debugged(id))
}

fn tell(line: &Value) {
    // A debugger that has gone hears nothing.
    let line = format!("{MARK}{line}\n");
    let mut out = io::stdout().lock();
    let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
}

/// Do what the debugger says: to begin or to end with all pages, a message for
/// one page, or the end of it.
pub fn obey(mut message: Value) {
    if let Some(on) = message["pages"].as_bool() {
        let pages = RELAY.with_borrow_mut(|relay| {
            relay.on = on && Tools::EXIST;
            std::mem::take(&mut relay.pages)
        });
        for page in pages.into_values() {
            page.hold.release();
        }
        return;
    }
    let Some(id) = message["page"].as_u64() else {
        return;
    };
    match message["message"].take() {
        Value::Null => {
            let page = RELAY.with_borrow_mut(|relay| relay.pages.remove(&id));
            if let Some(page) = page {
                page.hold.release();
            }
        }
        message => {
            let page = RELAY.with_borrow(|relay| relay.pages.get(&id).cloned());
            let Some(page) = page else {
                return;
            };
            // Frames and workers wait by themselves.
            let goes = message["method"] == "Runtime.runIfWaitingForDebugger"
                && message["sessionId"].is_null();
            page.tools.send(message);
            if goes {
                page.hold.release();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn pages_wait_only_for_a_debugger() {
        let count = Rc::new(Cell::new(0));
        let more = |hold: &Hold| {
            let count = count.clone();
            hold.when_ready(move || count.set(count.get() + 1));
        };
        more(&Hold::new());
        assert_eq!(count.get(), 1);
        obey(json!({"pages": true}));
        let hold = Hold::new();
        more(&hold);
        more(&hold);
        assert_eq!(count.get(), if Tools::EXIST { 1 } else { 3 });
        hold.release();
        assert_eq!(count.get(), 3);
        more(&hold);
        assert_eq!(count.get(), 4);
        // Nobody knows such a page any more.
        obey(json!({"page": 7}));
        obey(json!({"page": 7, "message": {"id": 1, "method": "Page.enable"}}));
        obey(json!({"pages": false}));
        more(&Hold::new());
        assert_eq!(count.get(), 5);
    }
}
