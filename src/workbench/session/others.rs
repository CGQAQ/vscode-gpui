//! Other windows with editor groups come back where they were.
use super::tabs::{Places, Recall};
use super::*;
use crate::workbench::auxiliary::Look;
use placement::Placement;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Saved {
    #[serde(default)]
    window: u64,
    /// The number of its first group in all windows, which views of a text in
    /// other groups refer to.
    #[serde(default)]
    first: usize,
    #[serde(deserialize_with = "Placement::read")]
    placement: Option<Placement>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    compact: bool,
    pub editors: Editors,
}

/// What an earlier version kept of the window with an editor.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Part {
    /// Editors with one number were in one window.
    pub window: u64,
    pub shown: bool,
    pub compact: bool,
}

impl Part {
    pub fn read<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Option<Self>, D::Error> {
        let value = Value::deserialize(source)?;
        Ok(serde_json::from_value(value).ok())
    }
}

impl Saved {
    /// `window` had the keyboard at the end.
    pub fn had_focus(&mut self, window: Option<u64>) {
        if let Some(place) = &mut self.placement {
            place.focused = window == Some(self.window);
        }
    }
}

/// A window that nobody can read loses no others.
pub(super) fn read<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Vec<Saved>, D::Error> {
    let list = Vec::<Value>::deserialize(source)?.into_iter();
    let known = list.filter_map(|value| serde_json::from_value(value).ok());
    Ok(known.collect())
}

impl Workbench {
    /// `first` groups are in the main window.
    pub(super) fn saved_windows(&self, mut first: usize, places: &mut Places) -> Vec<Saved> {
        let windows = self.groups.windows().skip(1).filter_map(|id| {
            let plan = self.groups.plan(id)?;
            let start = first;
            let (panes, recent_editors) = (plan.groups.clone().enumerate())
                .map(|(at, group)| self.saved_group(start + at, group, &[], places))
                .unzip::<_, _, Vec<_>, _>();
            first += panes.len();
            Some(Saved {
                window: id,
                first: start,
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
                    windows: vec![],
                },
            })
        });
        let pages = self.webview_drafts();
        let has_tabs = |saved: &Saved| {
            let groups = saved.first..saved.first + saved.editors.panes.len();
            saved.editors.panes.iter().any(|pane| !pane.is_empty())
                || pages.iter().any(|page| groups.contains(&page.column))
        };
        windows.filter(has_tabs).collect()
    }

    /// Whether an extension will bring a page back into a group, which has its
    /// number from when it was saved.
    pub(super) fn awaits_page(&self, group: usize) -> bool {
        let mut pages = self.pending_webviews.iter();
        !self.disable_extensions && pages.any(|page| page.column == group)
    }

    pub(super) fn await_pages(&mut self, recall: &Recall) {
        for page in &mut self.pending_webviews {
            let group = recall.groups.get(&page.column);
            if let Some(group) = group.and_then(|id| self.groups.with_id(*id)) {
                page.column = group;
            }
        }
    }

    /// None if the file is gone, or is another one now.
    pub(super) fn recall_media(
        &mut self,
        entry: &Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let path = entry.path.clone()?;
        let is_there = match crate::remote::is(&path) {
            true => crate::disk::metadata(&path).is_ok_and(|meta| meta.file),
            false => {
                path.is_file() && workspace::canonicalize(&path).is_ok_and(|same| same == path)
            }
        };
        if !is_there {
            return None;
        }
        let kind = entry.media.unwrap_or_default();
        Some(self.add_media(path, kind, entry.image?, w, cx))
    }

    pub(super) fn restore_windows(
        &mut self,
        windows: Vec<Saved>,
        recall: &mut Recall,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for saved in windows {
            self.restore_window(saved, recall, w, cx);
        }
        self.restore_earlier(std::mem::take(&mut recall.earlier), w, cx);
    }

    /// Bring the editors of an earlier version into windows of their own.
    fn restore_earlier(
        &mut self,
        tabs: Vec<(String, Placement, Part)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut windows = BTreeMap::<u64, u64>::new();
        for (tab, placement, part) in tabs {
            let id = *windows.entry(part.window).or_insert_with(|| {
                let compact = part.compact;
                let group = self.add_window(Look { placement, compact }, w, cx);
                self.groups.window_of(group)
            });
            let ix = self.tabs.iter().position(|other| other.tab_id() == tab);
            // The groups before it can go with their last tab.
            let group = self.groups.groups_in(id).start;
            let Some(ix) = ix else { continue };
            let shown = self.groups.selected(group);
            self.put_tab(ix, group, self.groups.indices(group).len());
            if let Some(shown) = shown.filter(|_| !part.shown) {
                self.groups.show(shown);
            }
        }
        if !windows.is_empty() {
            let shown = self.groups.selected(self.groups.focused());
            self.activate(shown.unwrap_or(NO_EDITOR), w, cx);
        }
    }

    fn restore_window(
        &mut self,
        saved: Saved,
        recall: &mut Recall,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut state = saved.editors;
        // A place that makes no sense is no reason to lose the text.
        let look = match saved.placement {
            Some(placement) => Look {
                placement,
                compact: saved.compact,
            },
            None => self.look_near(w, saved.compact, cx),
        };
        let layout = state.grid();
        let first = self.add_window(look, w, cx);
        self.groups.arrange(first, layout, state.stacked);
        let mut panes = vec![];
        for (at, pane) in std::mem::take(&mut state.panes).into_iter().enumerate() {
            panes.push(self.recall_group(saved.first + at, first + at, pane, recall, w, cx));
        }
        for (at, pane) in panes.iter().enumerate() {
            let group = first + at;
            let shown = pane.iter().flatten().find(|tab| tab.selected);
            if let Some(tab) = shown.or(pane.iter().flatten().next()) {
                self.groups.show(tab.ix);
            }
            let mut slots: Vec<_> = pane.iter().map(|tab| Some((*tab)?.ix)).collect();
            if let Some(order) = state.recent_editors.get(at) {
                let order = remap_recent(order, &mut slots);
                self.groups.restore_recent_editors(group, &order);
            }
            self.groups
                .set_locked(group, state.locked_groups.contains(&at));
        }
        self.groups.recall_order(first, &state.recent_groups);
        self.groups.maximize_in(first, state.maximized);
        for at in 0..panes.len() {
            (recall.groups).insert(saved.first + at, self.groups.id(first + at));
        }
        // Files and shells that are gone leave no empty groups behind.
        let awaited = |at: usize| self.awaits_page(saved.first + at);
        let awaited: Vec<_> = (0..panes.len()).map(awaited).collect();
        let any = panes.iter().flatten().flatten().next().is_some() || awaited.contains(&true);
        for at in (0..panes.len()).rev() {
            let empty = panes[at].iter().flatten().next().is_none() && !awaited[at];
            if empty && !(any && state.empty_groups.contains(&at)) {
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
        assert_eq!(windows[0].editors.grid().count(), 1);
    }
}
