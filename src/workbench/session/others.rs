//! Other windows with editor groups come back where they were.
use super::*;
use crate::workbench::auxiliary::Look;
use placement::Placement;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Saved {
    #[serde(deserialize_with = "Placement::read")]
    placement: Option<Placement>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    compact: bool,
    editors: Editors,
}

/// The list of windows is only an extra, so a mistake in it loses no files.
pub(super) fn read<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Vec<Saved>, D::Error> {
    let list = Vec::<Value>::deserialize(source)?.into_iter();
    let known = list.filter_map(|value| serde_json::from_value(value).ok());
    Ok(known.take(16).collect())
}

impl Workbench {
    pub(super) fn saved_windows(&self) -> Vec<Saved> {
        let windows = self.groups.windows().skip(1).filter_map(|id| {
            let plan = self.groups.plan(id)?;
            let mut slots = vec![None; self.tabs.len()];
            let (panes, recent_editors) = (plan.groups.clone())
                .map(|group| self.saved_group(group, &mut slots))
                .unzip();
            Some(Saved {
                placement: Some(self.auxiliary.peer(id)?.placement.clone()),
                compact: self.groups.is_compact(id),
                editors: Editors {
                    panes,
                    recent_editors,
                    recent_groups: plan.recent,
                    empty_groups: plan.empty,
                    locked_groups: plan.locked,
                    maximized: plan.maximized,
                    split: plan.layout.root().1,
                    layout: Some(plan.layout),
                    focused: plan.focused,
                    stacked: plan.stacked,
                },
            })
        });
        let has_tabs = |saved: &Saved| saved.editors.panes.iter().any(|pane| !pane.is_empty());
        windows.filter(has_tabs).collect()
    }

    /// The editors of a group, and the order in which they were used.
    fn saved_group(&self, group: usize, slots: &mut [Option<usize>]) -> (Vec<Entry>, Vec<usize>) {
        let mut pane = vec![];
        for (slot, &ix) in self.groups.indices(group).iter().enumerate() {
            let entry = self.saved_terminal(group, slot, ix);
            let Some(entry) = entry.or_else(|| self.saved_media(group, slot, ix)) else {
                continue;
            };
            slots[ix] = Some(pane.len());
            pane.push(entry);
        }
        (pane, remap_recent(self.groups.recent_editors(group), slots))
    }

    pub(super) fn saved_terminal(&self, group: usize, slot: usize, ix: usize) -> Option<Entry> {
        let Some(Tab::Terminal(page)) = self.tabs.get(ix) else {
            return None;
        };
        Some(Entry {
            terminal: Some(page.shell()?),
            selected: self.groups.selected(group) == Some(ix),
            pinned: slot < self.groups.pinned_count(group),
            ..Default::default()
        })
    }

    /// A picture, sound, video or PDF file.
    pub(super) fn saved_media(&self, group: usize, slot: usize, ix: usize) -> Option<Entry> {
        let Some(Tab::Image(page)) = self.tabs.get(ix) else {
            return None;
        };
        Some(Entry {
            path: Some(page.path.clone()),
            image: Some(page.view()),
            media: Some(page.kind).filter(|kind| *kind != Default::default()),
            selected: self.groups.selected(group) == Some(ix),
            pinned: slot < self.groups.pinned_count(group),
            preview: self.groups.preview(group) == Some(ix),
            ..Default::default()
        })
    }

    /// None if the file is gone, or is another one now.
    pub(super) fn recall_media(
        &mut self,
        entry: &Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let path = entry.path.clone()?;
        let same = workspace::canonicalize(&path).is_ok_and(|same| same == path);
        if !path.is_file() || !same {
            return None;
        }
        let kind = entry.media.unwrap_or_default();
        Some(self.add_media(path, kind, entry.image?, w, cx))
    }

    pub(super) fn restore_windows(
        &mut self,
        windows: Vec<Saved>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for saved in windows {
            self.restore_window(saved, w, cx);
        }
    }

    fn restore_window(&mut self, saved: Saved, w: &mut Window, cx: &mut Context<Self>) {
        let state = saved.editors;
        let Some(placement) = saved.placement else {
            return;
        };
        let layout = state.layout.unwrap_or_default();
        if layout.count() != state.panes.len() || state.panes.len() > 32 {
            return;
        }
        let mut panes = vec![];
        for pane in state.panes {
            let tabs = pane.into_iter().map(|entry| {
                let ix = match entry.image {
                    Some(_) => self.recall_media(&entry, w, cx)?,
                    None => self.recall_terminal_editor(entry.terminal?)?,
                };
                let preview = entry.preview && !entry.pinned;
                Some((ix, entry.pinned, preview, entry.selected))
            });
            panes.push(tabs.collect::<Vec<_>>());
        }
        if panes.iter().flatten().flatten().next().is_none() {
            return;
        }
        let look = Look {
            placement,
            compact: saved.compact,
        };
        let first = self.add_window(look, w, cx);
        self.groups.arrange(first, layout, state.stacked);
        for (at, pane) in panes.iter_mut().enumerate() {
            let group = first + at;
            for &(ix, pinned, preview, _) in pane.iter().flatten() {
                self.groups.restore_tab(group, ix);
                self.groups.set_pinned(ix, pinned);
                if preview {
                    self.groups.preview_tab(ix);
                }
            }
            let shown = pane.iter().flatten().find(|(.., selected)| *selected);
            let shown = shown.or(pane.iter().flatten().next()).copied();
            if let Some((ix, ..)) = shown {
                self.groups.show(ix);
            }
            let mut slots: Vec<_> = pane.iter().map(|tab| tab.map(|(ix, ..)| ix)).collect();
            if let Some(order) = state.recent_editors.get(at) {
                let order = remap_recent(order, &mut slots);
                self.groups.restore_recent_editors(group, &order);
            }
            self.groups
                .set_locked(group, state.locked_groups.contains(&at));
        }
        self.groups.recall_order(first, &state.recent_groups);
        self.groups.maximize_in(first, state.maximized);
        // Shells that are gone leave no empty groups behind.
        for at in (0..panes.len()).rev() {
            if panes[at].iter().flatten().next().is_none() && !state.empty_groups.contains(&at) {
                self.groups.close_empty(first + at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_window_does_not_lose_the_others() {
        #[derive(Deserialize)]
        struct Holder {
            #[serde(deserialize_with = "read")]
            windows: Vec<Saved>,
        }
        let good = json!({
            "placement": {"display": null, "frame": [1., 2., 300., 200.], "focused": true},
            "editors": {
                "panes": [[]], "recent_editors": [], "recent_groups": [], "empty_groups": [],
                "locked_groups": [], "maximized": false, "layout": null, "focused": 0,
                "split": 0.5, "stacked": false,
            },
        });
        let text = json!({"windows": [{"placement": 4}, good, null]}).to_string();
        let Holder { windows } = serde_json::from_str(&text).unwrap();
        assert_eq!(windows.len(), 1);
        assert!(windows[0].placement.is_some() && !windows[0].compact);
    }
}
