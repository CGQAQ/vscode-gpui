//! A search whose file is on another computer. The window doesn't wait for a
//! save, and what the user changes meanwhile stays unsaved.
use super::{saved::Plan, *};
use crate::{disk::there::Replace, remote};
use anyhow::{Context as _, Result};
use saving::Reason;

impl Workbench {
    /// Whether this save goes over the connection. Whoever waits for it hears
    /// of it at its end.
    pub(in crate::workbench) fn save_search_there(
        &mut self,
        ix: usize,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Search(page)) = self.tabs.get(ix) else {
            return false;
        };
        let Some(path) = page.path().filter(|path| remote::is(path)) else {
            return false;
        };
        let (id, path) = (page.id(), path.to_owned());
        self.write_search(id, path, false, w, cx, move |app, result, w, cx| match app
            .search_editor_index(id)
        {
            Some(ix) => app.wrote(ix, reason, result, w, cx),
            None => {
                if let Reason::Extension(request) = reason {
                    app.reply(request, result.is_ok(), Value::Null);
                }
            }
        });
        true
    }

    /// Give a search a file over there. The receiver gets something when it is
    /// written, and only closes if that fails.
    pub(in crate::workbench) fn save_search_as_there(
        &mut self,
        ix: usize,
        path: PathBuf,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<async_channel::Receiver<()>> {
        let Some(Tab::Search(page)) = self.tabs.get(ix) else {
            anyhow::bail!("No Search Editor selected")
        };
        let id = page.id();
        // Say at once if the name can't be used.
        self.plan_search(ix, Some(path.clone()), cx)?;
        let (tell, done) = async_channel::bounded(1);
        self.write_search(id, path, true, w, cx, move |app, result, w, cx| {
            if let Err(error) = result {
                return app.message("error", format!("{error:#}"), cx);
            }
            if reason == Reason::Close
                && let Some(ix) = app.search_editor_index(id)
            {
                app.remove(ix, w, cx);
            }
            let _ = tell.try_send(());
        });
        Ok(done)
    }

    fn write_search(
        &mut self,
        id: u64,
        path: PathBuf,
        renamed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<()>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (over, before) = self.queue_save(&path);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(before) = before {
                let _ = before.recv().await;
            }
            let plan = this.update(cx, |app, cx| {
                let ix = app.search_editor_index(id);
                let ix = ix.context("The search was closed")?;
                app.plan_search(ix, renamed.then_some(path), cx)
            });
            let written = match plan.and_then(|plan| plan) {
                Ok(Some(plan)) => {
                    let work = cx.background_spawn(async move {
                        let saved = send(&plan).await;
                        (plan, saved)
                    });
                    Ok(Some(work.await))
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            let _ = this.update_here(cx, |app, w, cx| {
                let result = written.and_then(|written| {
                    let Some((plan, saved)) = written else {
                        return Ok(());
                    };
                    match app.search_editor_index(id) {
                        Some(ix) => app.search_saved(ix, plan, saved, w, cx),
                        None => saved.map(drop),
                    }
                });
                then(app, result, w, cx);
            });
            drop(over);
        })
        .detach();
    }
}

async fn send(plan: &Plan) -> Result<document::FileContents> {
    let old = &plan.previous;
    let (bytes, contents) = document::prepared(&plan.contents, old, old.crlf, old.format())?;
    // The dialog has asked already whether a new name may replace a file.
    let replace = Replace {
        newer: plan.renamed,
        locked: false,
    };
    saving::there::write(&plan.path, &bytes, old, contents, replace).await
}
