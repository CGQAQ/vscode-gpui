//! `code --install-extension` over there. As in VS Code it asks nothing,
//! because whoever can type into the terminal can run everything anyway.
use super::*;
use crate::{
    cli::extensions::there::There,
    remote::code,
    workbench::{distant::extensions::Door, host::restricted::KINDS},
};
use anyhow::anyhow;

impl Workbench {
    pub(super) fn manage_there(
        &mut self,
        order: code::Extensions,
        answer: Answer,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let link = match self.far_door() {
            Door::Open(link) => link,
            Door::Closed(reason) => return answer.give(Err(anyhow!(reason))),
        };
        let there = There {
            place: self.far_place(),
            link,
            root: self.workspace.root.clone(),
            known: self.known_there(),
            kinds: self.settings.get(KINDS, "").clone(),
        };
        if order.list.is_some() {
            cx.background_spawn(async move { answer.give(there.run(&order).0) })
                .detach();
            return;
        }
        let busy = "Wait until the window has installed the other extensions.";
        let busy = self.gallery.installing.is_some().then_some(busy);
        if let Some(reason) = busy.or(self.hindrance().map(|(_, text)| text)) {
            return answer.give(Err(anyhow!(reason)));
        }
        let names = order.install.iter().chain(&order.uninstall);
        let names: Vec<_> = names.map(|name| last_part(name)).collect();
        self.gallery.installing = Some(names.join(", "));
        self.begin_change_there();
        cx.notify();
        let done = cx.background_spawn(async move { there.run(&order) });
        cx.spawn_in(w, async move |this, cx| {
            let (text, changes) = done.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.installing = None;
                for (ids, wish) in changes.wishes {
                    app.keep_wish(&ids, wish, cx);
                }
                // Changes can restart the server, and this comes first.
                answer.give(text);
                app.look_there_again(None, w, cx);
                cx.notify();
            });
        })
        .detach();
    }
}

/// An ID, or the name of a file.
fn last_part(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}
