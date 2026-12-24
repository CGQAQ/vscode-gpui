//! Close the editors used longest ago once too many are open.
use super::*;

struct Open {
    ix: usize,
    dirty: bool,
    /// Pinned, new or running. It counts, but it never closes.
    stays: bool,
}

/// The editors to close. `open` lists the most recently used one first.
fn surplus(open: &[Open], limit: usize, skip_dirty: bool) -> Vec<usize> {
    let counted = open.iter().filter(|tab| !(skip_dirty && tab.dirty));
    let extra = counted.clone().count().saturating_sub(limit);
    counted
        .rev()
        .filter(|tab| !tab.dirty && !tab.stays)
        .take(extra)
        .map(|tab| tab.ix)
        .collect()
}

impl Workbench {
    /// Lock the group of a new editor and apply the limit. The caller still
    /// uses tab indices, so this waits until it is done.
    pub(super) fn after_open(&self, opened: usize, w: &mut Window, cx: &mut Context<Self>) {
        let id = self.tabs[opened].tab_id();
        cx.defer_here(w, move |app, w, cx| {
            if let Some(ix) = app.tabs.iter().position(|tab| tab.tab_id() == id) {
                app.auto_lock(ix);
                app.show_defaults_beside(ix, w, cx);
                app.close_surplus(&id, w, cx);
            }
        });
    }

    fn close_surplus(&mut self, opened: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.get("workbench.editor.limit.enabled", "") != true {
            return;
        }
        let get = |key: &str| {
            self.settings
                .get(&format!("workbench.editor.limit.{key}"), "")
        };
        let limit = get("value").as_u64().unwrap_or(10);
        let Some(limit) = usize::try_from(limit).ok().filter(|&limit| limit > 0) else {
            return;
        };
        let skip_dirty = get("excludeDirty") == true;
        let order = self.groups.editor_order(editor_switch::Order::Recent);
        let open = |keep: &dyn Fn(usize) -> bool| {
            let tabs = order.iter().copied().filter(|&ix| keep(ix));
            tabs.filter(|&ix| !self.tabs[ix].doc().is_some_and(|doc| doc.preloaded))
                .map(|ix| {
                    let tab = &self.tabs[ix];
                    let running =
                        matches!(tab, Tab::Terminal(page) if self.terminal_running(page, cx));
                    Open {
                        ix,
                        dirty: self.has_changes(ix),
                        stays: self.groups.is_pinned(ix) || running || tab.tab_id() == opened,
                    }
                })
                .collect::<Vec<_>>()
        };
        let close = if get("perEditorGroup") == true {
            (0..self.groups.len())
                .flat_map(|group| {
                    let own = open(&|ix| self.groups.group_of(ix) == Some(group));
                    surplus(&own, limit, skip_dirty)
                })
                .collect()
        } else {
            surplus(&open(&|_| true), limit, skip_dirty)
        };
        if !close.is_empty() {
            self.remove_tabs(close, &[], true, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_editors_close_except_changed_and_pinned_ones() {
        let tab = |ix, dirty, stays| Open { ix, dirty, stays };
        let open = [
            tab(4, false, true),
            tab(1, true, false),
            tab(0, false, false),
            tab(3, false, true),
            tab(2, false, false),
        ];
        assert!(surplus(&open, 5, false).is_empty());
        assert_eq!(surplus(&open, 4, false), [2]);
        assert_eq!(surplus(&open, 3, false), [2, 0]);
        // Everything else has to stay, even above the limit.
        assert_eq!(surplus(&open, 1, false), [2, 0]);
        assert!(surplus(&open, 4, true).is_empty());
        assert_eq!(surplus(&open, 3, true), [2]);
    }
}
