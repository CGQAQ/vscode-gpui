//! One browser draws all pages of extensions that need the same scale, and
//! another one all tabs with the same storage. Each ends with its last page.
use super::{
    Page,
    downloads::Downloads,
    installed,
    program::{self, Heard, Home, Program, Wire},
};
use crate::webview::tools::{Lines, Reply, Route};
use anyhow::{Context as _, Result};
use futures_channel::oneshot;
use gpui::App;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::{Rc, Weak},
    time::Duration,
};

pub(super) type Answer = Box<dyn FnOnce(Result<Value, String>, &mut App)>;

pub(super) struct Engine {
    pub wire: Wire,
    pub scale: f32,
    pub browser: PathBuf,
    pub downloads: Downloads,
    home: Home,
    /// Who waits for an answer, and the connection that it comes from.
    waits: RefCell<HashMap<u64, (Option<String>, Answer)>>,
    /// The pages by the names of their connections. One page can have several.
    pages: RefCell<HashMap<String, Weak<Page>>>,
    /// The developer tools for others, by the names of their connections.
    lines: Lines,
    /// The windows that the app made, and not a page.
    known: RefCell<HashSet<String>>,
    gone: Cell<bool>,
    program: RefCell<Option<Program>>,
    this: Weak<Self>,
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

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

impl Engine {
    pub fn running(home: &Home, scale: f32) -> Option<Rc<Self>> {
        // Two browsers can't have the same storage.
        let fits = |engine: &Self| match home {
            Home::Pages => engine.scale == scale,
            Home::Private | Home::Folder(_) => true,
        };
        RUNNING.with_borrow_mut(|all| {
            all.retain(|engine| engine.strong_count() > 0);
            let mut all = all.iter().filter_map(Weak::upgrade);
            all.find(|engine| engine.home == *home && fits(engine) && !engine.gone.get())
        })
    }

    /// The one that runs, or a new one.
    pub fn of(home: &Home, scale: f32, cx: &mut App) -> Result<Rc<Self>> {
        if let Some(engine) = Self::running(home, scale) {
            return Ok(engine);
        }
        let browser = installed::browser().context(super::MISSING)?;
        let (program, wire, hears) = program::start(browser.clone(), home.clone(), scale)?;
        let engine = Rc::new_cyclic(|this| Self {
            wire,
            scale,
            browser,
            downloads: Downloads::default(),
            home: home.clone(),
            waits: RefCell::default(),
            pages: RefCell::default(),
            lines: Lines::default(),
            known: RefCell::default(),
            gone: Cell::new(false),
            program: RefCell::new(Some(program)),
            this: this.clone(),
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
            let mut trouble = None;
            while let Ok(heard) = hears.recv().await {
                let Some(engine) = target.upgrade() else {
                    return;
                };
                match heard {
                    Heard::Message(message) => cx.update(|cx| engine.hear(message, cx)),
                    Heard::Failed(error) => trouble = Some(error),
                }
            }
            if let Some(engine) = target.upgrade() {
                cx.update(|cx| engine.end(trouble, cx));
            }
        })
        .detach();
        Ok(engine)
    }

    pub fn call(&self, session: Option<&str>, method: &str, params: Value, then: Option<Answer>) {
        let id = self.wire.send(session, method, params);
        if let Some(then) = then {
            let from = session.map(str::to_owned);
            self.waits.borrow_mut().insert(id, (from, then));
        }
    }

    /// The same for code that waits.
    pub async fn ask(&self, session: Option<&str>, method: &str, params: Value) -> Result<Value> {
        let (tx, rx) = oneshot::channel();
        let then: Answer = Box::new(move |answer, _| {
            let _ = tx.send(answer);
        });
        self.call(session, method, params, Some(then));
        let answer = rx.await.context("The browser has ended")?;
        answer.map_err(|error| anyhow::anyhow!("{method}: {error}"))
    }

    /// Open a window for a page, and connect to it. Each page has one of its
    /// own, as only one tab of a window is ever drawn.
    pub async fn open(&self, mut wish: Value) -> Result<(String, String)> {
        let (tx, rx) = oneshot::channel();
        let this = self.this.clone();
        let then: Answer = Box::new(move |answer, _| {
            let target = answer.map(|answer| text(&answer["targetId"]).to_owned());
            if let (Ok(target), Some(engine)) = (&target, this.upgrade()) {
                engine.known.borrow_mut().insert(target.clone());
            }
            let _ = tx.send(target);
        });
        wish["url"] = "about:blank".into();
        wish["newWindow"] = true.into();
        self.call(None, "Target.createTarget", wish, Some(then));
        let target = rx.await.context("The browser has ended")?;
        let target = target.map_err(|error| anyhow::anyhow!("Target.createTarget: {error}"))?;
        let wish = json!({"targetId": target, "flatten": true});
        let answer = self.ask(None, "Target.attachToTarget", wish).await?;
        Ok((target, text(&answer["sessionId"]).to_owned()))
    }

    pub fn close(&self, target: &str) {
        let target = json!({"targetId": target});
        self.call(None, "Target.closeTarget", target, None);
    }

    pub fn attach(&self, session: String, page: &Rc<Page>) {
        self.pages.borrow_mut().insert(session, Rc::downgrade(page));
    }

    /// Nothing more comes from there, also no answers.
    pub fn detach(&self, session: &str) {
        self.pages.borrow_mut().remove(session);
        let from = |from: &Option<String>| from.as_deref() == Some(session);
        let mut waits = self.waits.borrow_mut();
        let lost: Vec<_> = waits.extract_if(|_, wait| from(&wait.0)).collect();
        // Someone who hears that can call again at once.
        drop(waits);
        drop(lost);
    }

    /// End the browser although someone can still have it.
    pub fn shut(&self) {
        self.gone.set(true);
        self.call(None, "Browser.close", json!({}), None);
        self.program.take();
        let waits = self.waits.take();
        drop(waits);
        self.end_downloads();
    }

    /// Every page once, with the connection to the page itself.
    pub fn all(&self) -> Vec<Rc<Page>> {
        let pages = self.pages.borrow();
        let all = pages
            .iter()
            .filter_map(|(name, page)| Some((name, page.upgrade()?)));
        let whole = all.filter(|(name, page)| page.has_session(name));
        whole.map(|(_, page)| page).collect()
    }

    fn hear(&self, mut message: Value, cx: &mut App) {
        if let Some(id) = message["id"].as_u64() {
            let wait = self.waits.borrow_mut().remove(&id);
            if let Some((_, then)) = wait {
                let answer = match message["error"]["message"].as_str() {
                    Some(error) => Err(error.to_owned()),
                    None => Ok(message["result"].take()),
                };
                then(answer, cx);
            }
            return;
        }
        let mut params = message["params"].take();
        let method = text(&message["method"]);
        match (message["sessionId"].as_str(), method) {
            (Some(session), _) => {
                if self.lines.hear(session, method, &mut params) {
                    return;
                }
                let page = self.pages.borrow().get(session).and_then(Weak::upgrade);
                if let Some(page) = page {
                    page.hear(session, method, params, cx);
                }
            }
            (None, "Target.targetCreated") => self.opened(&params["targetInfo"]),
            (None, "Target.targetDestroyed") => self.closed(text(&params["targetId"]), cx),
            (None, "Browser.downloadWillBegin") => {
                if let Some(this) = self.this.upgrade() {
                    this.begin_download(&params);
                }
            }
            (None, "Browser.downloadProgress") => {
                if let Some(this) = self.this.upgrade() {
                    this.follow_download(&params, cx);
                }
            }
            _ => {}
        }
    }

    fn opened(&self, target: &Value) {
        if target["type"] != "page" {
            return;
        }
        let id = text(&target["targetId"]).to_owned();
        if !target["openerId"].is_null() {
            // The page has told the address already.
            return self.close(&id);
        }
        // The answer to a call that opened a window is there before this one.
        let (this, url) = (self.this.clone(), text(&target["url"]).to_owned());
        let context = text(&target["browserContextId"]).to_owned();
        let then: Answer = Box::new(move |_, _| {
            let Some(engine) = this.upgrade() else {
                return;
            };
            if engine.known.borrow().contains(&id) {
                return;
            }
            engine.close(&id);
            let from = engine.all().into_iter();
            for page in from.filter(|page| page.is_beside(&context)).take(1) {
                page.opened(&url);
            }
        });
        self.call(None, "Browser.getVersion", json!({}), Some(then));
    }

    /// A page can close itself. All of them close when the browser ends, but
    /// then the browser says so in a moment.
    fn closed(&self, target: &str, cx: &mut App) {
        self.known.borrow_mut().remove(target);
        let page = self.all().into_iter().find(|page| page.is_target(target));
        let Some(page) = page.map(|page| Rc::downgrade(&page)) else {
            return;
        };
        cx.spawn(async move |cx| {
            let pause = Duration::from_millis(400);
            cx.background_executor().timer(pause).await;
            cx.update(|cx| {
                if let Some(page) = page.upgrade() {
                    page.closed(cx);
                }
            });
        })
        .detach();
    }

    /// The browser has ended by itself. Its pages can load again in another.
    fn end(&self, trouble: Option<String>, cx: &mut App) {
        self.gone.set(true);
        self.program.take();
        let waits = self.waits.take();
        for (_, then) in waits.into_values() {
            then(Err("The browser has ended".into()), cx);
        }
        self.end_downloads();
        for page in self.all() {
            page.end(trouble.as_deref(), cx);
        }
    }
}

impl Route for Engine {
    fn call(&self, session: Option<&str>, method: &str, params: Value, then: Option<Reply>) {
        let then = then.map(|then| -> Answer { Box::new(move |answer, _| then(answer)) });
        Engine::call(self, session, method, params, then);
    }

    fn lines(&self) -> &Lines {
        &self.lines
    }
}
