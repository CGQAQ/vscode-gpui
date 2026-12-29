//! Snippet files of the user and of the folders in the workspace: the list
//! that opens or creates one. The extension host reads what is in them.
use super::*;
use crate::workbench::locale::say;
use crate::{disk, jsonc, remote};
use anyhow::{Context as _, Result, ensure};
use std::{collections::HashSet, fs};

pub(super) const OPEN: &str = "workbench.action.openSnippets";
pub(super) const INSERT: &str = "editor.action.insertSnippet";
pub(super) const SURROUND: &str = "editor.action.surroundWithSnippet";
pub(super) const FILL: &str = "workbench.action.populateFileFromSnippet";

/// Files for several languages. The others are named after their language.
const SHARED: &str = "code-snippets";
const NAMES: usize = 4;

const SHARED_INTRO: &str = r#"{
	// Place your {place} snippets here. Each snippet is defined under a snippet name and has a scope, prefix, body and 
	// description. Add comma separated ids of the languages where the snippet is applicable in the scope field. If scope 
	// is left empty or omitted, the snippet gets applied to all languages. The prefix is what is 
	// used to trigger the snippet and the body will be expanded and inserted. Possible variables are: 
	// $1, $2 for tab stops, $0 for the final cursor position, and ${1:label}, ${2:another} for placeholders. 
	// Placeholders with the same ids are connected."#;
const INTRO: &str = r#"{
	// Place your snippets for {place} here. Each snippet is defined under a snippet name and has a prefix, body and 
	// description. The prefix is what is used to trigger the snippet and the body will be expanded and inserted. Possible variables are:
	// $1, $2 for tab stops, $0 for the final cursor position, and ${1:label}, ${2:another} for placeholders. Placeholders with the 
	// same ids are connected."#;
const SCOPE: &str = "\t// \t\"scope\": \"javascript,typescript\",\n";
const EXAMPLES: &str = r#"
	// Example:
	// "Print to console": {
	// 	"scope": "javascript,typescript",
	// 	"prefix": "log",
	// 	"body": [
	// 		"console.log('$1');",
	// 		"$2"
	// 	],
	// 	"description": "Log output to console"
	// }
	//
	// You can also restrict snippets to specific files using include/exclude patterns:
	// "Test snippet": {
	// 	"scope": "javascript,typescript",
	// 	"prefix": "test",
	// 	"body": "test('$1', () => {\n\t$0\n});",
	// 	"include": ["**/*.test.ts", "*.spec.ts"],
	// 	"exclude": ["**/temp/*.ts"],
	// 	"description": "Insert test block"
	// }
}"#;

/// A new file explains how to write a snippet. `place` is a language, or
/// where a shared file belongs.
fn guide(place: &str, shared: bool) -> String {
    let (intro, examples) = match shared {
        true => (SHARED_INTRO, EXAMPLES.to_owned()),
        false => (INTRO, EXAMPLES.replace(SCOPE, "")),
    };
    intro.replace("{place}", place) + &examples
}

fn extension(path: &Path) -> &str {
    path.extension().and_then(|ext| ext.to_str()).unwrap_or("")
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// A shared file of a folder, and what is in it.
struct Shared {
    path: PathBuf,
    data: Value,
}

/// As much as such a file can have. The extension host reads no larger one.
const MOST: u64 = 2 * 1024 * 1024;

/// The shared files in a folder that isn't on this computer. This waits for it.
fn shared_there(folder: &Path) -> Vec<Shared> {
    let items = disk::items_now(folder).unwrap_or_default().into_iter();
    // Those of a project must not lead out of it, as in the host.
    let files = items.filter(|item| !item.folder && !item.link);
    let files = files.filter(|item| extension(&item.path) == SHARED);
    let read = |path: PathBuf| {
        let bytes = disk::read(&path, MOST).unwrap_or_default();
        let data = jsonc::jsonc(&String::from_utf8_lossy(&bytes)).unwrap_or_default();
        Shared { path, data }
    };
    let mut found: Vec<_> = files.map(|item| read(item.path)).collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// Whether there is a file with this name. The list has asked for those of
/// other computers.
fn is_taken(path: &Path) -> bool {
    if !remote::is(path) {
        return path.try_exists().unwrap_or(true);
    }
    let name = file_name(path);
    let same = |other: &Path| match remote::on_windows(path) {
        true => file_name(other).eq_ignore_ascii_case(&name),
        false => file_name(other) == name,
    };
    let items = path.parent().map(disk::items).and_then(Result::ok);
    items.is_some_and(|items| items.iter().any(|item| same(&item.path)))
}

fn files(folder: &Path, accepts: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let paths = entries.map(|entry| entry.path());
    let mut found: Vec<_> = paths
        .filter(|path| accepts(extension(path)) && path.is_file())
        .collect();
    found.sort();
    found
}

/// The user's own files in a folder.
pub(super) fn own(folder: &Path) -> Vec<PathBuf> {
    files(folder, |ext| ext == "json" || ext == SHARED)
}

/// Copies the user's own files to another profile.
pub(super) fn copy(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for file in own(from) {
        fs::copy(&file, to.join(file_name(&file)))
            .with_context(|| format!("Cannot copy {}", file.display()))?;
    }
    Ok(())
}

/// The languages that the snippets in a shared file are for. Without any the
/// file is for all of them.
fn scopes(data: &Value, known: &HashSet<&str>) -> String {
    let mut names: Vec<String> = vec![];
    let entries = data.as_object().into_iter().flatten();
    // Older files have groups of snippets.
    let snippets = entries.flat_map(|(_, entry)| match entry.get("body") {
        Some(_) => vec![entry],
        None => entry
            .as_object()
            .into_iter()
            .flatten()
            .map(|(_, entry)| entry)
            .collect(),
    });
    for snippet in snippets {
        let scopes = snippet["scope"].as_str().unwrap_or("").split(',');
        for id in scopes.map(str::trim).filter(|id| known.contains(id)) {
            let name = document::languages::title(id);
            if names.contains(&name) {
                continue;
            }
            if names.len() == NAMES {
                names.push(format!("{name}..."));
                return format!("({})", names.join(", "));
            }
            names.push(name);
        }
    }
    match names.is_empty() {
        true => "(global)".into(),
        false => format!("({})", names.join(", ")),
    }
}

enum Target {
    Open(PathBuf),
    Language(PathBuf, String),
    /// A file whose name the user types.
    Named {
        folder: PathBuf,
        place: String,
    },
}

pub(super) struct Entry {
    title: String,
    detail: String,
    target: Target,
}

impl Entry {
    fn new(title: impl Into<String>, detail: impl Into<String>, target: Target) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            target,
        }
    }
}

/// The file for the language in front comes first.
fn promote(entries: &mut [Entry], active: impl Fn(&Entry) -> bool) {
    if let Some(at) = entries.iter().position(active) {
        entries[at].detail.push_str(" *");
        entries[..=at].rotate_right(1);
    }
}

pub(super) enum Menu {
    Files {
        entries: Vec<Entry>,
        existing: usize,
    },
    /// The name of a new file. A mistake is shown once there is something to
    /// correct.
    Name {
        folder: PathBuf,
        place: String,
        tried: bool,
    },
}

impl Menu {
    pub fn prompt(&self) -> &'static str {
        match self {
            Self::Files { .. } => "Select Snippets File or Create Snippets",
            Self::Name { .. } => "Type snippet file name",
        }
    }

    pub fn is_input(&self) -> bool {
        matches!(self, Self::Name { .. })
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        if let Self::Files { entries, .. } = self {
            for (index, entry) in entries.iter().enumerate() {
                add(index, &entry.title, &entry.detail);
            }
        }
    }

    /// The name of the group that starts with this row.
    pub fn group(&self, index: usize) -> Option<&'static str> {
        match self {
            Self::Files { existing, .. } if index == *existing => Some("New Snippets"),
            Self::Files { .. } if index == 0 => Some("Existing Snippets"),
            _ => None,
        }
    }

    fn mistake(&self, name: &str) -> Option<String> {
        let Self::Name { folder, .. } = self else {
            return None;
        };
        if name.is_empty() {
            return Some("Invalid file name".into());
        }
        if workspace::operations::validate_name(name).is_err() {
            return Some(phrase(&format!("'{name}' is not a valid file name")).into_owned());
        }
        is_taken(&target(folder, name))
            .then(|| phrase(&format!("'{name}' already exists")).into_owned())
    }

    pub fn shown_mistake(&self, name: &str) -> Option<String> {
        let ready = !name.is_empty() || matches!(self, Self::Name { tried: true, .. });
        self.mistake(name).filter(|_| ready)
    }

    /// Whether Enter can end the list. A wrong name stays, to be corrected.
    pub fn accepts(&mut self, name: &str) -> bool {
        let mistake = self.mistake(name).is_some();
        if let Self::Name { tried, .. } = self {
            *tried |= mistake;
        }
        !mistake
    }
}

fn target(folder: &Path, name: &str) -> PathBuf {
    match extension(Path::new(name)) == SHARED {
        true => folder.join(name),
        false => folder.join(format!("{name}.{SHARED}")),
    }
}

impl Workbench {
    fn snippet_folders(&self) -> impl Iterator<Item = PathBuf> {
        let folders = self.workspace.project.folders.iter();
        folders.map(|folder| folder.path.join(".vscode"))
    }

    /// Those of folders on this computer.
    fn shared_snippets(&self) -> Vec<PathBuf> {
        let found = self.snippet_folders().filter(|dir| !remote::is(dir));
        let found = found.filter(|dir| !dir.is_symlink());
        let found = found.flat_map(|dir| files(&dir, |ext| ext == SHARED));
        // Those of a project must not lead out of it, as in the host.
        found.filter(|path| !path.is_symlink()).collect()
    }

    /// Whether there are snippets that need no extension.
    pub(super) fn has_own_snippets(&self) -> bool {
        let home = self.profiles.file(profiles::Part::Snippets);
        let own = |ext: &str| ext == "json" || ext == SHARED;
        home.is_ok_and(|home| !files(&home, own).is_empty())
            || self.trust.trusted && !self.shared_snippets().is_empty()
    }

    /// Whether the command list has this command. Surrounding needs a
    /// selection in a file that can change.
    pub(super) fn snippets_available(&self, id: &str) -> bool {
        id != SURROUND
            || self
                .tabs
                .get(self.active)
                .and_then(Tab::doc)
                .is_some_and(|doc| {
                    let selected = |(anchor, head): &(Pos, Pos)| anchor != head;
                    doc.readonly.is_none()
                        && (selected(&doc.selection) || doc.secondary.iter().any(selected))
                })
    }

    /// Let the extension host list the snippets for the file.
    pub(super) fn choose_snippet(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.active_key().is_none() {
            return self.message("info", "Open a file before you insert a snippet.", cx);
        }
        if !self.may_use_extensions(cx) {
            return;
        }
        if self.host.is_none() {
            let text = "Create a snippets file or load a snippet extension first.";
            return self.message("info", text, cx);
        }
        self.cancel_completion(cx);
        self.execute(id);
    }

    pub(super) fn configure_snippets(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.profiles.file(profiles::Part::Snippets) {
            Ok(home) => self.choose_snippet_file(&home, w, cx),
            Err(err) => self.message("error", format!("{err:#}"), cx),
        }
    }

    /// The files of a profile, which can be one that this window doesn't use.
    pub(super) fn choose_snippet_file(
        &mut self,
        home: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let there: Vec<_> = (self.snippet_folders())
            .filter(|dir| remote::is(dir))
            .collect();
        if there.is_empty() {
            return self.list_snippet_files(home, vec![], w, cx);
        }
        let home = home.to_owned();
        cx.spawn_in(w, async move |this, cx| {
            let found = cx.background_spawn(async move {
                let found = there.iter().flat_map(|dir| shared_there(dir));
                found.collect()
            });
            let found = found.await;
            let _ = this.update_here(cx, |app, w, cx| app.list_snippet_files(&home, found, w, cx));
        })
        .detach();
    }

    fn list_snippet_files(
        &mut self,
        home: &Path,
        there: Vec<Shared>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let languages = document::languages::list();
        let languages: Vec<_> = languages.into_iter().map(|language| language.id).collect();
        let active = self.tabs.get(self.active).and_then(Tab::doc);
        let active = active.map(|doc| doc.language().to_owned());
        let menu = self.snippet_menu(home, there, &languages, active.as_deref());
        self.pick(Picker::SnippetFiles(Box::new(menu)), w, cx);
    }

    fn snippet_menu(
        &self,
        home: &Path,
        there: Vec<Shared>,
        languages: &[String],
        active: Option<&str>,
    ) -> Menu {
        let project = &self.workspace.project;
        let known: HashSet<_> = languages.iter().map(String::as_str).collect();
        let own = files(home, |ext| ext == SHARED);
        let read = |path: PathBuf| {
            let data = jsonc::read(&path, Value::Null).unwrap_or_default();
            Shared { path, data }
        };
        let folders = self.shared_snippets().into_iter().map(read).chain(there);
        let shared: Vec<_> = (own.into_iter().map(read))
            .map(|file| (file, say("Global User Snippet")))
            .chain(folders.map(|file| (file, "Workspace Snippet")))
            .collect();
        let twice = |path: &Path| {
            let same = shared
                .iter()
                .filter(|(other, _)| other.path.file_name() == path.file_name());
            same.count() > 1
        };
        let mut entries: Vec<_> = (shared.iter())
            .map(|(Shared { path, data }, source)| {
                let mut detail = scopes(data, &known);
                if twice(path) {
                    detail += &format!(" · ({source}) {}", project.label(path));
                }
                Entry::new(file_name(path), detail, Target::Open(path.clone()))
            })
            .collect();
        entries.sort_by_key(|entry| entry.title.to_lowercase());

        let written = files(home, |ext| ext == "json");
        let stem = |path: &Path| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        let used: HashSet<_> = written.iter().map(|path| stem(path)).collect();
        entries.extend(written.into_iter().map(|path| {
            let detail = format!("({})", document::languages::title(&stem(&path)));
            Entry::new(file_name(&path), detail, Target::Open(path))
        }));
        if let Some(active) = active {
            let name = format!("{active}.json");
            promote(&mut entries, |entry| entry.title == name);
        }

        let existing = entries.len();
        let named = |folder: PathBuf, place: String| Target::Named { folder, place };
        entries.push(Entry::new(
            "New Global Snippets file...",
            "",
            named(home.to_owned(), "global".into()),
        ));
        entries.extend(project.folders.iter().map(|folder| {
            let title = format!("New Snippets file for '{}'...", folder.name);
            let place = format!("{} workspace", folder.name);
            Entry::new(title, "", named(folder.path.join(".vscode"), place))
        }));

        let ids = languages.iter().filter(|id| !used.contains(*id));
        let mut new: Vec<_> = ids
            .map(|id| {
                let path = home.join(format!("{id}.json"));
                let name = document::languages::title(id);
                Entry::new(
                    name.clone(),
                    format!("({id})"),
                    Target::Language(path, name),
                )
            })
            .collect();
        new.sort_by_key(|entry| entry.title.to_lowercase());
        if let Some(active) = active {
            promote(&mut new, |entry| entry.detail == format!("({active})"));
        }
        entries.extend(new);
        Menu::Files { entries, existing }
    }

    pub(super) fn submit_snippet_file(
        &mut self,
        menu: Menu,
        item: Option<usize>,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = match menu {
            Menu::Name { folder, place, .. } => {
                let path = target(&folder, name);
                self.create_snippet_file(&path, &guide(&place, true), w, cx)
            }
            Menu::Files { mut entries, .. } => {
                let Some(item) = item.filter(|item| *item < entries.len()) else {
                    return;
                };
                match entries.swap_remove(item).target {
                    Target::Open(path) => {
                        self.open_snippet_file(&path, w, cx);
                        Ok(())
                    }
                    Target::Language(path, language) => {
                        self.create_snippet_file(&path, &guide(&language, false), w, cx)
                    }
                    Target::Named { folder, place } => {
                        let menu = Menu::Name {
                            folder,
                            place,
                            tried: false,
                        };
                        return self.pick(Picker::SnippetFiles(Box::new(menu)), w, cx);
                    }
                }
            }
        };
        if let Err(err) = result {
            self.message(
                "error",
                format!("Could not create the snippets file. {err:#}"),
                cx,
            );
        }
    }

    fn create_snippet_file(
        &mut self,
        path: &Path,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if remote::is(path) {
            self.open_or_make_there(path, text.as_bytes(), Default::default(), w, cx);
            return Ok(());
        }
        // Another window can have made it since the list opened.
        if !path.try_exists()? {
            let folder = path.parent().context("Missing folder")?;
            let own = path.starts_with(settings::profile()?);
            ensure!(
                own || !folder.is_symlink(),
                "Cannot create snippets through a symbolic link"
            );
            fs::create_dir_all(folder)?;
            document::save(path, text, &Default::default(), true)?;
        }
        self.open_snippet_file(path, w, cx);
        Ok(())
    }

    fn open_snippet_file(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.open_text_view(path, Default::default(), w, cx) else {
            return;
        };
        // These files have comments, whatever their name says.
        let doc = self.tabs.get(ix).and_then(Tab::doc);
        if doc.is_some_and(|doc| doc.language() == "json") {
            self.set_mode(ix, "snippets".into(), true, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_files_explain_themselves_and_are_valid() {
        let shared = guide("API workspace", true);
        assert!(shared.starts_with("{\n\t// Place your API workspace snippets here."));
        assert!(shared.contains(
            "\n\t// \t\"scope\": \"javascript,typescript\",\n\t// \t\"prefix\": \"log\","
        ));
        assert!(shared.contains(r#""test('$1', () => {\n\t$0\n});","#));
        assert!(shared.contains("${1:label}, ${2:another}"));
        let one = guide("Rust", false);
        assert!(one.contains("Place your snippets for Rust here.") && !one.contains("scope"));
        assert!(one.contains("\t// \"Print to console\": {\n\t// \t\"prefix\": \"log\","));
        for text in [shared, one] {
            assert_eq!(jsonc::jsonc(&text).unwrap(), json!({}));
            assert!(
                text.lines()
                    .all(|line| matches!(line, "{" | "}") || line.starts_with("\t//"))
            );
        }
    }

    #[test]
    fn a_shared_file_names_up_to_four_languages() {
        let known = HashSet::from(["rust", "cpp", "css", "go", "python", "ruby"]);
        let data = json!({
            "A": {"body": "", "scope": "rust, cpp"},
            "Group": {"B": {"body": "", "scope": "rust,nothing"}},
        });
        assert_eq!(scopes(&data, &known), "(Rust, C++)");
        let data = json!({"A": {"body": "", "scope": "rust,cpp,css,go,python,ruby"}});
        assert_eq!(scopes(&data, &known), "(Rust, C++, CSS, Go, Python...)");
        assert_eq!(scopes(&json!({"A": {"body": ""}}), &known), "(global)");
        assert_eq!(scopes(&Value::Null, &known), "(global)");
    }

    #[test]
    fn a_wrong_name_is_shown_when_there_is_something_to_correct() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("mine.code-snippets"), "{}").unwrap();
        let folder = dir.path().to_owned();
        let mut menu = Menu::Name {
            folder,
            place: "global".into(),
            tried: false,
        };
        assert_eq!(menu.shown_mistake(""), None);
        assert!(!menu.accepts(""));
        assert_eq!(menu.shown_mistake("").as_deref(), Some("Invalid file name"));
        for (name, mistake) in [
            ("a/b", "'a/b' is not a valid file name"),
            ("mine", "'mine' already exists"),
            ("mine.code-snippets", "'mine.code-snippets' already exists"),
        ] {
            assert_eq!(menu.shown_mistake(name).as_deref(), Some(mistake));
            assert!(!menu.accepts(name));
        }
        assert!(menu.accepts("other") && menu.accepts("mine.json"));
        assert_eq!(
            target(Path::new("x"), "a.b"),
            Path::new("x").join("a.b.code-snippets")
        );
    }

    #[test]
    fn the_language_in_front_comes_first() {
        let entry = |title: &str| Entry::new(title, "x", Target::Open(PathBuf::new()));
        let mut entries = vec![entry("a"), entry("b"), entry("c")];
        promote(&mut entries, |entry| entry.title == "c");
        let shown: Vec<_> = entries
            .iter()
            .map(|e| (e.title.as_str(), e.detail.as_str()))
            .collect();
        assert_eq!(shown, [("c", "x *"), ("a", "x"), ("b", "x")]);
    }
}
