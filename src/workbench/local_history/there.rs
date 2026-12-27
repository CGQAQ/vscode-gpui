//! Files of another computer. Their entries stay on this one, and what happens
//! to a file is known only once the other computer has done it.
use super::*;
use crate::remote;

impl Workbench {
    /// Whether the last text of a file over there becomes an entry when the file
    /// is deleted.
    pub(in crate::workbench) fn remembers_there(&self, path: &Path) -> bool {
        remote::authority(path).is_some()
            && self.history_store().is_ok()
            && self.history_enabled(path)
    }

    /// These files or folders have another place now, over there or on their way
    /// between the two computers.
    pub(in crate::workbench) fn history_moved_there(
        &mut self,
        pairs: &[(&Path, &Path)],
        cx: &mut Context<Self>,
    ) {
        let plan = self.plan_history_moves(pairs);
        let moved = self.move_history(plan);
        let Some(store) = self.history_store().ok().filter(|_| !moved.is_empty()) else {
            return cx.notify();
        };
        let limits: std::collections::HashMap<_, _> = (moved.iter())
            .map(|(_, to)| (to.clone(), self.history_limits(to).file))
            .collect();
        let mark = cx.background_spawn(async move {
            let limit = |path: &Path| limits.get(path).copied().unwrap_or(usize::MAX);
            store.mark_moves(&moved, limit)
        });
        cx.spawn(async move |this, cx| {
            let marked = mark.await;
            let _ = this.update(cx, |app, cx| {
                if let Err(err) = marked {
                    app.log(format!("Could not add local history entry. {err}"));
                }
                app.history_changed();
                cx.notify();
            });
        })
        .detach();
    }
}
