//! The changes of several repositories in one list. Each of them has its own
//! field for a message and its button.
use super::*;
use repositories::{Id, Order, Repo};
use std::{cell::Cell, rc::Rc};

pub(in crate::workbench) const MODE: &str = "scm.repositories.selectionMode";
pub(in crate::workbench) const SINGLE: &str =
    "workbench.scm.action.repositories.setSelectionMode.single";
pub(in crate::workbench) const MULTIPLE: &str =
    "workbench.scm.action.repositories.setSelectionMode.multiple";
pub(in crate::workbench) const COLLAPSE_ALL: &str = "workbench.scm.action.collapseAllRepositories";
pub(in crate::workbench) const EXPAND_ALL: &str = "workbench.scm.action.expandAllRepositories";

/// The height of a row. What is higher takes several of them.
pub(in crate::workbench) const ROW: f32 = 22.;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, SINGLE | MULTIPLE | COLLAPSE_ALL | EXPAND_ALL)
}

/// Names a repository in the next session too: who looks after it, and its
/// folder.
type Mark = (String, PathBuf);

fn mark(repo: &Repo) -> Mark {
    (repo.label.clone(), repo.root.clone().unwrap_or_default())
}

/// Which repositories somebody has chosen in their list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Choice {
    /// Every other one shows, also those that come later.
    hidden: BTreeSet<Mark>,
    order: Vec<Mark>,
}

impl Choice {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn set(&mut self, chosen: &[Repo], all: &[Repo]) {
        self.order = chosen.iter().map(mark).collect();
        for repo in all.iter().map(mark) {
            if self.order.contains(&repo) {
                self.hidden.remove(&repo);
            } else {
                self.hidden.insert(repo);
            }
        }
    }

    /// The chosen ones, in the order of the choice if the list has no other.
    fn of(&self, mut all: Vec<Repo>, order: Order) -> Vec<Repo> {
        if all.iter().all(|repo| self.hidden.contains(&mark(repo))) {
            all.truncate(1);
            return all;
        }
        all.retain(|repo| !self.hidden.contains(&mark(repo)));
        if order == Order::DiscoveryTime {
            let place = |repo: &Repo| {
                let mut order = self.order.iter();
                order.position(|other| *other == mark(repo))
            };
            all.sort_by_key(|repo| place(repo).unwrap_or(usize::MAX));
        }
        all
    }
}

/// What the rows of a repository were made of.
struct Section {
    id: Id,
    name: String,
    open: bool,
    /// Rows that the field and the button take.
    slots: usize,
    source: Source,
}

/// What the list knows about all its repositories.
#[derive(Default)]
pub(in crate::workbench) struct Together {
    /// Whether the list has the changes of all chosen repositories.
    pub on: bool,
    pub choice: Choice,
    sections: Vec<Section>,
    /// A repository has a row of its own, unless it is the only one.
    titled: bool,
    folded: Vec<Id>,
    /// The one with the selected row.
    pub(super) at: Option<Id>,
    /// Somebody went to a row of another one.
    pub(super) enters: Option<Id>,
    /// How high the field and the button were in the last frame.
    heights: Vec<(Id, Rc<Cell<f32>>)>,
    /// Where a choice of several rows begins.
    anchor: Option<Id>,
}

impl Together {
    /// Whether the selected row is one of this repository.
    pub fn holds(&self, id: Option<Id>) -> bool {
        !self.on || self.at == id
    }

    /// How deep the groups of a repository are.
    pub fn depth(&self) -> usize {
        usize::from(self.on && self.titled)
    }

    /// Whether the rows of a repository show. None if it is not in the list.
    pub fn is_open(&self, id: Id) -> Option<bool> {
        let mut sections = self.sections.iter();
        Some(sections.find(|section| section.id == id)?.open)
    }

    pub fn height(&self, id: Id) -> Option<Rc<Cell<f32>>> {
        let found = self.heights.iter().find(|(own, _)| *own == id);
        found.map(|(_, height)| height.clone())
    }

    /// Whether the rows of repositories can close, and whether all are closed.
    pub fn folds(&self) -> (bool, bool) {
        let mut sections = self.sections.iter();
        let any = self.on && self.titled && !self.sections.is_empty();
        (any, any && sections.all(|section| !section.open))
    }
}

/// The nearest row that is not the field for a message.
pub(super) fn beside_fields(rows: &[Row], mut row: usize, back: bool) -> Option<usize> {
    while matches!(rows.get(row)?.key, Key::Message(_)) {
        row = if back { row.checked_sub(1)? } else { row + 1 };
    }
    Some(row)
}

impl Changes {
    /// Where a key leads. It passes the fields for messages, and stops at the
    /// matches of a search only.
    pub(super) fn step(
        &self,
        stops: Vec<usize>,
        current: Option<usize>,
        key: &str,
    ) -> Option<usize> {
        let next = tree_find::step(stops, self.rows.len(), current, key)?;
        let back = matches!(key, "up" | "pageup" | "end");
        beside_fields(&self.rows, next, back)
    }

    /// The row itself, or the next one that keys can go to.
    pub(super) fn near(&self, row: usize) -> usize {
        let near = beside_fields(&self.rows, row, false);
        near.or_else(|| beside_fields(&self.rows, row, true))
            .unwrap_or(row)
    }

    /// Whether this row is the selected one.
    pub(in crate::workbench) fn is_selected(&self, row: &Row) -> bool {
        self.selected.as_ref() == Some(&row.key)
            && (row.repo.is_none() || row.repo == self.together.at)
    }
}

impl Workbench {
    pub(in crate::workbench) fn chooses_several(&self) -> bool {
        *self.settings.get(MODE, "") != "single"
    }

    /// The repositories whose changes are in the list.
    pub(in crate::workbench) fn chosen_repositories(&self) -> Vec<Repo> {
        let all = self.all_repositories();
        if self.changes.together.on {
            (self.changes.together.choice).of(all, self.repository_order())
        } else {
            let shown = self.shown_repository();
            let mut all = all;
            all.retain(|repo| Some(repo.id) == shown);
            all
        }
    }

    pub(in crate::workbench) fn choice_context(&self) -> (String, &'static str) {
        let mode = if self.chooses_several() {
            "multiple"
        } else {
            "single"
        };
        (self.chosen_repositories().len().to_string(), mode)
    }

    /// Look at another repository for a moment, such as to draw its rows. All
    /// that is about the one on screen is about that one meanwhile.
    pub(in crate::workbench) fn with_repository<R>(
        &mut self,
        id: Id,
        look: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let (active, shown) = (self.scm.active, self.repositories.shown);
        match id {
            Id::Provider(handle) => {
                self.scm.active = Some(handle);
                let found = look(self);
                self.scm.active = active;
                found
            }
            Id::Git(id) if shown == Some(id) => {
                self.scm.active = None;
                let found = look(self);
                self.scm.active = active;
                found
            }
            Id::Git(id) => {
                self.scm.active = None;
                self.trade_places(id);
                self.repositories.shown = Some(id);
                let found = look(self);
                self.trade_places(id);
                (self.repositories.shown, self.scm.active) = (shown, active);
                found
            }
        }
    }

    /// Make this repository the one that commands are about.
    pub(in crate::workbench) fn enter_repository(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.shown_repository() == Some(id) {
            return true;
        }
        match id {
            Id::Provider(handle) => self.select_provider(Some(handle), cx),
            Id::Git(git) => {
                if self.repositories.shown != Some(git) {
                    if !self.can_select_repository(cx) {
                        return false;
                    }
                    self.show_known(git, w, cx);
                    self.refresh_git(cx);
                }
                if self.scm.active.is_some() {
                    self.select_provider(None, cx);
                }
            }
        }
        if self.focused_field(w, cx).is_some() {
            // The field of another one would bring that one back.
            w.focus(&self.changes.focus, cx);
        }
        cx.notify();
        self.shown_repository() == Some(id)
    }

    /// Go to a repository for a command from its row.
    pub(in crate::workbench) fn go_to_repository(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.changes.together.on {
            return self.enter_repository(id, w, cx);
        }
        self.show_repository(id, w, cx);
        self.shown_repository() == Some(id)
    }

    /// Whether a command can be about this file or folder.
    pub(in crate::workbench) fn reaches(&self, path: &Path) -> bool {
        path.starts_with(self.git_root())
            || self.changes.together.on && self.repositories.around(path).is_some()
    }

    /// Go to the repository of a file, such as the one in the editor. In
    /// between somebody can have gone to another one in the list.
    pub(in crate::workbench) fn enter_around(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let known = self.repositories.holder(path).map(|known| known.id);
        self.enter_known(known, w, cx)
    }

    /// The same for the repository in this folder.
    pub(in crate::workbench) fn enter_root(
        &mut self,
        root: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let known = self.repositories.around(root).map(|known| known.id);
        self.enter_known(known, w, cx)
    }

    fn enter_known(
        &mut self,
        known: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let known = known.filter(|_| self.changes.together.on);
        known.is_none_or(|id| self.enter_repository(Id::Git(id), w, cx))
    }

    /// What a click does in rows of the repository that is drawn right now.
    pub(in crate::workbench) fn here<E: 'static>(
        &self,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &E, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut gpui::App) + 'static {
        let drawn = self.shown_repository().filter(|_| self.changes.together.on);
        cx.listener(move |app, event: &E, w, cx| {
            if drawn.is_none_or(|id| app.enter_repository(id, w, cx)) {
                act(app, event, w, cx);
            } else {
                cx.stop_propagation();
            }
        })
    }

    /// The same for the repository of the selected row.
    pub(in crate::workbench) fn enter_selected(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let owner = self.changes.together.at;
        let owner = owner.filter(|_| self.changes.together.on);
        owner.is_none_or(|id| self.enter_repository(id, w, cx))
    }

    /// The same for the repository that a row belongs to.
    pub(super) fn enter_row(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let repo = self.changes.rows.get(row).and_then(|row| row.repo);
        repo.is_none_or(|repo| self.enter_repository(repo, w, cx))
    }

    /// Called for each frame, before anything looks at the repository on
    /// screen.
    pub(in crate::workbench) fn sync_together(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let several = self.chooses_several();
        let count = self.repositories.all.len() + self.scm.entries.len();
        let on = several && count > 1 && self.is_trusted();
        if self.changes.together.on != on {
            // Whoever wants one repository again gets the first one.
            let first = self.chosen_repositories().first().map(|repo| repo.id);
            let leaves = !several && self.changes.together.on;
            self.changes.together.on = on;
            self.changes.together.sections.clear();
            self.changes.source = None;
            self.changes.followed = None;
            if leaves {
                self.changes.together.choice = Choice::default();
                if let Some(first) = first {
                    self.enter_repository(first, w, cx);
                }
            }
            cx.notify();
        }
        if !on {
            // Without a repository, the changes of an extension are all there is.
            let repos = &self.repositories;
            let waits = self.git_may_run() || self.git_is_awaited();
            let looked = repos.finding.looked || !waits;
            let alone = self.scm.active.is_none() && repos.all.is_empty() && looked;
            let first = self.scm.entries.keys().next().copied();
            if let Some(first) = first.filter(|_| alone && self.is_trusted()) {
                self.show_provider(Some(first), cx);
            }
            return;
        }
        self.sync_fields(w, cx);
        let busy = self.git_is_busy(cx);
        if busy {
            return;
        }
        let next = self.changes.together.enters.take();
        // Tab and a click lead to the field of another repository.
        if let Some(next) = self.focused_field(w, cx).or(next) {
            self.enter_repository(next, w, cx);
        }
    }

    /// Fields for the messages of all repositories in the list.
    fn sync_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for repo in self.chosen_repositories() {
            if let Id::Git(id) = repo.id
                && self.repositories.shown != Some(id)
                && let Some(root) = &repo.root
            {
                let is_new = self.add_field(root, w, cx);
                self.with_repository(repo.id, |app| {
                    if is_new {
                        app.fill_message(w, cx);
                    }
                    app.sync_commit_box(w, cx);
                });
            }
        }
    }

    /// The repository whose field has the keys, if commands are about another
    /// one.
    fn focused_field(&self, w: &Window, cx: &gpui::App) -> Option<Id> {
        let is_focused = |input: &Entity<TextareaState>| input.focus_handle(cx).is_focused(w);
        let mut entries = self.scm.entries.iter();
        let provider = entries.find(|(_, entry)| is_focused(&entry.input));
        let id = match provider {
            Some((handle, _)) => Id::Provider(*handle),
            None => {
                let root = self.field_with(is_focused)?;
                let mut all = self.repositories.all.iter();
                Id::Git(all.find(|known| known.place.root == root)?.id)
            }
        };
        (self.shown_repository() != Some(id)).then_some(id)
    }

    /// How many rows the field and the button of the repository take.
    fn slots(&self) -> usize {
        let shows = match self.scm.active {
            Some(handle) => (self.scm.entries.get(&handle)).is_some_and(|entry| {
                let model = &entry.model;
                model.input.visible || model.has_history_provider || model.has_artifact_provider
            }),
            None => {
                let button = || self.shows_commit_button() && self.next_step().is_some();
                let has_branch = !self.git.branch.is_empty();
                self.git.error.is_some() || has_branch && (self.shows_message() || button())
            }
        };
        let id = self.shown_repository();
        let Some(id) = id.filter(|_| shows) else {
            return 0;
        };
        let height = self.changes.together.height(id);
        // Until it is on screen, this is a line of text and the button.
        let height = height.map_or(3. * ROW, |height| height.get());
        ((height - 0.5) / ROW).ceil().max(1.) as usize
    }

    fn section(&mut self, repo: &Repo) -> Section {
        let folded = self.changes.together.folded.contains(&repo.id);
        self.with_repository(repo.id, |app| Section {
            id: repo.id,
            name: repo.name.clone(),
            open: !folded,
            slots: app.slots(),
            source: match app.scm.active {
                None => Source::Git(app.git_root().to_owned(), app.git.changes.clone()),
                Some(handle) => {
                    let entry = app.scm.entries.get(&handle);
                    Source::Provider(handle, entry.map_or(0, |entry| entry.serial))
                }
            },
        })
    }

    fn fits(&mut self, section: usize, repo: &Repo) -> bool {
        let folded = self.changes.together.folded.contains(&repo.id);
        let slots = self.with_repository(repo.id, |app| app.slots());
        let section = &self.changes.together.sections[section];
        let same = match (&section.source, repo.id) {
            (Source::Git(root, changes), Id::Git(id)) => {
                let known = self.repositories.get(id);
                known.is_some_and(|known| {
                    known.place.root == *root && self.state_of(known).changes == *changes
                })
            }
            (Source::Provider(_, serial), Id::Provider(id)) => {
                let entry = self.scm.entries.get(&id);
                entry.is_some_and(|entry| entry.serial == *serial)
            }
            _ => false,
        };
        same && (section.id, &section.name) == (repo.id, &repo.name)
            && (section.open, section.slots) == (!folded, slots)
    }

    /// Whether the list has to change, and whether it has other repositories.
    pub(super) fn look_at_all(&mut self) -> (bool, bool) {
        let repos = self.chosen_repositories();
        let titled =
            repos.len() > 1 || *self.settings.get("scm.alwaysShowRepositories", "") == true;
        let state = &self.changes.together;
        let ids = |repos: &[Repo]| repos.iter().map(|repo| repo.id).collect::<Vec<_>>();
        let old = state.sections.iter().map(|section| section.id);
        let moved = old.collect::<Vec<_>>() != ids(&repos);
        let same = !moved
            && state.titled == titled
            && (repos.iter().enumerate()).all(|(ix, repo)| self.fits(ix, repo));
        if !same {
            let sections = repos.iter().map(|repo| self.section(repo)).collect();
            let known = self.all_repositories();
            let state = &mut self.changes.together;
            (state.sections, state.titled) = (sections, titled);
            let is_there = |id: &Id| known.iter().any(|repo| repo.id == *id);
            state.heights.retain(|(id, _)| is_there(id));
            state.folded.retain(is_there);
        }
        (!same, moved)
    }

    /// Groups without a change only show if nothing else would.
    fn has_groups(&self, alone: bool) -> bool {
        if alone && !self.shows_commit_button() {
            return true;
        }
        match self.scm.active.and_then(|id| self.scm.entries.get(&id)) {
            Some(entry) => {
                let mut groups = entry.model.groups.iter();
                groups.any(|group| !group.resources.is_empty())
            }
            None => {
                let grouping = self.grouping();
                let mut changes = self.git.changes.iter();
                changes.any(|change| grouping(change).is_some())
            }
        }
    }

    pub(super) fn all_rows(&mut self) -> Vec<Row> {
        let titled = self.changes.together.titled;
        let sections = self.changes.together.sections.iter();
        let sections: Vec<_> = sections
            .map(|section| {
                (
                    section.id,
                    section.name.clone(),
                    section.open,
                    section.slots,
                )
            })
            .collect();
        let mut rows = vec![];
        for (id, name, open, slots) in sections {
            let row = |key, depth| Row {
                repo: Some(id),
                key,
                depth,
                open: None,
                item: 0,
                names: String::new(),
            };
            if titled {
                rows.push(Row {
                    open: Some(open),
                    names: name,
                    ..row(Key::Repository, 0)
                });
                if !open {
                    continue;
                }
            }
            let depth = usize::from(titled);
            rows.extend((0..slots).map(|slot| row(Key::Message(slot), depth)));
            let own = self.with_repository(id, |app| match app.has_groups(!titled) {
                true => app.change_rows(),
                false => vec![],
            });
            rows.extend(own.into_iter().map(|own| Row {
                repo: Some(id),
                depth: own.depth + depth,
                ..own
            }));
        }
        rows
    }

    /// Learn how high the field and the button of a repository are.
    pub(in crate::workbench) fn measured(&mut self, id: Id) -> Rc<Cell<f32>> {
        let state = &mut self.changes.together;
        state.height(id).unwrap_or_else(|| {
            let height = Rc::new(Cell::new(3. * ROW));
            state.heights.push((id, height.clone()));
            height
        })
    }

    pub(super) fn fold_repository(&mut self, id: Id, fold: bool) {
        let folded = &mut self.changes.together.folded;
        folded.retain(|other| *other != id);
        if fold {
            folded.push(id);
        }
    }

    /// A click in the list of repositories. Ctrl adds one or takes it away,
    /// and Shift chooses all up to this one.
    pub(in crate::workbench) fn choose_repository(
        &mut self,
        id: Id,
        mods: gpui::Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.changes.together.on {
            return self.show_repository(id, w, cx);
        }
        let all = self.all_repositories();
        let mut chosen = self.chosen_repositories();
        let at = |id| all.iter().position(|repo| repo.id == id);
        let Some(own) = at(id) else { return };
        let anchor = self.changes.together.anchor.and_then(at);
        if mods.secondary(cx) {
            match chosen.iter().position(|repo| repo.id == id) {
                Some(_) if chosen.len() == 1 => return,
                Some(ix) => _ = chosen.remove(ix),
                None => chosen.push(all[own].clone()),
            }
        } else if let Some(anchor) = anchor.filter(|_| mods.shift) {
            chosen = all[anchor.min(own)..=anchor.max(own)].to_vec();
        } else {
            chosen = vec![all[own].clone()];
        }
        if !mods.shift {
            self.changes.together.anchor = Some(id);
        }
        (self.repositories.at, self.repositories.part) = (Some(id), None);
        self.changes.together.choice.set(&chosen, &all);
        let shown = self.shown_repository();
        let next = match chosen.iter().any(|repo| repo.id == id) {
            true => Some(id),
            false if chosen.iter().any(|repo| Some(repo.id) == shown) => None,
            false => chosen.first().map(|repo| repo.id),
        };
        if let Some(next) = next {
            self.enter_repository(next, w, cx);
        }
        cx.notify();
    }

    /// Bring a repository into the list that a command is about.
    pub(in crate::workbench) fn add_to_choice(&mut self, id: Id) {
        if !self.changes.together.on {
            return;
        }
        let mut chosen = self.chosen_repositories();
        if chosen.iter().any(|repo| repo.id == id) {
            return;
        }
        let all = self.all_repositories();
        if let Some(repo) = all.iter().find(|repo| repo.id == id) {
            chosen.push(repo.clone());
            self.changes.together.choice.set(&chosen, &all);
        }
    }

    /// Go to the next field for a message, or to the one of the repository on
    /// screen.
    pub(super) fn focus_message(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let input = self.message_input();
        let is_focused = input.is_some_and(|input| input.focus_handle(cx).is_focused(w));
        self.show_side(Sidebar::Git, w, cx);
        if self.changes.together.on {
            let chosen: Vec<_> = self
                .chosen_repositories()
                .iter()
                .map(|repo| repo.id)
                .collect();
            let shown = self.shown_repository();
            let at = chosen.iter().position(|id| Some(*id) == shown);
            let count = chosen.len();
            let next = match at {
                None => 0,
                Some(at) if is_focused => (at + if back { count - 1 } else { 1 }) % count.max(1),
                Some(at) => at,
            };
            let Some(next) = chosen.get(next).copied() else {
                return;
            };
            if !self.enter_repository(next, w, cx) {
                return;
            }
            self.sync_message_field(w, cx);
            self.fold_repository(next, false);
            self.sync_changes(cx);
            let mut rows = self.changes.rows.iter();
            let row = rows.position(|row| row.repo == Some(next) && row.key == Key::Message(0));
            if let Some(row) = row {
                let scroll = &self.changes.scroll;
                scroll.scroll_to_item(row, gpui::ScrollStrategy::Nearest);
            }
        }
        if let Some(input) = self.message_input() {
            w.focus(&input.focus_handle(cx), cx);
        }
    }

    pub(super) fn together_command(&mut self, id: &str, cx: &mut Context<Self>) {
        match id {
            SINGLE | MULTIPLE => {
                let mode = if id == SINGLE { "single" } else { "multiple" };
                if let Err(error) = self.write_preference(false, MODE, json!(mode), cx) {
                    let text = format!("Could not save the choice. {error:#}");
                    self.message("warn", text, cx);
                }
            }
            _ => {
                for repo in self.chosen_repositories() {
                    self.fold_repository(repo.id, id == COLLAPSE_ALL);
                }
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repositories::Kind;

    fn repos() -> Vec<Repo> {
        let repo = |(ix, name): (usize, &str)| Repo {
            id: Id::Git(ix),
            name: name.into(),
            label: "Git".into(),
            root: Some(PathBuf::from("/work").join(name)),
            kind: Kind::Repository,
            parent: None,
            inside: false,
            count: 0,
            note: String::new(),
        };
        ["a", "b", "c", "d"]
            .into_iter()
            .enumerate()
            .map(repo)
            .collect()
    }

    fn names(repos: &[Repo]) -> String {
        repos.iter().map(|repo| repo.name.as_str()).collect()
    }

    #[test]
    fn repositories_show_until_somebody_hides_them() {
        let all = repos();
        let mut choice = Choice::default();
        let shown = |choice: &Choice, all: &[Repo], order| names(&choice.of(all.to_vec(), order));
        let by_time = Order::DiscoveryTime;
        assert!(choice.is_empty());
        assert_eq!(shown(&choice, &all, by_time), "abcd");
        // The third one was not there yet when somebody chose two others.
        let some = [all[0].clone(), all[1].clone(), all[3].clone()];
        choice.set(&[all[3].clone(), all[0].clone()], &some);
        assert_eq!(shown(&choice, &all, by_time), "dac");
        assert_eq!(shown(&choice, &all, Order::Name), "acd");
        // Something has to show, even if the chosen ones are gone.
        assert_eq!(shown(&choice, &all[1..2], by_time), "b");
        assert_eq!(shown(&choice, &all[..0], by_time), "");
        choice.set(&all, &all);
        assert_eq!(shown(&choice, &all, by_time), "abcd");
        let text = serde_json::to_string(&choice).unwrap();
        assert_eq!(serde_json::from_str::<Choice>(&text).unwrap(), choice);
    }

    #[test]
    fn keys_pass_the_fields_for_messages() {
        let row = |key| Row {
            repo: Some(Id::Git(1)),
            key,
            depth: 0,
            open: None,
            item: 0,
            names: String::new(),
        };
        let rows = [
            Key::Repository,
            Key::Message(0),
            Key::Message(1),
            Key::Group(0),
            Key::Repository,
            Key::Message(0),
        ];
        let rows = rows.map(row);
        assert_eq!(beside_fields(&rows, 1, false), Some(3));
        assert_eq!(beside_fields(&rows, 2, true), Some(0));
        assert_eq!(beside_fields(&rows, 5, false), None);
        assert_eq!(beside_fields(&rows, 5, true), Some(4));
        assert_eq!(beside_fields(&rows, 6, false), None);
    }
}
