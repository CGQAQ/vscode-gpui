//! One browser draws all pages that need the same scale. It ends with the last
//! of them.
use super::{
    Page, installed,
    program::{self, Program, Wire},
};
use anyhow::{Context as _, Result};
use futures_channel::oneshot;
use gpui::App;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

pub(super) type Answer = Box<dyn FnOnce(Result<Value, String>, &mut App)>;

pub(super) struct Engine {
    pub wire: Wire,
    pub scale: f32,
    waits: RefCell<HashMap<u64, Answer>>,
    /// The pages by their sessions, which are the names of their connections.
    pages: RefCell<HashMap<String, Weak<Page>>>,
    gone: Cell<bool>,
    _program: Program,
}

thread_local! {
    static RUNNING: RefCell<Vec<Weak<Engine>>> = const { RefCell::new(Vec::new()) };
}

/// The pages of all browsers, and the browsers.
#[cfg(feature = "smoke")]
pub(super) fn alive() -> (usize, usize) {
    RUNNING.with_borrow(|all| {
        let all: Vec<_> = all.iter().filter_map(Weak::upgrade).collect();
        (all.iter().map(|engine| engine.all().len()).sum(), all.len())
    })
}

impl Engine {
    /// The one that runs, or a new one.
    pub fn of(scale: f32, cx: &mut App) -> Result<Rc<Self>> {
        let running = RUNNING.with_borrow_mut(|all| {
            all.retain(|engine| engine.strong_count() > 0);
            let mut all = all.iter().filter_map(Weak::upgrade);
            all.find(|engine| engine.scale == scale && !engine.gone.get())
        });
        if let Some(engine) = running {
            return Ok(engine);
        }
        let browser = installed::browser().context(super::MISSING)?;
        let (program, wire, hears) = program::start(&browser, scale)?;
        let engine = Rc::new(Self {
            wire,
            scale,
            waits: RefCell::default(),
            pages: RefCell::default(),
            gone: Cell::new(false),
            _program: program,
        });
        RUNNING.with_borrow_mut(|all| all.push(Rc::downgrade(&engine)));
        // Windows that pages open of their own are closed at once.
        engine.call(
            None,
            "Target.setDiscoverTargets",
            json!({"discover": true}),
            None,
        );
        let target = Rc::downgrade(&engine);
        cx.spawn(async move |cx| {
            while let Ok(message) = hears.recv().await {
                let Some(engine) = target.upgrade() else {
                    return;
                };
                cx.update(|cx| engine.hear(message, cx));
            }
            if let Some(engine) = target.upgrade() {
                cx.update(|cx| engine.end(cx));
            }
        })
        .detach();
        Ok(engine)
    }

    pub fn call(&self, session: Option<&str>, method: &str, params: Value, then: Option<Answer>) {
        let id = self.wire.send(session, method, params);
        if let Some(then) = then {
            self.waits.borrow_mut().insert(id, then);
        }
    }

    /// The same for code that waits.
    pub async fn ask(&self, method: &str, params: Value) -> Result<Value> {
        let (tx, rx) = oneshot::channel();
        let then: Answer = Box::new(move |answer, _| {
            let _ = tx.send(answer);
        });
        self.call(None, method, params, Some(then));
        let answer = rx.await.context("The browser has ended")?;
        answer.map_err(|error| anyhow::anyhow!("{method}: {error}"))
    }

    pub fn attach(&self, session: String, page: &Rc<Page>) {
        self.pages.borrow_mut().insert(session, Rc::downgrade(page));
    }

    pub fn detach(&self, session: &str) {
        self.pages.borrow_mut().remove(session);
    }

    fn all(&self) -> Vec<Rc<Page>> {
        let pages = self.pages.borrow();
        pages.values().filter_map(Weak::upgrade).collect()
    }

    fn hear(&self, mut message: Value, cx: &mut App) {
        if let Some(id) = message["id"].as_u64() {
            let then = self.waits.borrow_mut().remove(&id);
            if let Some(then) = then {
                let answer = match message["error"]["message"].as_str() {
                    Some(error) => Err(error.to_owned()),
                    None => Ok(message["result"].take()),
                };
                then(answer, cx);
            }
            return;
        }
        let params = message["params"].take();
        let method = message["method"].as_str().unwrap_or_default();
        match message["sessionId"].as_str() {
            Some(session) => {
                let page = self.pages.borrow().get(session).and_then(Weak::upgrade);
                if let Some(page) = page {
                    page.hear(method, params, cx);
                }
            }
            None if method == "Target.targetCreated" => {
                let opened = &params["targetInfo"];
                let text = |key: &str| opened[key].as_str().unwrap_or_default();
                let all = self.all();
                let mut all = all
                    .iter()
                    .filter(|page| page.is_beside(text("browserContextId")));
                let from = all.find(|page| !page.is_target(text("targetId")));
                if let Some(page) = from.filter(|_| opened["type"] == "page") {
                    let close = json!({"targetId": opened["targetId"]});
                    self.call(None, "Target.closeTarget", close, None);
                    // Others have told their address already.
                    if opened["openerId"].is_null() {
                        page.opened(text("url"));
                    }
                }
            }
            None => {}
        }
    }

    /// The browser has ended by itself. Its pages can load again in another.
    fn end(&self, cx: &mut App) {
        self.gone.set(true);
        let waits = self.waits.take();
        for (_, then) in waits {
            then(Err("The browser has ended".into()), cx);
        }
        for page in self.all() {
            page.end(cx);
        }
    }
}
