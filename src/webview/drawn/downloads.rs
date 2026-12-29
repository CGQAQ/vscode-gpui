//! Files that a page of a browser tab wants to save. They come into a folder
//! that goes away, and only from there to the place that someone has chosen.
use super::{
    super::{
        Ask, Download,
        browser::{Reporter, places},
    },
    engine::Engine,
    program,
};
use anyhow::Result;
use gpui::{App, AsyncApp};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Downloads {
    folder: RefCell<Option<program::Temporary>>,
    /// By the numbers that the browser gives them.
    open: RefCell<HashMap<String, Saving>>,
}

struct Saving {
    url: String,
    name: String,
    asked: bool,
    /// The browser has all of it.
    complete: bool,
    target: Option<PathBuf>,
    reporter: Reporter,
    /// Where the page keeps its cookies, if that is a place of its own.
    context: Option<String>,
    /// A file goes on when its tab closes, so its browser has to stay.
    _engine: Rc<Engine>,
}

/// The new file takes the place of the one before only when it is complete.
fn put(from: &Path, target: &Path) -> Result<()> {
    let near = places::beside(target);
    if fs::rename(from, &near).is_err() {
        // It is on another disk.
        if let Err(error) = fs::copy(from, &near) {
            let _ = fs::remove_file(&near);
            return Err(error.into());
        }
        let _ = fs::remove_file(from);
    }
    let put = fs::rename(&near, target);
    if put.is_err() {
        let _ = fs::remove_file(&near);
    }
    Ok(put?)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

impl Engine {
    /// Hear of the files that pages of this context want to save.
    pub fn listen_to_downloads(&self, context: Option<&str>) -> Result<()> {
        let mut folder = self.downloads.folder.borrow_mut();
        let folder = match &mut *folder {
            Some(folder) => folder,
            none => none.insert(program::temporary(&self.browser)?),
        };
        // The name of the file stays with the app, as a site has chosen it.
        let mut wish = json!({"behavior": "allowAndName", "eventsEnabled": true,
            "downloadPath": folder.path()});
        if let Some(context) = context {
            wish["browserContextId"] = context.into();
        }
        self.call(None, "Browser.setDownloadBehavior", wish, None);
        Ok(())
    }

    fn downloaded(&self, id: &str) -> Option<PathBuf> {
        let plain = |id: &str| id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let folder = self.downloads.folder.borrow();
        Some(folder.as_ref().filter(|_| plain(id))?.path().join(id))
    }

    pub fn begin_download(self: &Rc<Self>, params: &Value) {
        let frame = text(&params["frameId"]);
        let mut tabs = self.all();
        tabs.sort_by_key(|page| !page.has_frame(frame));
        let tab = tabs.iter().find_map(|page| Some((page, page.reporter()?)));
        let Some((page, reporter)) = tab else {
            return;
        };
        let saving = Saving {
            url: text(&params["url"]).to_owned(),
            name: places::last_name(text(&params["suggestedFilename"])),
            asked: false,
            complete: false,
            target: None,
            reporter: reporter.clone(),
            context: page.context(),
            _engine: self.clone(),
        };
        let id = text(&params["guid"]).to_owned();
        self.downloads.open.borrow_mut().insert(id, saving);
    }

    pub fn follow_download(self: &Rc<Self>, params: &Value, cx: &mut App) {
        let id = text(&params["guid"]);
        let mut open = self.downloads.open.borrow_mut();
        let Some(saving) = open.get_mut(id) else {
            return;
        };
        match text(&params["state"]) {
            "canceled" => {
                if let Some(saving) = open.remove(id) {
                    drop(open);
                    self.lose(id, saving);
                }
                return;
            }
            "completed" => saving.complete = true,
            _ => {}
        }
        if !std::mem::replace(&mut saving.asked, true) {
            let size = params["totalBytes"].as_f64().filter(|size| *size > 0.);
            let folder = std::env::home_dir().unwrap_or_default().join("Downloads");
            let (this, own, app) = (Rc::downgrade(self), id.to_owned(), cx.to_async());
            let download = Download::new(
                saving.url.clone(),
                folder.join(&saving.name),
                size.map(|size| size as u64),
                move |target| {
                    if let Some(engine) = this.upgrade() {
                        engine.decide_download(&own, target, &app);
                    }
                },
            );
            let reporter = saving.reporter.clone();
            drop(open);
            return reporter.ask(Ask::Download(download));
        }
        if saving.complete && saving.target.is_some() {
            drop(open);
            self.finish_download(id, &cx.to_async());
        }
    }

    fn decide_download(&self, id: &str, target: Option<&Path>, cx: &AsyncApp) {
        let mut open = self.downloads.open.borrow_mut();
        let Some(saving) = open.get_mut(id) else {
            return;
        };
        if let Some(target) = target {
            saving.target = Some(target.to_owned());
            if saving.complete {
                drop(open);
                self.finish_download(id, cx);
            }
            return;
        }
        let saving = open.remove(id);
        drop(open);
        if let Some(saving) = saving.filter(|saving| !saving.complete) {
            let mut wish = json!({"guid": id});
            if let Some(context) = saving.context {
                wish["browserContextId"] = context.into();
            }
            self.call(None, "Browser.cancelDownload", wish, None);
        }
        if let Some(file) = self.downloaded(id) {
            let _ = fs::remove_file(file);
        }
    }

    fn finish_download(&self, id: &str, cx: &AsyncApp) {
        let saving = self.downloads.open.borrow_mut().remove(id);
        let Some((saving, file)) = saving.zip(self.downloaded(id)) else {
            return;
        };
        let Some(path) = saving.target.clone() else {
            return;
        };
        let there = path.clone();
        let executor = cx.background_executor();
        let done = executor.spawn(async move { put(&file, &there).is_ok() });
        cx.spawn(async move |_| {
            let complete = done.await;
            (saving.reporter).ask(Ask::Downloaded { path, complete });
        })
        .detach();
    }

    /// The network broke off, or the disk is full.
    fn lose(&self, id: &str, saving: Saving) {
        if let Some(file) = self.downloaded(id) {
            let _ = fs::remove_file(file);
        }
        if let Some(path) = saving.target {
            let complete = false;
            (saving.reporter).ask(Ask::Downloaded { path, complete });
        }
    }

    pub fn end_downloads(&self) {
        let open = self.downloads.open.take();
        for (id, saving) in open {
            if saving.asked {
                self.lose(&id, saving);
            }
        }
    }
}
