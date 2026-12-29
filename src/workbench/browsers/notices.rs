//! What sites say with a notification, and what they read from the clipboard,
//! where the web view of the system does neither.
use super::*;
use crate::{
    webview::{End, Notice, Paste, Right},
    workbench::{clipboard, front},
};

/// One page could fill the screen. The oldest has to go then.
const MOST: usize = 8;

fn tag(id: &str, key: &str) -> String {
    format!("page {id} {key}")
}

impl Workbench {
    /// Whether somebody allowed this to the site of a page.
    fn page_may(&self, id: &str, origin: &str, right: Right) -> bool {
        let Some(page) = self.browser_page(id) else {
            return false;
        };
        let store = &self.browsers.store;
        store.right(&page.shared.key, origin, right) == Some(true)
    }

    pub(super) fn show_notice(
        &mut self,
        id: &str,
        notice: Notice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.page_may(id, &notice.origin, Right::Notifications) {
            return notice.answer(End::Error);
        }
        let tag = tag(id, &notice.key);
        let from = rights::displayed(&notice.origin);
        let title = notice.title.clone();
        let text = match notice.text.trim() {
            "" => from,
            text => format!("{text}\n{from}"),
        };
        // The checks run while somebody works with other programs.
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            let answer = self.browsers.answer;
            self.browsers.asked.push(format!("{title}: {text}"));
            return notice.answer(if answer == 0 { End::Click } else { End::Close });
        }
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        page.notices.retain(|known| *known != tag);
        page.notices.push(tag.clone());
        if page.notices.len() > MOST {
            let oldest = page.notices.remove(0);
            front::hide(&oldest, cx);
        }
        let (this, window, id) = (cx.weak_entity(), w.window_handle(), id.to_owned());
        let click = move |cx: &mut App| {
            notice.answer(End::Click);
            let _ = window.update(cx, |_, w, cx| {
                front::bring_app(w, cx);
                let _ = this.update(cx, |app, cx| {
                    if let Some(ix) = app.browser_index(&id) {
                        app.activate(ix, w, cx);
                    }
                });
            });
        };
        front::notify(tag, (title, text), click, cx);
    }

    pub(super) fn hide_notice(&mut self, id: &str, key: &str, cx: &mut App) {
        let tag = tag(id, key);
        if let Some(page) = self.browser_page_mut(id) {
            page.notices.retain(|known| *known != tag);
        }
        front::hide(&tag, cx);
    }

    pub(super) fn paste_for_page(&mut self, id: &str, paste: Paste, cx: &mut Context<Self>) {
        let may = self.page_may(id, &paste.origin, Right::Clipboard);
        let text = may.then(|| clipboard::get(cx).and_then(|item| item.text()));
        paste.answer(text.map(Option::unwrap_or_default));
    }
}
