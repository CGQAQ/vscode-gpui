//! The language of a file, by its name or its first line. Names, order and
//! priorities are those of Code - OSS, whose own languages come with the app.
use crate::pattern::Pattern;
use globset::{GlobBuilder, GlobMatcher};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, RwLock},
};

pub const PLAIN: &str = "plaintext";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Language {
    pub id: String,
    /// The first one is the name. A list without any hides the language.
    pub aliases: Option<Vec<String>>,
    pub extensions: Vec<String>,
    pub filenames: Vec<String>,
    pub filename_patterns: Vec<String>,
    pub first_line: Option<String>,
    /// Whether a TextMate grammar colors it.
    pub grammar: bool,
}

/// One of a list to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    pub filenames: Vec<String>,
}

static BUILTINS: LazyLock<Vec<Language>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../host/src/languages.json"))
        .expect("the bundled languages are valid")
});

/// Languages live as long as the app. Extensions add only a few.
fn intern(id: &str) -> &'static str {
    static IDS: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Default::default);
    let mut ids = IDS.lock().unwrap();
    if let Some(known) = ids.get(id) {
        return known;
    }
    let kept: &'static str = Box::leak(id.into());
    ids.insert(kept);
    kept
}

struct Glob {
    matcher: GlobMatcher,
    /// Longer patterns say more about a file.
    len: usize,
    whole_path: bool,
    id: &'static str,
}

#[derive(Default)]
struct Files {
    names: HashMap<String, &'static str>,
    endings: HashMap<String, &'static str>,
    globs: Vec<Glob>,
}

impl Files {
    fn add_glob(&mut self, pattern: &str, id: &'static str) {
        let glob = GlobBuilder::new(pattern)
            .literal_separator(true)
            .case_insensitive(true)
            .backslash_escape(false)
            .build();
        if let Ok(glob) = glob {
            self.globs.push(Glob {
                matcher: glob.compile_matcher(),
                len: pattern.len(),
                whole_path: pattern.contains('/'),
                id,
            });
        }
    }

    fn add(&mut self, language: &Language) {
        let id = intern(&language.id);
        for name in &language.filenames {
            self.names.insert(name.to_lowercase(), id);
        }
        for ending in language.extensions.iter().filter(|text| !text.is_empty()) {
            self.endings.insert(ending.to_lowercase(), id);
        }
        for pattern in &language.filename_patterns {
            self.add_glob(pattern, id);
        }
    }

    /// Of equal matches the last one counts.
    fn find(&self, path: &Path) -> Option<&'static str> {
        let name = path.file_name()?.to_str()?.to_lowercase();
        if let Some(id) = self.names.get(&name) {
            return Some(id);
        }
        let hits = self.globs.iter().filter(|glob| {
            let target = if glob.whole_path {
                path
            } else {
                Path::new(&name)
            };
            glob.matcher.is_match(target)
        });
        if let Some(glob) = hits.max_by_key(|glob| glob.len) {
            return Some(glob.id);
        }
        name.char_indices()
            .find_map(|(at, _)| self.endings.get(&name[at..]).copied())
    }
}

/// What `files.associations` says.
#[derive(Default)]
struct Rules {
    source: Map<String, Value>,
    files: Files,
}

impl Rules {
    /// Whether anything changed.
    fn read(&mut self, source: Map<String, Value>) -> bool {
        // The order matters too.
        if self.source.iter().eq(source.iter()) {
            return false;
        }
        self.files = Files::default();
        for (pattern, id) in &source {
            if let Some(id) = id.as_str().filter(|id| !id.is_empty()) {
                self.files.add_glob(pattern, intern(id));
            }
        }
        self.source = source;
        true
    }
}

struct Registry {
    user: Rules,
    /// Rules of a window apply below its folders.
    windows: BTreeMap<u64, (Vec<PathBuf>, Rules)>,
    contributed: BTreeMap<u64, Vec<Language>>,
    files: Files,
    lines: Vec<(Pattern, &'static str)>,
    /// Names of all languages. Those without one don't appear in lists.
    names: BTreeMap<&'static str, Named>,
}

impl Registry {
    fn new() -> Self {
        let mut all = Self {
            user: Default::default(),
            windows: Default::default(),
            contributed: Default::default(),
            files: Default::default(),
            lines: vec![],
            names: Default::default(),
        };
        all.build();
        all
    }

    fn build(&mut self) {
        self.files = Default::default();
        self.lines.clear();
        self.names.clear();
        for language in BUILTINS.iter().chain(self.contributed.values().flatten()) {
            self.files.add(language);
            let id = intern(&language.id);
            if let Some(source) = language.first_line.as_deref().filter(|s| !s.is_empty()) {
                let start = if source.starts_with('^') { "" } else { "^" };
                if let Some(pattern) = Pattern::new(&format!("{start}{source}"), "") {
                    self.lines.push((pattern, id));
                }
            }
            let known = self.names.entry(id).or_insert_with(|| Named {
                id: id.into(),
                name: id.into(),
                extensions: vec![],
                filenames: vec![],
            });
            match language.aliases.as_deref() {
                Some([]) => known.name.clear(),
                Some([name, ..]) if !name.is_empty() => known.name = name.clone(),
                _ => {}
            }
            known.extensions.extend_from_slice(&language.extensions);
            known.filenames.extend_from_slice(&language.filenames);
        }
    }

    fn by_name(&self, path: &Path) -> Option<&'static str> {
        let inside = |roots: &[PathBuf]| roots.iter().any(|root| path.starts_with(root));
        let window = self.windows.values().find(|(roots, _)| inside(roots));
        let rules = window.map_or(&self.user, |(_, rules)| rules);
        rules.files.find(path).or_else(|| self.files.find(path))
    }

    fn by_line(&self, text: &str) -> Option<&'static str> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let line = text.split(['\r', '\n']).next().filter(|s| !s.is_empty())?;
        // As much as Code - OSS looks at.
        let end = line
            .char_indices()
            .nth(1000)
            .map_or(line.len(), |(at, _)| at);
        let mut all = self.lines.iter().rev();
        all.find(|(pattern, _)| pattern.test(&line[..end]))
            .map(|&(_, id)| id)
    }

    fn list(&self) -> Vec<Named> {
        let named = self
            .names
            .values()
            .filter(|language| !language.name.is_empty());
        let mut list: Vec<_> = named.cloned().collect();
        list.sort_by_cached_key(|language| language.name.to_lowercase());
        list
    }
}

/// Whether the extension host has colors or snippets for a language that the
/// window doesn't have.
pub fn needs_host(id: &str) -> bool {
    // Both have a few snippets.
    if matches!(id, "c" | "cpp") {
        return true;
    }
    let mut all = BUILTINS.iter();
    all.any(|language| language.id == id && language.grammar) && !super::grammars::is_native(id)
}

static REGISTRY: LazyLock<RwLock<Registry>> = LazyLock::new(|| RwLock::new(Registry::new()));

/// The language of a file by its name.
pub fn language(path: &Path) -> &'static str {
    REGISTRY.read().unwrap().by_name(path).unwrap_or(PLAIN)
}

/// The language of a file by its name, or else by how its text begins.
pub fn detect(path: &Path, text: &str) -> &'static str {
    let all = REGISTRY.read().unwrap();
    let found = all.by_name(path).or_else(|| all.by_line(text));
    found.unwrap_or(PLAIN)
}

/// What to call a language.
pub fn title(id: &str) -> String {
    let all = REGISTRY.read().unwrap();
    let name = all.names.get(id).map(|language| language.name.as_str());
    name.filter(|name| !name.is_empty()).unwrap_or(id).into()
}

/// A name for a new file, so that it has the language again when it is open.
pub fn suggest(name: &str, id: &str) -> String {
    let all = REGISTRY.read().unwrap();
    let known = all
        .names
        .get(id)
        .filter(|language| !language.name.is_empty());
    let Some(language) = known.filter(|_| id != PLAIN) else {
        return name.into();
    };
    let Some(first) = language.extensions.first() else {
        let names = &language.filenames;
        let fits = names.is_empty() || names.iter().any(|own| own == name);
        return if fits { name } else { &names[0] }.into();
    };
    let ending = Path::new(name)
        .extension()
        .and_then(|ending| ending.to_str());
    let Some(ending) = ending.map(|ending| format!(".{ending}")) else {
        return format!("{name}{first}");
    };
    if language.extensions.contains(&ending) {
        return name.into();
    }
    format!("{}{first}", &name[..name.len() - ending.len()])
}

/// Every language with a name, in alphabetical order.
pub fn list() -> Vec<Named> {
    REGISTRY.read().unwrap().list()
}

/// Take the languages of the extensions of a window. The result says whether
/// files may have another language now.
pub fn contribute(window: u64, languages: Vec<Language>) -> bool {
    let mut all = REGISTRY.write().unwrap();
    let old = all.contributed.get(&window).map_or(&[][..], |list| list);
    if *old == languages {
        return false;
    }
    if languages.is_empty() {
        all.contributed.remove(&window);
    } else {
        all.contributed.insert(window, languages);
    }
    all.build();
    true
}

/// Take `files.associations` of the user, and with those of a workspace.
pub fn associate(
    window: u64,
    roots: Vec<PathBuf>,
    user: Map<String, Value>,
    merged: Map<String, Value>,
) -> bool {
    let mut all = REGISTRY.write().unwrap();
    let mut changed = all.user.read(user);
    let own = all.windows.entry(window).or_default();
    if own.0 != roots {
        own.0 = roots;
        changed = true;
    }
    changed | own.1.read(merged)
}

/// Forget a window that has closed.
pub fn forget(window: u64) {
    contribute(window, vec![]);
    REGISTRY.write().unwrap().windows.remove(&window);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_name(all: &Registry, path: &str) -> &'static str {
        all.by_name(Path::new(path)).unwrap_or(PLAIN)
    }

    #[test]
    fn files_have_the_languages_of_code_oss() {
        let all = Registry::new();
        for (path, id) in [
            ("app.css", "css"),
            ("_base.scss", "scss"),
            ("theme.LESS", "less"),
            ("a.h", "cpp"),
            ("Makefile", "makefile"),
            ("GNUmakefile", "makefile"),
            ("Dockerfile", "dockerfile"),
            ("Dockerfile.dev", "dockerfile"),
            ("docker-compose.dev.yml", "dockercompose"),
            ("compose.yaml", "dockercompose"),
            (".env.local", "dotenv"),
            (".gitignore", "ignore"),
            (".gitattributes", "properties"),
            ("a/.git/config", "properties"),
            ("config", PLAIN),
            ("COMMIT_EDITMSG", "git-commit"),
            ("Gemfile", "ruby"),
            ("Jenkinsfile.release", "groovy"),
            ("tsconfig.json", "jsonc"),
            ("tsconfig.build.json", "jsonc"),
            ("package.json", "json"),
            ("a/snippets/rust.json", "json"),
            ("User/snippets/rust.json", "snippets"),
            ("Cargo.toml", "toml"),
            ("notes.txt", PLAIN),
            ("no-ending", PLAIN),
            (".bashrc", "shellscript"),
            ("view.cshtml", "razor"),
        ] {
            assert_eq!(by_name(&all, path), id, "{path}");
        }
    }

    #[test]
    fn a_first_line_helps_only_files_whose_name_says_nothing() {
        let all = Registry::new();
        for (text, id) in [
            ("#!/usr/bin/env python3\nprint()", Some("python")),
            ("\u{feff}#!/bin/bash", Some("shellscript")),
            ("#!/usr/bin/env node\r\n", Some("javascript")),
            ("#!/usr/bin/env -S deno run", Some("typescript")),
            ("<?xml version=\"1.0\"?>", Some("xml")),
            ("#cloud-config", Some("yaml")),
            ("#!/usr/bin/make -f", Some("makefile")),
            ("hello\n#!/bin/bash", None),
            ("", None),
        ] {
            assert_eq!(all.by_line(text), id, "{text}");
        }
        assert_eq!(detect(Path::new("run"), "#!/bin/sh"), "shellscript");
        assert_eq!(detect(Path::new("run.txt"), "#!/bin/sh"), PLAIN);
        assert_eq!(detect(Path::new("run.py"), "#!/bin/sh"), "python");
    }

    #[test]
    fn settings_come_before_extensions_and_those_before_own_languages() {
        let mut all = Registry::new();
        let extra = Language {
            id: "arduino".into(),
            aliases: Some(vec!["Arduino".into()]),
            extensions: vec![".ino".into(), ".h".into()],
            first_line: Some("//arduino".into()),
            ..Default::default()
        };
        all.contributed.insert(1, vec![extra]);
        all.build();
        assert_eq!(by_name(&all, "a.h"), "arduino");
        assert_eq!(all.by_line("//arduino"), Some("arduino"));
        let map = |value: Value| value.as_object().unwrap().clone();
        let rules =
            map(serde_json::json!({"*.h":"c", "*.test.h":"objective-c", "**/old/*.h":"cpp"}));
        assert!(all.user.read(rules.clone()));
        assert!(!all.user.read(rules));
        for (path, id) in [
            ("a.h", "c"),
            ("a.test.h", "objective-c"),
            ("x/old/a.h", "cpp"),
            ("a.ino", "arduino"),
        ] {
            assert_eq!(by_name(&all, path), id, "{path}");
        }
        let own = all.windows.entry(1).or_default();
        own.0 = vec!["/work".into()];
        own.1.read(map(serde_json::json!({"*.h":"objective-cpp"})));
        assert_eq!(by_name(&all, "/work/a.h"), "objective-cpp");
        assert_eq!(by_name(&all, "/other/a.h"), "c");
    }

    #[test]
    fn new_files_get_the_usual_ending_of_their_language() {
        for (name, id, suggested) in [
            ("notes", PLAIN, "notes"),
            ("main", "rust", "main.rs"),
            ("index.mts", "typescript", "index.mts"),
            ("index.txt", "typescript", "index.ts"),
            ("data", "json", "data.json"),
            ("data", "jsonc", "data.jsonc"),
            ("report", "xml", "report.xml"),
            ("query", "sql", "query.sql"),
            ("message", "git-commit", "COMMIT_EDITMSG"),
            ("a", "unknown", "a"),
        ] {
            assert_eq!(suggest(name, id), suggested, "{name} {id}");
        }
    }

    #[test]
    fn languages_are_listed_by_name() {
        let list = Registry::new().list();
        let find = |id: &str| list.iter().find(|language| language.id == id);
        for (id, name) in [
            (PLAIN, "Plain Text"),
            ("cpp", "C++"),
            ("jsonc", "JSON with Comments"),
            ("javascriptreact", "JavaScript JSX"),
            ("shellscript", "Shell Script"),
            ("sql", "MS SQL"),
            ("ignore", "Ignore"),
        ] {
            assert_eq!(find(id).unwrap().name, name);
        }
        // Parts of other languages have no name.
        assert!(find("jsx-tags").is_none() && find("markdown-math").is_none());
        assert!(list.is_sorted_by_key(|language| language.name.to_lowercase()));
        assert_eq!(title("cuda-cpp"), "CUDA C++");
        assert_eq!(title("unknown"), "unknown");
    }
}
