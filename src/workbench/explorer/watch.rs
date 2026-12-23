//! Notice files that other programs add, remove or rename.
use super::*;

impl Workbench {
    /// Whether anybody would see a change. An open name field keeps its place.
    fn tree_shown(&self) -> bool {
        self.side_visible(Sidebar::Explorer) && self.expanded && !self.explorer.busy()
    }

    pub(in crate::workbench) fn watch_explorer(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(950))
                    .await;
                let Ok(stamps) = this.read_with(cx, |app, _| {
                    app.tree_shown().then(|| app.workspace.stamps())
                }) else {
                    break;
                };
                let Some(stamps) = stamps else { continue };
                let changed = cx.background_spawn(async move { stamps.changed() }).await;
                if !changed {
                    continue;
                }
                let refreshed = this.update(cx, |app, cx| {
                    if app.tree_shown() {
                        app.workspace.refresh();
                        app.search_names_again(cx);
                        cx.notify();
                    }
                });
                if refreshed.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}
