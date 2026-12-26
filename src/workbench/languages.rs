//! The language of an editor: the list to choose one, and how it follows
//! `files.associations` and the languages of extensions.
use super::*;
use crate::document::languages::{self, Named};

const ASSOCIATIONS: &str = "files.associations";

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Detect,
    /// Choose the language of all files like this one.
    Associate,
    Settings,
    Extensions,
    /// A place in the list of languages.
    Language(usize),
}

pub(super) struct Menu {
    rows: Vec<Row>,
    languages: Vec<Named>,
    current: String,
    /// The ending of the file, or its name.
    kind: String,
    /// The entry of `files.associations` to write, instead of a new language
    /// for the editor.
    pattern: Option<String>,
    prompt: String,
}

/// The ending with its dot, or the whole name of a file without one.
fn kind(path: &Path) -> String {
    let ending = path.extension().and_then(|ending| ending.to_str());
    ending.map_or_else(|| document::name(path), |ending| format!(".{ending}"))
}

/// The key for files like this one in `files.associations`.
fn pattern(path: &Path) -> String {
    let (kind, name) = (kind(path), document::name(path));
    if kind == name || name.starts_with('.') {
        name
    } else {
        format!("*{kind}")
    }
}

impl Menu {
    fn new(current: String, path: Option<&Path>, has_text: bool) -> Self {
        let languages = languages::list();
        let mut rows = vec![];
        if has_text {
            rows.push(Row::Detect);
        }
        if path.is_some() {
            rows.extend([Row::Associate, Row::Settings, Row::Extensions]);
        }
        rows.extend((0..languages.len()).map(Row::Language));
        Self {
            rows,
            languages,
            current,
            kind: path.map(kind).unwrap_or_default(),
            pattern: None,
            prompt: "Select Language Mode".into(),
        }
    }

    fn associate(path: &Path) -> Self {
        let mut menu = Self::new(document::language(path).into(), None, false);
        menu.kind = kind(path);
        menu.pattern = Some(pattern(path));
        menu.prompt = format!("Select Language Mode to Associate with '{}'", menu.kind);
        menu
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    fn row(&self, row: Row) -> (String, String) {
        let kind = &self.kind;
        let title = match row {
            Row::Detect => "Auto Detect".into(),
            Row::Associate => format!("Configure File Association for '{kind}'..."),
            Row::Settings => {
                let name = languages::title(&self.current);
                format!("Configure '{name}' language based settings...")
            }
            Row::Extensions => format!("Search Marketplace Extensions for '{kind}'..."),
            Row::Language(ix) => {
                let language = &self.languages[ix];
                let current = language.id == self.current;
                let detail = match (&self.pattern, current) {
                    (Some(_), true) => "Current Association".into(),
                    (Some(_), false) => String::new(),
                    (None, true) => format!("({}) - Configured Language", language.id),
                    (None, false) => format!("({})", language.id),
                };
                return (language.name.clone(), detail);
            }
        };
        (title, String::new())
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (ix, row) in self.rows.iter().enumerate() {
            let (title, detail) = self.row(*row);
            add(ix, &title, &detail);
        }
    }

    /// Find languages by the endings of their files too, and name the list.
    pub fn finish(&self, query: &str, list: &mut Vec<picker::Choice>) {
        for (index, row) in self.rows.iter().enumerate() {
            let Row::Language(ix) = *row else { continue };
            let mut endings = self.languages[ix].extensions.iter();
            if query.is_empty()
                || !endings.any(|ending| ending.to_lowercase().contains(query))
                || list.iter().any(|row| row.index == index)
            {
                continue;
            }
            let (title, detail) = self.row(*row);
            list.push(picker::Choice {
                index,
                title,
                detail,
                ..Default::default()
            });
        }
        let is_language =
            |row: &&mut picker::Choice| matches!(self.rows[row.index], Row::Language(_));
        if query.is_empty()
            && self.pattern.is_none()
            && let Some(row) = list.iter_mut().find(is_language)
        {
            row.group = Some("languages (identifier)".into());
        }
    }

    pub fn submit(
        self,
        item: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some(&row) = item.and_then(|item| self.rows.get(item)) else {
            return;
        };
        match row {
            Row::Detect => app.detect_mode(cx),
            Row::Associate => {
                if let Some(path) = app.active_path().map(Path::to_owned) {
                    // The next list opens after this one has closed.
                    cx.spawn_in(w, async move |this, cx| {
                        let _ = this.update_here(cx, |app, w, cx| {
                            let menu = Self::associate(&path);
                            app.pick(Picker::Modes(Box::new(menu)), w, cx);
                        });
                    })
                    .detach();
                }
            }
            Row::Settings => app.show_settings(Some(&format!("@lang:{}", self.current)), w, cx),
            Row::Extensions => {
                let ending = self.kind.strip_prefix('.').unwrap_or(&self.kind);
                app.search_for_extensions(&format!("ext:{ending}"), w, cx);
            }
            Row::Language(ix) => {
                let id = self.languages[ix].id.clone();
                if let Some(pattern) = self.pattern {
                    app.associate_files(pattern, id, cx);
                } else {
                    app.use_mode(id, w, cx);
                }
                app.start_script_host(w, cx);
            }
        }
    }
}

impl Workbench {
    pub(super) fn choose_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let menu = if let Some(language) = self.focused_cell_language() {
            Menu::new(language.to_owned(), None, false)
        } else if let Some(doc) = self.tabs.get(self.active).and_then(Tab::text) {
            Menu::new(
                doc.language().to_owned(),
                doc.path.as_deref(),
                !doc.text.is_empty(),
            )
        } else {
            return;
        };
        self.pick(Picker::Modes(Box::new(menu)), window, cx);
    }

    /// Give the text or the cell in front another language.
    fn use_mode(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.focused_cell().is_some() {
            self.set_cell_language(id, w, cx);
        } else {
            self.set_mode(self.active, id, true, cx);
        }
    }

    /// The same for a shortcut, with the name of a language or its identifier.
    pub(super) fn change_mode(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.focused_cell().is_none() && self.tabs.get(self.active).and_then(Tab::text).is_none()
        {
            return;
        }
        let list = languages::list();
        let by_name = |language: &&languages::Named| language.name.eq_ignore_ascii_case(name);
        let found = list.iter().find(by_name);
        let Some(language) = found.or_else(|| list.iter().find(|language| language.id == name))
        else {
            let text = format!("There is no language with the name {name}.");
            return self.message("error", text, cx);
        };
        self.use_mode(language.id.clone(), w, cx);
        self.start_script_host(w, cx);
    }

    /// Go back to the language that the name, the first line or the text tells.
    fn detect_mode(&mut self, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(doc) = self.tabs.get_mut(ix).and_then(Tab::text_mut) else {
            return;
        };
        doc.detect();
        let id = match &doc.path {
            Some(_) => doc.usual,
            None => languages::detect(doc.key().unwrap_or(Path::new("")), &doc.text),
        };
        if id == languages::PLAIN {
            let text = doc.text.clone();
            if let Some(id) = self.guess_language(&text) {
                return self.take_language(ix, id, cx);
            }
        }
        self.set_mode(ix, id.into(), true, cx);
        if let Some(doc) = self.tabs[ix].doc_mut().filter(|doc| doc.usual == id) {
            doc.mode = None;
        }
    }

    fn associate_files(&mut self, pattern: String, id: String, cx: &mut Context<Self>) {
        let rules = |rules: Option<&Value>| {
            let rules = rules.and_then(Value::as_object);
            rules.cloned().unwrap_or_default()
        };
        let mut own = rules(self.settings.workspace.get(ASSOCIATIONS));
        let workspace = own.contains_key(&pattern);
        if !workspace {
            own = rules(self.settings.mine(ASSOCIATIONS));
        }
        own.insert(pattern, id.into());
        self.set_preference(workspace, ASSOCIATIONS, own.into(), cx);
    }

    /// Read `files.associations`, and give editors their new languages.
    pub(super) fn apply_associations(&mut self, cx: &mut Context<Self>) {
        let user = match self.settings.own_there(ASSOCIATIONS) {
            Some(Value::Object(rules)) => rules,
            _ => Default::default(),
        };
        let folders = self.workspace.project.folders.iter();
        let roots = folders.map(|folder| folder.path.clone()).collect();
        let merged = self.settings.merged(None, ASSOCIATIONS);
        if languages::associate(cx.entity_id().as_u64(), roots, user, merged) {
            self.detect_modes(cx);
        }
    }

    /// Take the languages of the extensions that run.
    pub(super) fn apply_languages(
        &mut self,
        languages: Vec<languages::Language>,
        cx: &mut Context<Self>,
    ) {
        if languages::contribute(cx.entity_id().as_u64(), languages) {
            self.detect_modes(cx);
        }
    }

    fn detect_modes(&mut self, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            if let Some(doc) = self.tabs[ix].doc_mut()
                && doc.detect()
                && (doc.mode.is_none() || doc.guessed)
            {
                let id = doc.usual.to_owned();
                self.set_mode(ix, id, true, cx);
                if let Some(doc) = self.tabs[ix].doc_mut() {
                    doc.mode = None;
                }
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_associated_by_their_ending_or_name() {
        for (path, ending, key) in [
            ("a/main.rs", ".rs", "*.rs"),
            ("a.test.ts", ".ts", "*.ts"),
            ("Dockerfile", "Dockerfile", "Dockerfile"),
            (".gitignore", ".gitignore", ".gitignore"),
            (".eslintrc.json", ".json", ".eslintrc.json"),
        ] {
            assert_eq!(kind(Path::new(path)), ending);
            assert_eq!(pattern(Path::new(path)), key);
        }
    }

    #[test]
    fn a_list_offers_languages_by_name_and_ending() {
        let menu = Menu::new("rust".into(), Some(Path::new("main.rs")), true);
        let rows = |menu: &Menu| {
            let mut rows = vec![];
            menu.choices(|_, title, detail| rows.push(format!("{title} {detail}")));
            rows
        };
        let all = rows(&menu);
        assert_eq!(all[0], "Auto Detect ");
        assert_eq!(all[1], "Configure File Association for '.rs'... ");
        assert_eq!(all[2], "Configure 'Rust' language based settings... ");
        assert!(all.contains(&"Rust (rust) - Configured Language".into()));
        assert!(all.contains(&"C++ (cpp)".into()));
        let mut found = vec![];
        menu.finish(".cmd", &mut found);
        assert_eq!(found[0].title, "Batch");
        let menu = Menu::associate(Path::new("a.rs"));
        assert_eq!(
            menu.prompt(),
            "Select Language Mode to Associate with '.rs'"
        );
        assert!(rows(&menu).contains(&"Rust Current Association".into()));
        assert!(rows(&Menu::new("c".into(), None, false))[0].ends_with(')'));
    }
}
