//! Close one or several editors. A single question covers every unsaved file,
//! so that Cancel leaves all of them open.
use super::*;
use std::collections::BTreeSet;

pub(super) const OTHERS: &str = "workbench.action.closeOtherEditors";
pub(super) const LEFT: &str = "workbench.action.closeEditorsToTheLeft";
pub(super) const RIGHT: &str = "workbench.action.closeEditorsToTheRight";
pub(super) const GROUP: &str = "workbench.action.closeEditorsInGroup";
pub(super) const SAVED: &str = "group.closeSaved";
pub(super) const WHOLE_GROUP: &str = "workbench.action.closeEditorsAndGroup";
pub(super) const OTHER_GROUPS: &str = "workbench.action.closeEditorsInOtherGroups";
pub(super) const EVERYWHERE: &str = "workbench.action.closeEditorInAllGroups";
pub(super) const ALL: &str = "workbench.action.closeAllEditors";
pub(super) const ALL_GROUPS: &str = "workbench.action.closeAllGroups";
pub(super) const PINNED: &str = "workbench.action.closeActivePinnedEditor";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        OTHERS
            | LEFT
            | RIGHT
            | GROUP
            | SAVED
            | WHOLE_GROUP
            | OTHER_GROUPS
            | EVERYWHERE
            | ALL
            | ALL_GROUPS
            | PINNED
    )
}

/// How the user asked to close a pinned editor.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum By {
    Keyboard,
    Mouse,
}

/// Name a few files. The rest only add to the count.
fn listed(titles: &[&str]) -> String {
    const SHOWN: usize = 10;
    let mut text = titles
        .iter()
        .take(SHOWN)
        .map(|title| format!("{title}\n"))
        .collect::<String>();
    if let Some(more @ 1..) = titles.len().checked_sub(SHOWN) {
        text.push_str(&format!("and {more} more\n"));
    }
    text
}

impl Workbench {
    /// The editors a command closes, then the groups that must go with them.
    fn closing(&self, id: &str, group: usize, ix: Option<usize>) -> (Vec<usize>, Vec<usize>) {
        let groups = &self.groups;
        let unpinned = |group| {
            groups
                .indices(group)
                .iter()
                .copied()
                .skip(groups.pinned_count(group))
        };
        // Every tab in a strip on one side of the chosen one.
        let side = |right: bool| {
            let slot = groups
                .indices(group)
                .iter()
                .position(|&i| Some(i) == ix)
                .unwrap_or_default();
            groups
                .indices(group)
                .iter()
                .copied()
                .enumerate()
                .skip(groups.pinned_count(group))
                .filter(move |&(at, _)| if right { at > slot } else { at < slot })
                .map(|(_, i)| i)
                .collect()
        };
        let every = 0..groups.len();
        let tabs = match id {
            OTHERS => {
                let stay = ix.map_or(vec![], |ix| self.together(ix));
                unpinned(group).filter(|i| !stay.contains(i)).collect()
            }
            LEFT => side(false),
            RIGHT => side(true),
            GROUP => unpinned(group).collect(),
            SAVED => unpinned(group)
                .filter(|&i| {
                    let tab = &self.tabs[i];
                    !matches!(tab, Tab::Terminal(_)) && !self.has_changes(i) && !self.saving_now(i)
                })
                .collect(),
            WHOLE_GROUP => return (groups.indices(group).to_vec(), vec![group]),
            OTHER_GROUPS => every.filter(|&g| g != group).flat_map(unpinned).collect(),
            EVERYWHERE => (0..self.tabs.len())
                .filter(|&i| {
                    let model = |i: Option<usize>| i.and_then(|i| self.own_index(i));
                    let same = model(ix).is_some() && model(ix) == model(Some(i));
                    !self.groups.is_inner(i) && (Some(i) == ix || same)
                })
                .collect(),
            ALL => every.flat_map(unpinned).collect(),
            ALL_GROUPS => {
                let tabs = every.clone().flat_map(|g| groups.indices(g).to_vec());
                return (tabs.collect(), every.collect());
            }
            _ => ix.map_or(vec![], |ix| self.together(ix)),
        };
        (tabs, Vec::new())
    }

    /// Run a close command on the given tab, or on the active one.
    pub(super) fn close_editors(
        &mut self,
        id: &str,
        ix: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group = ix
            .and_then(|ix| self.groups.group_of(ix))
            .unwrap_or_else(|| self.groups.focused());
        let ix = ix.or_else(|| self.groups.selected(group));
        if let Some(ix) = ix.filter(|_| matches!(id, OTHERS | RIGHT)) {
            // The editors that stay are no longer previews.
            for ix in self.together(ix) {
                self.keep_preview(ix, cx);
            }
        }
        let (tabs, groups) = self.closing(id, group, ix);
        self.close_all(&tabs, &groups, w, cx);
    }

    /// Close the active editor. A pinned one stays open by default, and the
    /// command moves on to the last used editor that is not pinned.
    pub(super) fn close_active(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.keeps_pinned(self.active, By::Keyboard) {
            let next = [editor_switch::Order::Group, editor_switch::Order::Recent]
                .into_iter()
                .flat_map(|order| self.groups.editor_order(order))
                .find(|&ix| !self.groups.is_pinned(ix));
            if let Some(next) = next {
                self.activate(next, w, cx);
            }
            return;
        }
        let mut tabs = self.together(self.active);
        tabs.retain(|ix| !self.keeps_pinned(*ix, By::Keyboard));
        self.close_all(&tabs, &[], w, cx);
    }

    pub(super) fn keeps_pinned(&self, ix: usize, by: By) -> bool {
        let rule = self
            .settings
            .get("workbench.editor.preventPinnedEditorClose", "");
        self.groups.is_pinned(ix)
            && match rule.as_str().unwrap_or("keyboardAndMouse") {
                "never" => false,
                "keyboard" => by == By::Keyboard,
                "mouse" => by == By::Mouse,
                _ => true,
            }
    }

    pub(super) fn close(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        if ix < self.tabs.len() {
            self.close_all(&[ix], &[], w, cx);
        }
    }

    /// Another program removed a file without unsaved changes.
    pub(super) fn close_deleted(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let model = self.index(path);
        let tabs = (0..self.tabs.len())
            .filter(|&ix| model.is_some() && self.model_index(ix) == model)
            .filter(|&ix| !self.groups.is_inner(ix))
            .collect();
        self.remove_tabs(tabs, &[], true, w, cx);
    }

    fn saving_now(&self, ix: usize) -> bool {
        match &self.tabs[ix] {
            Tab::Virtual(doc) => doc.saving(),
            Tab::Notebook(book) | Tab::Twin(book) => book.saving(),
            _ => false,
        }
    }

    /// One editor for each file whose changes would be lost. A file that is
    /// also open in a tab that stays keeps its changes there.
    pub(super) fn losing(&self, tabs: &[usize]) -> Vec<usize> {
        self.last_views(tabs, |ix| self.tabs[ix].dirty())
    }

    fn last_views(&self, tabs: &[usize], wanted: impl Fn(usize) -> bool) -> Vec<usize> {
        let closing = tabs.iter().copied().collect::<BTreeSet<_>>();
        let kept = (0..self.tabs.len())
            .filter(|ix| !closing.contains(ix))
            .filter_map(|ix| self.own_index(ix))
            .collect::<BTreeSet<_>>();
        let mut seen = BTreeSet::new();
        closing
            .into_iter()
            .filter(|&ix| wanted(ix))
            .filter(|&ix| {
                let model = self.own_index(ix).unwrap_or(ix);
                !kept.contains(&model) && seen.insert(model)
            })
            .collect()
    }

    /// These tabs with the editors inside of them, which close too.
    fn with_inner(&self, tabs: Vec<usize>) -> Vec<usize> {
        let inner = tabs.iter().flat_map(|&ix| self.groups.inside(ix));
        let inner = Vec::from_iter(inner);
        tabs.into_iter().chain(inner).collect()
    }

    fn find_tabs(&self, ids: &[String]) -> Vec<usize> {
        ids.iter()
            .filter_map(|id| self.tabs.iter().position(|tab| tab.tab_id() == *id))
            .collect()
    }

    pub(super) fn close_all(
        &mut self,
        tabs: &[usize],
        groups: &[usize],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = |app: &Self, tabs: &[usize]| {
            tabs.iter()
                .map(|&ix| app.tabs[ix].tab_id())
                .collect::<Vec<_>>()
        };
        let outer: Vec<_> = tabs.iter().map(|&ix| self.groups.outer(ix)).collect();
        let closing = ids(self, &outer);
        let tabs = self.find_tabs(&closing);
        tabs.iter().for_each(|&ix| self.leave_list(ix));
        let tabs = self.with_inner(tabs);
        if tabs.iter().any(|&ix| self.saving_now(ix)) {
            return self.message("info", "Wait for the current save to finish.", cx);
        }
        let merges = self.leaving_merges(&self.last_views(&tabs, |ix| self.is_merge(ix)));
        // Auto Save would write these files as soon as a question appears.
        let (quiet, losing): (Vec<_>, Vec<_>) = self
            .losing(&tabs)
            .into_iter()
            .filter(|&ix| !self.is_merge(ix))
            .partition(|&ix| self.saves_when_left(ix));
        let running: Vec<_> = tabs
            .iter()
            .filter_map(|&ix| match &self.tabs[ix] {
                Tab::Terminal(page) if self.editor_is_busy(page, cx) => Some(page.title.clone()),
                _ => None,
            })
            .collect();
        let mut plan = Plan {
            quiet: ids(self, &quiet),
            asked: ids(self, &losing),
            groups: groups.to_vec(),
            merges,
            save: true,
            closing,
        };
        if losing.is_empty() && running.is_empty() && plan.merges.is_empty() {
            return self.finish_closing(&plan, w, cx);
        }
        let titles = losing
            .iter()
            .map(|&ix| self.tab_name(ix))
            .collect::<Vec<_>>();
        let titles = titles.iter().map(String::as_str).collect::<Vec<_>>();
        let changes = (!titles.is_empty()).then(|| {
            let lost = say("Your changes will be lost if you don't save them.");
            let (title, detail, save) = match titles.as_slice() {
                [title] => (
                    format!("Do you want to save the changes you made to {title}?"),
                    lost.into(),
                    "Save",
                ),
                _ => (
                    format!(
                        "Do you want to save the changes to the following {} files?",
                        titles.len()
                    ),
                    format!("{}\n{lost}", listed(&titles)),
                    "Save All",
                ),
            };
            w.ask(
                PromptLevel::Warning,
                &title,
                Some(&detail),
                &[save, "Cancel", "Don't Save"],
                cx,
            )
        });
        cx.spawn_in(w, async move |this, cx| {
            if let Some(changes) = changes {
                plan.save = match changes.await {
                    Ok(0) => true,
                    Ok(2) => false,
                    _ => return,
                };
            }
            if !plan.merges.is_empty() {
                let merges = std::mem::take(&mut plan.merges);
                let ask = this.update_here(cx, |app, w, cx| app.ask_merges(merges, w, cx));
                let Ok(ask) = ask else { return };
                let Some(merges) = ask.await else { return };
                plan.merges = merges;
            }
            if !running.is_empty() {
                let Ok(stop) = this.update_here(cx, |_, w, cx| ask_terminals(&running, w, cx))
                else {
                    return;
                };
                if stop.await != Some(0) {
                    return;
                }
            }
            let _ = this.update_here(cx, |app, w, cx| app.finish_closing(&plan, w, cx));
        })
        .detach();
    }

    /// Close everything that needs no save, then save and close the rest. A
    /// file that cannot be saved stays open with its error.
    fn finish_closing(&mut self, plan: &Plan, w: &mut Window, cx: &mut Context<Self>) {
        let tabs = self.find_tabs(&plan.closing);
        let mut settle = Vec::new();
        let mut keep = BTreeSet::new();
        for ix in self.losing(&self.with_inner(tabs.clone())) {
            let id = self.tabs[ix].tab_id();
            let merge = plan.merges.saves(&id);
            let save = merge.unwrap_or(plan.save || plan.quiet.contains(&id));
            // An extension can change another file while a question is open.
            // Nobody agreed to lose those changes.
            let known = merge.is_some() || plan.asked.contains(&id) || plan.quiet.contains(&id);
            if known && !save && self.tabs[ix].binary().is_none() {
                continue;
            }
            if known {
                settle.push((id.clone(), save));
            }
            keep.insert(id);
        }
        let done = tabs
            .iter()
            .copied()
            .filter(|&ix| !keep.contains(&self.tabs[ix].tab_id()))
            .filter(|&ix| !keep.contains(&self.tabs[self.groups.text_tab(ix)].tab_id()))
            .collect();
        let groups = if keep.is_empty() {
            &plan.groups[..]
        } else {
            &[]
        };
        self.remove_tabs(done, groups, true, w, cx);
        // Saving one editor can close it and renumber the others.
        let mut unnamed = Vec::new();
        let mut merges = Vec::new();
        for (id, save) in settle {
            let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == id) else {
                continue;
            };
            if self.is_merge(ix) {
                merges.push(id);
            } else if save && self.tabs[ix].save_target().is_some() {
                unnamed.push(id);
            } else {
                self.settle(ix, save, w, cx);
            }
        }
        let unnamed = self.find_tabs(&unnamed);
        self.save_unnamed(unnamed, saving::Reason::Close, w, cx);
        if !merges.is_empty() {
            self.save_merges(merges, w, cx);
        }
    }

    /// Save or drop the changes in one editor, then close it.
    fn settle(&mut self, ix: usize, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let ix = match self.tabs[ix].book() {
            Some(_) => self.own_index(ix).unwrap_or(ix),
            None => ix,
        };
        match &self.tabs[ix] {
            Tab::Notebook(_) => {
                if let Err(error) = self.save_notebook(ix, true) {
                    self.message("error", error.to_string(), cx);
                }
            }
            tab if tab.binary().is_some() => {
                self.binary_action(ix, if save { "save" } else { "discard" }, true)
            }
            _ => self.request_save(ix, saving::Reason::Close, w, cx),
        }
    }
}

struct Plan {
    closing: Vec<String>,
    /// Auto Save writes these without a question.
    quiet: Vec<String>,
    asked: Vec<String>,
    merges: source_control::merge::Leaving,
    groups: Vec<usize>,
    save: bool,
}

fn ask_terminals(
    names: &[String],
    w: &mut Window,
    cx: &mut Context<Workbench>,
) -> impl Future<Output = Option<usize>> + use<> {
    let detail = match names {
        [_] => "Closing will terminate the running processes in this terminal.".to_owned(),
        _ => format!(
            "{}\n\nClosing will terminate the running processes in the terminals.",
            names.join("\n")
        ),
    };
    let answer = w.ask(
        PromptLevel::Warning,
        "Do you want to terminate running processes?",
        Some(&detail),
        &["Terminate", "Cancel"],
        cx,
    );
    async move { answer.await.ok() }
}
