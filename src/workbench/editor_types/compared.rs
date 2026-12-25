//! Other editors for a comparison: as text, as pictures or in the pages of an
//! extension.
use super::*;
use crate::workbench::{
    browsers,
    custom::compared::Compared,
    diff::kept::{Kept, Raw},
    media::{
        compare::{Versions, compared_path},
        pair::Origin,
    },
};

/// These editors only count for comparisons.
const ONLY: &str = "workbench.diffEditorAssociations";

#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// Another editor for the tab.
    Reopen,
    /// Also for all files like this one, or only for their comparisons.
    Default { only: bool },
}

/// The list of the editors.
pub(in crate::workbench) struct Menu {
    tab: String,
    path: PathBuf,
    /// The default is the one for comparisons.
    choice: Choice,
    /// The editor that opens the file by itself.
    usual: String,
    step: Step,
    prompt: String,
}

/// What a row does.
#[derive(Debug, PartialEq)]
enum Row<'a> {
    Editor(&'a str),
    Configure { only: bool },
}

impl Menu {
    fn new(tab: String, path: PathBuf, choice: Choice, usual: String, step: Step) -> Self {
        let pattern = pattern(&path);
        let prompt = match step {
            Step::Reopen => format!("Select editor for '{}'", name(&path)),
            Step::Default { only: false } => format!("Select new default editor for '{pattern}'"),
            Step::Default { only: true } => {
                format!("Select new default editor (diff only) for '{pattern}'")
            }
        };
        Self {
            tab,
            path,
            choice,
            usual,
            step,
            prompt,
        }
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    fn row(&self, index: usize) -> Option<Row<'_>> {
        let editors = &self.choice.editors;
        if let Some((id, _)) = editors.get(index) {
            return Some(Row::Editor(id));
        }
        let configures = self.step == Step::Reopen && self.path.extension().is_some();
        let only = match index - editors.len() {
            0 => false,
            1 => true,
            _ => return None,
        };
        configures.then_some(Row::Configure { only })
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        let default = match self.step {
            Step::Default { only: false } => &self.usual,
            _ => &self.choice.default,
        };
        let pattern = pattern(&self.path);
        for index in 0.. {
            match self.row(index) {
                Some(Row::Editor(id)) => {
                    let detail = match (id == self.choice.current, id == default) {
                        (true, true) => "Active and Default",
                        (true, false) => "Active",
                        (false, true) => "Default",
                        _ => "",
                    };
                    add(index, &self.choice.editors[index].1, detail);
                }
                Some(Row::Configure { only: false }) => {
                    let title = format!("Configure default editor for '{pattern}'...");
                    add(index, &title, "");
                }
                Some(Row::Configure { only: true }) => {
                    let title = format!("Configure default editor (diff only) for '{pattern}'...");
                    add(index, &title, "");
                }
                None => return,
            }
        }
    }

    pub fn submit(
        self,
        index: usize,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        match self.row(index) {
            Some(Row::Editor(id)) => {
                if let Step::Default { only } = self.step {
                    app.set_default_editor(&self.path, id, only, cx);
                }
                app.compare_with(&self.tab, id, w, cx);
            }
            Some(Row::Configure { only }) => {
                let step = Step::Default { only };
                let next = Self::new(self.tab, self.path, self.choice, self.usual, step);
                app.pick(Picker::Editor(Box::new(next)), w, cx);
            }
            None => {}
        }
    }
}

impl Choice {
    /// Only what can compare files. Linux has no pages.
    fn comparing(mut self, types: &[EditorType], named: &[String]) -> Self {
        for kind in types.iter().filter(|kind| named.contains(&kind.id)) {
            if !self.editors.iter().any(|(id, _)| *id == kind.id) {
                self.editors
                    .insert(0, (kind.id.clone(), kind.label.clone()));
            }
        }
        self.editors.retain(|(id, _)| {
            let kind = types.iter().find(|kind| kind.id == *id);
            let pages = kind.is_some_and(|kind| !kind.notebook);
            id != Kind::Pdf.id() && (browsers::HERE || !pages)
        });
        // The text comes first.
        self.editors.sort_by_key(|(id, _)| id != TEXT);
        self
    }
}

impl Workbench {
    /// Where the texts of a comparison are, and the editor that shows them.
    pub(in crate::workbench) fn compared_in(
        &self,
        ix: usize,
        cx: &gpui::App,
    ) -> Option<(Kept, String)> {
        match self.tabs.get(ix)? {
            Tab::Diff(diff, _) => {
                let cells = diff.cells.as_ref().map(|cells| cells.view_type.clone());
                Some((diff.place()?, cells.unwrap_or_else(|| TEXT.into())))
            }
            Tab::Images(pair) => {
                let shown = match &pair.pages {
                    Some(pages) => pages.view_type().to_owned(),
                    None => {
                        let kind = self.compared_kind(&compared_path(&pair.modified));
                        kind.unwrap_or_default().id().to_owned()
                    }
                };
                Some((pair.place(cx), shown))
            }
            _ => None,
        }
    }

    pub(in crate::workbench) fn has_compared_editors(&self, ix: usize) -> bool {
        match self.tabs.get(ix) {
            Some(Tab::Diff(diff, _)) => diff.place().is_some(),
            Some(Tab::Images(_)) => true,
            _ => false,
        }
    }

    pub(in crate::workbench) fn compares_editors(&self) -> bool {
        self.has_compared_editors(self.front_index())
    }

    pub(in crate::workbench) fn reopen_compared(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let known = id == TEXT
            || Kind::named(id).is_some()
            || self.editor_types.iter().any(|kind| kind.id == id);
        if let Some(tab) = self.front_tab().filter(|_| known).map(Tab::tab_id) {
            self.compare_with(&tab, id, w, cx);
        }
    }

    /// Whether this is about the comparison in front.
    pub(in crate::workbench) fn choose_compared_editor(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ix = self.front_index();
        let Some((kept, current)) = self.compared_in(ix, cx) else {
            return false;
        };
        let path = compared_path(&kept.modified);
        let compared = Compared::both(String::new(), [kept.original, kept.modified]);
        let named: Vec<_> = [ONLY, ASSOCIATIONS]
            .iter()
            .filter_map(|key| media::associated(&self.settings.merged(Some(&path), key), &path))
            .collect();
        let book = self.notebook_type(&path);
        let book = book.filter(|_| self.prefers_cells(Some(&path)));
        let default = (self.page_editor(&compared, false))
            .or(book)
            .or_else(|| Some(self.compared_kind(&path)?.id().into()))
            .unwrap_or_else(|| TEXT.into());
        let types = &self.editor_types;
        let usual = self.associated_editor(&path);
        let usual = Choice::new(types, &path, &current, usual.as_deref()).default;
        let choice = Choice::new(types, &path, &current, None).comparing(types, &named);
        let choice = Choice { default, ..choice };
        let menu = Menu::new(self.tabs[ix].tab_id(), path, choice, usual, Step::Reopen);
        self.pick(Picker::Editor(Box::new(menu)), w, cx);
        true
    }

    fn set_default_editor(&mut self, path: &Path, id: &str, only: bool, cx: &mut Context<Self>) {
        let mut set = |key: &str, id: Option<&str>| {
            let rules = self.settings.user.get(key);
            let rules = rules.and_then(Value::as_object).cloned();
            let mut rules = rules.unwrap_or_default();
            let pattern = pattern(path);
            let old = match id {
                Some(id) => rules.insert(pattern, id.into()),
                None => rules.remove(&pattern),
            };
            if old.as_ref().and_then(Value::as_str) != id {
                self.set_preference(false, key, rules.into(), cx);
            }
        };
        if only {
            return set(ONLY, Some(id));
        }
        set(ASSOCIATIONS, Some(id));
        // This would still be stronger for comparisons.
        set(ONLY, None);
    }

    /// Whether an editor shows the cells of this notebook.
    fn is_book(&self, id: &str, path: &Path) -> bool {
        let mut types = self.editor_types.iter();
        types.any(|kind| kind.notebook && kind.id == id)
            || self.notebook_type(path).as_deref() == Some(id)
    }

    /// Show a comparison in another editor, in the place of its tab.
    pub(in crate::workbench) fn compare_with(
        &mut self,
        tab: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tabs.iter().position(|other| other.tab_id() == tab) else {
            return;
        };
        let Some((kept, current)) = self.compared_in(ix, cx) else {
            return;
        };
        self.activate(ix, w, cx);
        if id == current {
            return;
        }
        let path = compared_path(&kept.modified);
        if let Tab::Diff(diff, _) = &self.tabs[ix]
            && (self.is_book(id, &path) || self.is_book(&current, &path) && id == TEXT)
        {
            self.compare_as_text(diff.version, id == TEXT);
            return cx.notify();
        }
        let placement = host::Placement {
            preview: Some(false),
            instead_of: Some(tab.to_owned()),
            ..Default::default()
        };
        self.open_compared(kept, id, placement, |_, _, _, _| {}, w, cx);
    }

    /// Open a comparison in an editor. `done` gets its tab.
    pub(in crate::workbench) fn open_compared(
        &mut self,
        kept: Kept,
        id: &str,
        placement: host::Placement,
        done: impl FnOnce(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let addresses = [kept.original.clone(), kept.modified.clone()];
        // The text of a notebook gets its cells by itself.
        let id = match self.is_book(id, &compared_path(&kept.modified)) {
            true => TEXT,
            false => id,
        };
        let editor = Kind::named(id).is_none().then(|| id.to_owned());
        if !kept.is_known() {
            // Only an extension knows what is there.
            if let Some(editor) = editor.filter(|id| id != TEXT) {
                let compared = Compared::both(kept.title, addresses);
                let origin = Origin {
                    provided: true,
                    ..Default::default()
                };
                let ix = self.show_custom_pair(compared, editor, origin, placement, w, cx);
                return done(self, ix, w, cx);
            }
            let [original, modified] = addresses;
            return self.send(json!({"type":"compareAs", "original":original,
                "modified":modified, "title":kept.title, "viewType":id,
                "insteadOf":placement.instead_of}));
        }
        if id == TEXT {
            if let Some(ix) = self.show_kept_text(kept, placement, w, cx) {
                done(self, ix, w, cx);
            }
            return;
        }
        let raw = match self.raw_sides(&kept) {
            Ok(raw) => raw,
            Err(error) => return self.message("error", format!("{error:#}"), cx),
        };
        let read = cx.background_spawn(async move {
            let [before, after] = raw.map(Raw::read);
            anyhow::Ok([before?, after?])
        });
        cx.spawn_in(w, async move |this, cx| {
            let sources = read.await;
            let _ = this.update_here(cx, |app, w, cx| match sources {
                Ok(sources) => {
                    let versions = Versions {
                        title: kept.title.clone(),
                        addresses,
                        sources,
                        origin: kept.origin(),
                    };
                    let ix = app.show_versions(versions, editor, placement, w, cx);
                    done(app, ix, w, cx);
                }
                Err(error) => app.message("error", format!("{} • {error:#}", kept.title), cx),
            });
        })
        .detach();
    }

    /// A tab goes to the place of another one, which is gone then. Changes that
    /// are not saved keep a tab.
    pub(in crate::workbench) fn take_place(
        &mut self,
        ix: usize,
        old: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let id = self.tabs[ix].tab_id();
        let find = |app: &Self, id: &str| app.tabs.iter().position(|tab| tab.tab_id() == id);
        let Some(from) = find(self, old).filter(|&from| from != ix) else {
            return ix;
        };
        let place = self.groups.group_of(from).and_then(|group| {
            let slot = (self.groups.indices(group).iter()).position(|&ix| ix == from)?;
            Some((group, slot))
        });
        if let Some((group, slot)) = place {
            self.groups.set_pinned(ix, self.groups.is_pinned(from));
            self.groups.insert_at(ix, group, slot);
        }
        let active = self.tabs.get(self.active).map(Tab::tab_id);
        self.release_inside(from, w, cx);
        if let Some(from) = find(self, old) {
            self.discard_tab(from, w, cx);
        }
        let ix = find(self, &id).expect("the new tab stays");
        self.active = active.and_then(|id| find(self, &id)).unwrap_or(ix);
        self.activate(ix, w, cx);
        self.sync_tabs();
        ix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_offers_editors_and_what_is_the_default() {
        let table = EditorType {
            id: "table".into(),
            label: "Table".into(),
            include: vec!["*.csv".into()],
            ..Default::default()
        };
        let types = [table];
        let path = PathBuf::from("/a/list.csv");
        let choice = Choice::new(&types, &path, TEXT, None).comparing(&types, &[]);
        let menu = |step| {
            let choice = Choice {
                default: "table".into(),
                ..choice.clone()
            };
            Menu::new("tab".into(), path.clone(), choice, TEXT.into(), step)
        };
        let rows = |menu: &Menu| {
            let mut rows = vec![];
            menu.choices(|_, title, detail| rows.push(format!("{title}|{detail}")));
            rows
        };
        let list = menu(Step::Reopen);
        assert_eq!(list.prompt(), "Select editor for 'list.csv'");
        if browsers::HERE {
            assert_eq!(
                rows(&list),
                [
                    "Text Editor|Active",
                    "Table|Default",
                    "Configure default editor for '*.csv'...|",
                    "Configure default editor (diff only) for '*.csv'...|"
                ]
            );
            assert_eq!(list.row(1), Some(Row::Editor("table")));
            assert_eq!(list.row(3), Some(Row::Configure { only: true }));
            let next = menu(Step::Default { only: false });
            assert_eq!(next.prompt(), "Select new default editor for '*.csv'");
            assert_eq!(rows(&next), ["Text Editor|Active and Default", "Table|"]);
        }
    }

    #[test]
    fn settings_can_name_an_editor_for_other_files() {
        let table = EditorType {
            id: "table".into(),
            label: "Table".into(),
            include: vec!["*.csv".into()],
            ..Default::default()
        };
        let types = [table];
        let of = |path: &str, named: &[String]| {
            let choice = Choice::new(&types, Path::new(path), TEXT, None);
            let choice = choice.comparing(&types, named);
            let ids = choice.editors.into_iter().map(|(id, _)| id);
            ids.collect::<Vec<_>>()
        };
        assert_eq!(of("/a/b.txt", &[]), [TEXT]);
        assert!(!of("/a/b.pdf", &[]).contains(&Kind::Pdf.id().to_owned()));
        if browsers::HERE {
            assert_eq!(of("/a/b.txt", &["table".into()]), [TEXT, "table"]);
        }
    }
}
