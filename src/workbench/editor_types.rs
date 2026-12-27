//! Open a file with another kind of editor: by command, or from the name of
//! the editor beside the breadcrumbs.
pub(super) mod compared;
use super::*;
use crate::workbench::locale::NativeMenu;
use host::EditorType;
use media::{Kind, fits, is_drawing};

pub(super) const TOGGLE: &str = "workbench.action.toggleEditorType";
pub(super) const AS_TEXT: &str = "workbench.action.reopenTextEditor";
/// Extensions name the editor. Without a name, this is a list.
pub(super) const WITH: &str = "reopenActiveEditorWith";

/// Whether the breadcrumbs show the name of the editor.
const SHOW: &str = "breadcrumbs.showEditorType";
const HIDDEN: &str = "workbench.editor.hiddenEditorTypes";
const ASSOCIATIONS: &str = "workbench.editorAssociations";
const TEXT: &str = "default";
const JUPYTER: &str = "jupyter-notebook";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, TOGGLE | AS_TEXT)
}

impl EditorType {
    /// Whether it is for files with this name.
    pub(super) fn is_for(&self, path: &Path) -> bool {
        let any = |list: &[String]| list.iter().any(|pattern| fits(pattern, path));
        any(&self.include) && !any(&self.exclude)
    }
}

/// The editors for a file, and the one that shows it now.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Choice {
    current: String,
    /// The editor that opens the file by itself.
    default: String,
    /// Their IDs and names.
    editors: Vec<(String, String)>,
}

impl Choice {
    fn new(types: &[EditorType], path: &Path, current: &str, named: Option<&str>) -> Self {
        let fitting = types.iter().filter(|kind| kind.is_for(path));
        let (books, own): (Vec<_>, Vec<_>) = fitting.partition(|kind| kind.notebook);
        let media = Kind::of(path);
        let mut editors: Vec<(String, String)> = vec![];
        let mut add = |id: &str, label: &str| {
            if !editors.iter().any(|(known, _)| known == id) {
                editors.push((id.to_owned(), label.to_owned()));
            }
        };
        for kind in own.iter().chain(&books) {
            match &kind.from {
                Some(from) => add(&kind.id, &format!("{} - {from}", kind.label)),
                None => add(&kind.id, &kind.label),
            }
        }
        if let Some(media) = media {
            add(media.id(), media.label());
        }
        // Other pictures, sound and videos are no text.
        if media.is_none() || is_drawing(path) || current == TEXT {
            add(TEXT, "Text Editor");
        }
        let first = (own.iter().find(|kind| !kind.optional))
            .map(|kind| kind.id.as_str())
            .or(media.map(Kind::id))
            .or(books
                .iter()
                .find(|kind| !kind.optional)
                .map(|kind| kind.id.as_str()));
        let named = named.filter(|named| editors.iter().any(|(id, _)| id == named));
        Self {
            current: current.to_owned(),
            default: named.or(first).unwrap_or(TEXT).to_owned(),
            editors,
        }
    }

    /// The one in use stays, also if a setting hides it.
    fn without(mut self, hidden: &Value) -> Self {
        let hidden = hidden.as_array().map_or(&[][..], Vec::as_slice);
        self.editors
            .retain(|(id, _)| *id == self.current || !hidden.iter().any(|one| one == id.as_str()));
        self
    }

    pub fn label(&self) -> &str {
        let current = self.editors.iter().find(|(id, _)| *id == self.current);
        current.map_or(&self.current, |(_, label)| label)
    }
}

/// The files that get the same editor by default.
fn pattern(path: &Path) -> String {
    match path.extension() {
        Some(extension) => format!("*.{}", extension.to_string_lossy()),
        None => name(path),
    }
}

/// Open the file of the active tab with an editor.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct ChooseEditor {
    pub id: String,
    /// Also for other files like this one.
    pub always: bool,
}

/// The names of notebooks, to find them among many files.
pub(super) struct NotebookKinds {
    types: Vec<EditorType>,
    /// The settings can have other names for them.
    named: Vec<String>,
}

impl NotebookKinds {
    pub fn fit(&self, path: &Path) -> bool {
        self.types.iter().any(|kind| kind.is_for(path))
            || self.named.iter().any(|pattern| fits(pattern, path))
    }
}

impl Workbench {
    pub(super) fn notebook_kinds(&self) -> Option<NotebookKinds> {
        if !self.reads_notebooks() {
            return None;
        }
        let types = self.editor_types.iter().filter(|kind| kind.notebook);
        let mut types: Vec<_> = types.cloned().collect();
        if types.is_empty() {
            types.push(EditorType {
                include: vec!["*.ipynb".into()],
                ..Default::default()
            });
        }
        let named = self.settings.merged(None, ASSOCIATIONS).into_iter();
        let named = named.filter(|(_, id)| types.iter().any(|kind| id == kind.id.as_str()));
        let named = named.map(|(pattern, _)| pattern).collect();
        Some(NotebookKinds { types, named })
    }

    /// The type of the notebook that a file with this name is by default.
    pub(super) fn usual_notebook(&self, path: &Path) -> Option<String> {
        if !self.reads_notebooks() {
            return None;
        }
        let named = self.associated_editor(path);
        let end = path.extension();
        if end.is_some_and(|end| end.eq_ignore_ascii_case("ipynb")) {
            if !self.builtin_languages().notebooks {
                return None;
            }
            // This one is known before there are extensions.
            if self.editor_types.is_empty() {
                return (named.as_deref() != Some(TEXT)).then(|| JUPYTER.to_owned());
            }
        }
        let id = Choice::new(&self.editor_types, path, TEXT, named.as_deref()).default;
        let mut types = self.editor_types.iter();
        types
            .any(|kind| kind.notebook && kind.id == id)
            .then_some(id)
    }

    /// Whether an extension has a page that opens for such a file by default.
    pub(super) fn has_own_editor(&self, path: &Path) -> bool {
        let named = self.associated_editor(path);
        let mut own = self.editor_types.iter().filter(|kind| !kind.notebook);
        match named.as_deref() {
            Some(TEXT) => false,
            Some(id) if self.editor_types.iter().any(|kind| kind.id == id) => {
                own.any(|kind| kind.id == id)
            }
            _ => own.any(|kind| !kind.optional && kind.is_for(path)),
        }
    }

    /// What the name of the editor beside the breadcrumbs offers.
    pub(super) fn editor_choice(&self, ix: usize) -> Option<Choice> {
        let tab = self.tabs.get(ix).filter(|_| !self.groups.is_inner(ix))?;
        let current = match tab {
            Tab::Doc(_) | Tab::Linked(_) => TEXT,
            Tab::Image(page) => page.kind.id(),
            Tab::Custom(editor) => editor.pane.view_type.as_deref()?,
            _ => return None,
        };
        let path = tab.path()?;
        let shows = |key: &str| self.settings.at(Some(path), key, "") != false;
        if self.host.is_none()
            || document::scheme(path).is_some()
            || !shows(SHOW)
            || !shows("breadcrumbs.enabled")
        {
            return None;
        }
        let named = self.associated_editor(path);
        let choice = Choice::new(&self.editor_types, path, current, named.as_deref())
            .without(self.settings.get(HIDDEN, ""));
        (choice.editors.len() > 1).then_some(choice)
    }

    pub(super) fn show_editor_choice(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.editor_choice(ix) else {
            return;
        };
        let Some(pattern) = self.tabs[ix].path().map(pattern) else {
            return;
        };
        if ix != self.active {
            self.activate(ix, w, cx);
        }
        let list = |checked: &str, always: bool| {
            let menu = NativeMenu::new();
            choice.editors.iter().fold(menu, |menu, (id, label)| {
                let action = ChooseEditor {
                    id: id.clone(),
                    always,
                };
                menu.menu_with_check(label.clone(), id == checked, Box::new(action))
            })
        };
        let menu = list(&choice.current, false).separator().submenu(
            format!("Set Default for '{pattern}'"),
            list(&choice.default, true),
        );
        self.open_menu_of("editor-types", menu, w, cx);
    }

    pub(super) fn choose_editor_type(
        &mut self,
        action: &ChooseEditor,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(choice) = self.editor_choice(self.active) else {
            return;
        };
        let path = self.tabs[self.active].path();
        if let Some(path) = path.filter(|_| action.always) {
            let rules = self.settings.mine(ASSOCIATIONS);
            let mut rules = rules
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            rules.insert(pattern(path), json!(action.id));
            self.set_preference(false, ASSOCIATIONS, rules.into(), cx);
        }
        if action.id != choice.current {
            self.reopen_as(&action.id);
        }
    }

    /// Whether the active editor is a file that extensions can open too.
    pub(super) fn editor_type_available(&self) -> bool {
        let tab = self.tabs.get(self.active);
        let kind = match tab {
            Some(
                Tab::Doc(_) | Tab::Linked(_) | Tab::Custom(_) | Tab::Image(_) | Tab::Notebook(_),
            ) => true,
            Some(Tab::Unopened(page)) => {
                matches!(page.why, unopened::Why::Binary | unopened::Why::Encoding)
            }
            _ => false,
        };
        let inside = self.groups.is_inner(self.active);
        kind && !inside && self.host.is_some() && self.text_key(self.active).is_some()
    }

    pub(super) fn editor_type_command(&self, id: &str) {
        if id == AS_TEXT {
            self.reopen_as(TEXT);
        } else {
            self.reopen(json!({"toggle": true}));
        }
    }

    pub(super) fn reopen_as(&self, view_type: &str) {
        self.reopen(json!({"viewType": view_type}));
    }

    fn reopen(&self, mut event: Value) {
        if !self.editor_type_available() {
            return;
        }
        let tab = &self.tabs[self.active];
        event["type"] = "openEditor".into();
        event["path"] = json!(self.text_key(self.active));
        if let Tab::Unopened(page) = tab {
            event["readError"] = page.why.text().into();
        } else if let Tab::Image(page) = tab {
            event["readError"] = media::SHOWN.into();
            event["shown"] = page.kind.id().into();
        }
        self.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(id: &str, include: &str) -> EditorType {
        EditorType {
            id: id.into(),
            label: id.to_uppercase(),
            include: vec![include.into()],
            ..Default::default()
        }
    }

    fn ids(choice: &Choice) -> Vec<&str> {
        choice.editors.iter().map(|(id, _)| id.as_str()).collect()
    }

    #[test]
    fn a_file_has_the_editors_for_its_name() {
        let mut table = kind("table", "*.csv");
        table.from = Some("Tables".into());
        let mut notes = kind("notes", "*.{md,txt}");
        notes.optional = true;
        let mut book = kind("book", "*.md");
        book.notebook = true;
        book.exclude = vec!["readme.*".into()];
        let types = [table, notes, book];
        let of = |name: &str, current: &str, named: Option<&str>| {
            Choice::new(&types, Path::new(name), current, named)
        };

        let choice = of("/a/list.CSV", "default", None);
        assert_eq!(ids(&choice), ["table", "default"]);
        assert_eq!(choice.editors[0].1, "TABLE - Tables");
        assert_eq!(
            (choice.label(), choice.default.as_str()),
            ("Text Editor", "table")
        );
        // An optional editor never opens by itself, but a notebook does.
        assert_eq!(of("/a/b.txt", "default", None).default, "default");
        let choice = of("/a/b.md", "notes", None);
        assert_eq!(ids(&choice), ["notes", "book", "default"]);
        assert_eq!((choice.label(), choice.default.as_str()), ("NOTES", "book"));
        assert_eq!(of("/a/b.md", "notes", Some("notes")).default, "notes");
        assert_eq!(of("/a/b.md", "notes", Some("missing")).default, "book");
        assert_eq!(
            ids(&of("/a/README.md", "default", None)),
            ["notes", "default"]
        );
        assert_eq!(ids(&of("/a/b.rs", "default", None)), ["default"]);
        // Only a drawing is also a text.
        assert_eq!(ids(&of("/a/b.png", media::IMAGE, None)), [media::IMAGE]);
        assert_eq!(
            ids(&of("/a/b.svg", media::IMAGE, None)),
            [media::IMAGE, "default"]
        );
    }

    #[test]
    fn a_setting_hides_editors_that_are_not_in_use() {
        let types = [kind("table", "*.csv")];
        let choice = Choice::new(&types, Path::new("a.csv"), "table", None);
        let hidden = json!(["table", "default", 3]);
        assert_eq!(ids(&choice.clone().without(&hidden)), ["table"]);
        assert_eq!(ids(&choice.without(&Value::Null)), ["table", "default"]);
    }

    #[test]
    fn a_default_is_for_files_of_the_same_kind() {
        assert_eq!(pattern(Path::new("/a/b.test.md")), "*.md");
        assert_eq!(pattern(Path::new("/a/Makefile")), "Makefile");
    }
}
