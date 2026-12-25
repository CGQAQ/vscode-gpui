//! Pages of the web are windows of the system over ours. A page goes along
//! when its tab is in another window, and keeps what is in it: a form, the
//! place where you read, and a song that plays.
use super::*;
use anyhow::{Context as _, Result};
use gpui::{AppContext, FocusHandle};

impl Tab {
    /// Bring the pages of a tab into a window, if they are in another one.
    #[cfg(any(target_os = "macos", windows))]
    fn enter(&mut self, app: &WeakEntity<Workbench>, w: &mut Window, cx: &mut App) -> Result<()> {
        match self {
            Tab::Browser(page) => {
                if page.browser.enter(w, cx)? {
                    page.follow(app.clone(), w, cx);
                }
            }
            Tab::Notebook(book) | Tab::Twin(book) => book.enter(false, app, w, cx)?,
            tab => {
                if let Some(pane) = tab.pane_mut()
                    && pane.panel.enter(w, cx)?
                {
                    pane.follow(app.clone(), w, cx);
                }
            }
        }
        Ok(())
    }
}

/// Hear when a page gets the keyboard. A click in it does not reach the window.
pub(in crate::workbench) fn used(
    app: WeakEntity<Workbench>,
    page: FocusHandle,
    w: &mut Window,
    cx: &mut App,
    mut heard: impl FnMut(&mut Workbench, &FocusHandle, &mut Window, &mut Context<Workbench>) + 'static,
) -> Subscription {
    let focus = page.clone();
    w.on_focus_in(&focus, cx, move |w, cx| {
        let _ = app.update(cx, |app, cx| heard(app, &page, w, cx));
    })
}

impl Workbench {
    /// Bring all pages into the windows that show their tabs.
    #[cfg(any(target_os = "macos", windows))]
    pub(super) fn settle_webs(&mut self, cx: &mut Context<Self>) {
        let app = cx.weak_entity();
        let mut failures = vec![];
        // An output of a notebook can have a tab of its own.
        let output = self.output_tab().map(|ix| self.window_of_tab(ix));
        let output = output.and_then(|window| self.handle_of(window, cx.entity_id()));
        for ix in 0..self.tabs.len() {
            // A window that is busy right now gets it the next time.
            if let Some(window) = self.handle_of(self.window_of_tab(ix), cx.entity_id()) {
                let tab = &mut self.tabs[ix];
                let entered = window.update(cx, |_, w, cx| tab.enter(&app, w, cx));
                failures.extend(entered.ok().and_then(Result::err));
            }
            if let Tab::Notebook(book) = &mut self.tabs[ix]
                && let Some(window) = output
            {
                let entered = window.update(cx, |_, w, cx| book.enter(true, &app, w, cx));
                failures.extend(entered.ok().and_then(Result::err));
            }
        }
        self.settle_insets(cx);
        for error in failures {
            self.message("error", format!("Could not move a page. {error}"), cx);
        }
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    pub(super) fn settle_webs(&mut self, _: &mut Context<Self>) {}

    /// Do something in the window that shows a tab, or in the main window.
    pub(in crate::workbench) fn beside_tab<C: AppContext, R>(
        this: &WeakEntity<Self>,
        cx: &mut C,
        find: impl FnOnce(&Self) -> Option<usize>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> R,
    ) -> Result<R> {
        let entity = this.upgrade().context("the workbench is closed")?;
        let id = entity.entity_id();
        let window = cx.read_entity(&entity, |app, _| {
            app.handle_of(app.window_of_tab(find(app)?), id)
        });
        bound::enter(&entity, window, cx, run)
    }
}
