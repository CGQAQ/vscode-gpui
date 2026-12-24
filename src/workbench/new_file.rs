//! "New File…" lists what extensions can create, and creates a file from a
//! typed name.
use super::*;
use file_dialogs::{Ask, Kind};
use gpui::App;
use std::cmp::Ordering;

pub(super) const LIST: &str = "welcome.showNewFileEntries";
pub(super) const CREATE: &str = "workbench.action.files.newFile";
/// For the menu of a button for new tabs.
pub(super) const MARKDOWN: &str = "workbench.action.files.newMarkdownDocumentFromNewTabButton";
const TEXT: &str = "workbench.action.files.newUntitledFile";
/// The command of the built-in extension for Jupyter notebooks.
const JUPYTER: &str = "ipynb.newUntitledIpynb";
const BUILT_IN: &str = "Built-In";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Entry {
    pub id: String,
    title: String,
    /// The extension it comes from.
    from: String,
    group: String,
}

impl Entry {
    fn own(id: &str, title: String) -> Self {
        Self {
            id: id.into(),
            title,
            from: BUILT_IN.into(),
            group: "file".into(),
        }
    }

    fn header(&self) -> &str {
        match self.group.as_str() {
            "file" => "File",
            "notebook" => "Notebook",
            group => group,
        }
    }
}

/// Files, notebooks, then the rest. Built-in entries come first in each.
fn order(one: &Entry, other: &Entry) -> Ordering {
    let place = |entry: &Entry| match entry.group.as_str() {
        "file" => 0,
        "notebook" => 1,
        _ => 2,
    };
    let own = |entry: &Entry| entry.from != BUILT_IN;
    (place(one).cmp(&place(other)))
        .then_with(|| own(one).cmp(&own(other)))
        .then_with(|| other.from.to_lowercase().cmp(&one.from.to_lowercase()))
}

pub(super) struct Menu {
    entries: Vec<Entry>,
}

impl Menu {
    /// What a click on a row runs, and the name for a new file.
    pub fn chosen(&self, index: usize, typed: &str) -> Option<(String, Option<String>)> {
        match index.checked_sub(1) {
            None if typed.is_empty() => None,
            None => Some((CREATE.into(), Some(typed.to_owned()))),
            Some(at) => Some((self.entries.get(at)?.id.clone(), None)),
        }
    }

    /// The rows for a text. The first index is the file with the typed name.
    fn rows(&self, typed: &str) -> Vec<(usize, Entry, fuzzy::Marks, fuzzy::Marks)> {
        let mut rows = vec![];
        if !typed.is_empty() {
            let title = format!("Create New File ({typed})");
            let marks = quick_access::marks(&title, typed).unwrap_or_default();
            rows.push((0, Entry::own(CREATE, title), marks, vec![]));
        }
        for (at, entry) in self.entries.iter().enumerate() {
            let title = fuzzy::words(typed, &entry.title);
            let from = fuzzy::words(typed, &entry.from);
            if title.is_some() || from.is_some() {
                let (title, from) = (title.unwrap_or_default(), from.unwrap_or_default());
                rows.push((at + 1, entry.clone(), title, from));
            }
        }
        rows
    }
}

impl Workbench {
    fn new_file_entries(&self, w: &Window, cx: &App) -> Vec<Entry> {
        let mut entries = vec![Entry::own(TEXT, "Text File".into())];
        if let Some(menus) = self.contributions.menus() {
            // The menu can be about an editor that was active before.
            let mask = match self.menu_mask(self.binding_focus(w, cx), cx) {
                0 => u32::MAX,
                mask => mask,
            };
            let shown =
                (menus.create.iter()).filter(|item| item.visible & item.enabled & mask != 0);
            entries.extend(shown.filter_map(|item| {
                let id = item.id.clone()?;
                let owner = self
                    .extensions
                    .iter()
                    .find(|ext| ext.commands.iter().any(|cmd| cmd.id == id));
                Some(Entry {
                    from: owner.map_or(BUILT_IN, |ext| &ext.name).to_owned(),
                    title: item.title.clone(),
                    group: item.group.clone(),
                    id,
                })
            }));
        }
        if self.host.is_none() && self.builtin_languages().notebooks {
            // It starts the extension.
            entries.push(Entry {
                group: "notebook".into(),
                ..Entry::own(JUPYTER, "Jupyter Notebook".into())
            });
        }
        entries.sort_by(order);
        entries
    }

    /// A new document that already knows its language.
    pub(super) fn new_markdown(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.new_file(w, cx);
        self.set_mode(self.active, "markdown".into(), true, cx);
    }

    pub(super) fn show_new_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let entries = self.new_file_entries(w, cx);
        if entries.len() == 1 {
            return self.new_file(w, cx);
        }
        self.remember_palette_focus(w, cx);
        self.pick(Picker::NewFile(Menu { entries }), w, cx);
    }

    pub(super) fn list_new_files(&mut self, cx: &mut Context<Self>) {
        let Some(Picker::NewFile(menu)) = &self.picker else {
            return;
        };
        let typed = self.query.read(cx).value();
        let mut group = String::new();
        let rows = menu.rows(&typed).into_iter();
        self.choices = rows
            .map(|(index, entry, marks, detail_marks)| {
                let header = entry.header();
                let starts = (header != group).then(|| header.to_owned().into());
                group = header.to_owned();
                Choice {
                    index,
                    marks,
                    detail_marks,
                    group: starts,
                    keys: self.contributed_shortcut(&entry.id, cx),
                    title: entry.title,
                    detail: entry.from,
                    ..Default::default()
                }
            })
            .collect();
        self.selected = 0;
        self.choice_scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// The key of a command, whether it is built in or not.
    fn contributed_shortcut(&self, id: &str, cx: &App) -> String {
        let native = native_commands::native(id).unwrap_or(id);
        if let Some((id, _, key)) = COMMANDS.iter().find(|entry| entry.0 == native) {
            return self.palette_shortcut(id, key, cx);
        }
        self.palette_entries(cx)
            .find(|(cmd, _)| cmd.id == id)
            .and_then(|(_, key)| key.map(str::to_owned))
            .unwrap_or_default()
    }

    pub(super) fn choose_new_file(
        &mut self,
        (id, name): (String, Option<String>),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id.as_str() {
            CREATE => self.create_new_file(&json!({ "fileName": name }), w, cx),
            TEXT => self.new_file(w, cx),
            JUPYTER if self.host.is_none() => {
                let event = json!({ "type": "command", "id": id, "args": [] });
                self.start_notebooks_with(event, w, cx);
            }
            id => self.execute(id),
        }
    }

    /// Ask for a place, write an empty file there and open it.
    pub(super) fn create_new_file(
        &mut self,
        options: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = |key: &str| options[key].as_str().map(str::to_owned);
        let (language, editor) = (text("languageId"), text("viewType"));
        let wanted = text("fileName").unwrap_or_else(|| "Untitled.txt".into());
        // The name can have folders in front.
        let start = self.file_folder().join(wanted);
        let folder = start.parent().map(Path::to_owned).unwrap_or_default();
        let ask = Ask {
            label: Some("Create File".into()),
            ..Ask::new(Kind::Save, folder)
                .title("Create File")
                .name(&name(&start))
        };
        let path = self.ask_path(ask, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Some(path) = path.await else { return };
            let _ = this.update_here(cx, |app, w, cx| {
                if let Err(error) = std::fs::write(&path, "") {
                    let text = format!("Could not create {}: {error}", path.display());
                    return app.message("error", text, cx);
                }
                app.workspace.refresh();
                let path = workspace::canonicalize(&path).unwrap_or(path);
                if let Some(id) = editor {
                    return app.send(json!({"type":"openEditor","path":path,"viewType":id}));
                }
                let placement = host::Placement {
                    preview: Some(false),
                    ..Default::default()
                };
                app.open_encoded(&path, None, placement, w, cx);
                if let Some(id) = language
                    && let Some(ix) = app.index(&path)
                {
                    app.set_mode(ix, id, true, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, from: &str, group: &str) -> Entry {
        Entry {
            id: title.to_lowercase(),
            title: title.into(),
            from: from.into(),
            group: group.into(),
        }
    }

    #[test]
    fn groups_and_built_in_entries_come_first() {
        let mut entries = [
            entry("Other", "Alpha", "misc"),
            entry("Notebook", "Jupyter", "notebook"),
            entry("Page", "Alpha", "file"),
            entry("Chart", "Zeta", "file"),
            Entry::own(TEXT, "Text File".into()),
        ];
        entries.sort_by(order);
        let titles: Vec<_> = entries.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(titles, ["Text File", "Chart", "Page", "Notebook", "Other"]);
    }

    #[test]
    fn a_typed_name_comes_before_the_matching_entries() {
        let menu = Menu {
            entries: vec![
                Entry::own(TEXT, "Text File".into()),
                entry("Notebook", "Jupyter", "notebook"),
            ],
        };
        let rows = |typed: &str| {
            let rows = menu.rows(typed).into_iter();
            rows.map(|(ix, entry, _, _)| (ix, entry.title))
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(""), [(1, "Text File".into()), (2, "Notebook".into())]);
        assert_eq!(
            rows("jup"),
            [(0, "Create New File (jup)".into()), (2, "Notebook".into())]
        );
        assert_eq!(menu.chosen(0, ""), None);
        let (id, name) = menu.chosen(0, "a.md").unwrap();
        assert_eq!((id.as_str(), name.as_deref()), (CREATE, Some("a.md")));
        assert_eq!(menu.chosen(2, "jup").unwrap().0, "notebook");
        assert_eq!(menu.chosen(3, ""), None);
    }
}
