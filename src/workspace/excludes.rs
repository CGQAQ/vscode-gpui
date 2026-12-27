//! Compile workspace-relative exclusion expressions once per settings change.
//! User, workspace and folder values merge by glob key, including false values.
use super::{Project, operations};
use crate::glob::{Glob, Globs, is_closed, split};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) const VCS: [&str; 4] = [".git", ".hg", ".svn", ".jj"];

#[derive(PartialEq)]
struct Config {
    files: Map<String, Value>,
    search: Map<String, Value>,
    explorer_ignore: bool,
    search_ignore: bool,
    parent_ignore: bool,
    global_ignore: bool,
}

impl Config {
    fn merged<'a>(layers: impl IntoIterator<Item = &'a Value>) -> Self {
        let mut files = Map::new();
        for name in VCS.into_iter().chain([".DS_Store", "Thumbs.db"]) {
            files.insert(format!("**/{name}"), Value::Bool(true));
        }
        let mut search = Map::new();
        // Keep the native generated-directory defaults, but allow each to be
        // overridden just like the built-in VS Code patterns.
        for name in [
            "node_modules",
            "bower_components",
            "*.code-search",
            "target",
            ".venv",
            "__pycache__",
        ] {
            search.insert(format!("**/{name}"), Value::Bool(true));
        }
        let mut explorer_ignore = false;
        let mut search_ignore = true;
        let mut parent_ignore = false;
        let mut global_ignore = false;
        for layer in layers {
            for (key, map) in [
                ("files.exclude", &mut files),
                ("search.exclude", &mut search),
            ] {
                if let Some(rules) = layer.get(key).and_then(Value::as_object) {
                    map.extend(rules.clone());
                }
            }
            for (key, dest) in [
                ("explorer.excludeGitIgnore", &mut explorer_ignore),
                ("search.useIgnoreFiles", &mut search_ignore),
                ("search.useParentIgnoreFiles", &mut parent_ignore),
                ("search.useGlobalIgnoreFiles", &mut global_ignore),
            ] {
                if let Some(value) = layer.get(key).and_then(Value::as_bool) {
                    *dest = value;
                }
            }
        }
        Self {
            files,
            search,
            explorer_ignore,
            search_ignore,
            parent_ignore,
            global_ignore,
        }
    }
}

/// Paths that a setting such as `explorer.autoRevealExclude` names.
pub struct PathGlobs(Rules);

impl PathGlobs {
    pub fn new(settings: &Map<String, Value>) -> Self {
        Self(Rules::new(settings))
    }

    /// Whether the path or a folder above it matches.
    pub fn matches(&self, root: &Path, path: &Path) -> bool {
        self.0.excluded_with_parents(root, path)
    }
}

#[derive(Clone)]
pub struct Excludes {
    /// Folders with settings of their own.
    folders: Arc<HashMap<PathBuf, Arc<Folder>>>,
    others: Arc<Folder>,
}

impl Default for Excludes {
    fn default() -> Self {
        static DEFAULTS: std::sync::LazyLock<Arc<Folder>> =
            std::sync::LazyLock::new(|| Arc::new(Folder::new(Config::merged([]))));
        Self {
            folders: Default::default(),
            others: DEFAULTS.clone(),
        }
    }
}

impl Excludes {
    pub(crate) fn defaults(search: bool) -> Value {
        let defaults = Config::merged(std::iter::empty());
        Value::Object(if search {
            defaults.search
        } else {
            defaults.files
        })
    }

    pub(crate) fn valid_pattern(input: &str) -> bool {
        let key = input.trim_end_matches('/');
        let name = if let Some(exception) = key.strip_prefix('!') {
            exception.trim().trim_start_matches("./")
        } else {
            let name = key.strip_prefix("./").unwrap_or(key);
            name.strip_suffix("/**").unwrap_or(name)
        };
        !name.split('/').any(|p| p == "..") && is_closed(name) && pattern(name).is_some()
    }

    /// Keep one immutable snapshot for in-flight walks. Unrelated preferences
    /// must not discard a live search or reopen a cancelled Search Editor.
    pub fn update(
        &mut self,
        project: &Project,
        common: &[&Value],
        folders: &[(PathBuf, Value)],
    ) -> bool {
        let mut next = HashMap::new();
        let config = Config::merged(common.iter().copied());
        let changed = config != self.others.config;
        if changed {
            self.others = Arc::new(Folder::new(config));
        }
        for root in &project.folders {
            let folder = folders
                .iter()
                .find(|(path, _)| *path == root.path)
                .map(|(_, value)| value);
            let config = Config::merged(common.iter().copied().chain(folder));
            if config == self.others.config {
                continue;
            }
            let compiled = self
                .folders
                .get(&root.path)
                .filter(|old| old.config == config)
                .or_else(|| {
                    next.values()
                        .find(|old: &&Arc<Folder>| old.config == config)
                })
                .cloned()
                .unwrap_or_else(|| Arc::new(Folder::new(config)));
            next.insert(root.path.clone(), compiled);
        }
        if !changed
            && self.folders.len() == next.len()
            && next.iter().all(|(path, value)| {
                self.folders
                    .get(path)
                    .is_some_and(|old| Arc::ptr_eq(old, value))
            })
        {
            return false;
        }
        self.folders = Arc::new(next);
        true
    }

    /// Whether a search leaves out the path or a folder above it.
    pub fn hides(&self, root: &Path, path: &Path) -> bool {
        self.folder(root).search.excluded_with_parents(root, path)
    }

    /// Whether `files.exclude` names the path or a folder above it.
    pub fn excluded(&self, root: &Path, path: &Path) -> bool {
        self.folder(root).explorer.excluded_with_parents(root, path)
    }

    /// Whether Explorer has a row for it, if its folder is open.
    pub fn shows(&self, root: &Path, path: &Path, is_dir: bool) -> bool {
        let parent = path.parent().unwrap_or(root);
        self.folder(root).explorer(root, parent)(path, is_dir)
    }

    pub fn same_snapshot(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.folders, &other.folders) && Arc::ptr_eq(&self.others, &other.others)
    }

    pub(super) fn folder(&self, root: &Path) -> &Arc<Folder> {
        self.folders.get(root).unwrap_or(&self.others)
    }
}

pub(super) struct Folder {
    config: Config,
    explorer: Rules,
    pub search: Rules,
}

impl Folder {
    fn new(config: Config) -> Self {
        let mut combined = config.files.clone();
        combined.extend(config.search.clone());
        Self {
            explorer: Rules::new(&config.files),
            search: Rules::new(&combined),
            config,
        }
    }

    pub fn configure_walk(&self, walker: &mut ignore::WalkBuilder, visit: super::Visit) {
        let filtered = match visit {
            super::Visit::Search => self.config.search_ignore,
            super::Visit::Names => self.config.explorer_ignore,
            super::Visit::Everything => false,
        };
        walker
            .standard_filters(filtered)
            .hidden(false)
            .parents(filtered && self.config.parent_ignore)
            .git_global(filtered && self.config.global_ignore)
            .require_git(false);
        if filtered {
            walker.add_custom_ignore_filename(".rgignore");
        }
    }

    pub fn explorer<'a>(
        &'a self,
        root: &'a Path,
        parent: &Path,
    ) -> impl Fn(&Path, bool) -> bool + 'a {
        let ignores = if self.config.explorer_ignore {
            parent
                .ancestors()
                .take_while(|path| path.starts_with(root))
                .filter_map(|dir| read_ignore(root, dir))
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        let hidden_parent = self.explorer.excluded_with_parents(root, parent);
        move |path, is_dir| {
            let rel = path.strip_prefix(root).expect("Explorer child within root");
            if self.explorer.excepted(rel) || (is_dir && self.explorer.can_descend(rel)) {
                return true;
            }
            !hidden_parent
                && !self.explorer.excluded(root, path)
                && !ignores
                    .iter()
                    .map(|rules| rules.matched_path_or_any_parents(path, is_dir))
                    .find(|decision| !decision.is_none())
                    .is_some_and(|decision| decision.is_ignore())
        }
    }
}

fn read_ignore(root: &Path, dir: &Path) -> Option<Gitignore> {
    let mut text = String::new();
    // A linked or special .gitignore must not make the UI read arbitrary
    // content or block on a pipe.
    operations::open_config(root, &dir.join(".gitignore"))
        .ok()?
        .take(128 * 1024 + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() > 128 * 1024 {
        return None;
    }
    let mut rules = GitignoreBuilder::new(dir);
    for line in text.lines() {
        let _ = rules.add_line(None, line);
    }
    rules.build().ok()
}

pub(super) struct Rules {
    excluded: Globs,
    when: Vec<Option<String>>,
    exceptions: Globs,
    parents: Globs,
    skipped: Vec<&'static str>,
}

const IGNORE_CASE: bool = cfg!(any(windows, target_os = "macos"));

fn pattern(raw: &str) -> Option<Glob> {
    if raw.is_empty() || raw.len() > 4096 || Path::new(raw).has_root() {
        return None;
    }
    Some(Glob::new(raw, IGNORE_CASE)).filter(Glob::is_valid)
}

/// The folders above everything that an exception can name.
fn parents(name: &str) -> Vec<String> {
    let mut parents: Vec<String> = vec![];
    let parts = split(name, '/');
    for (ix, part) in parts.iter().enumerate() {
        // A group of choices can go on for any number of folders.
        let is_deep = part.contains('/') || part.contains("**") && part.contains('{');
        let part = if is_deep { "**" } else { part };
        let above = parents.last().map(|above| format!("{above}/{part}"));
        if part == "**" || ix + 1 < parts.len() {
            parents.push(above.unwrap_or_else(|| part.to_owned()));
        }
        if part == "**" {
            break;
        }
    }
    parents
}

impl Rules {
    fn new(settings: &Map<String, Value>) -> Self {
        let mut excluded = vec![];
        let mut exceptions = vec![];
        let mut above = vec![];
        let mut when = vec![];
        let mut skipped = VCS.to_vec();
        for (key, value) in settings {
            let key = key.trim().trim_end_matches('/');
            if let Some(exception) = key.strip_prefix('!') {
                let name = exception.trim().trim_start_matches("./");
                if value != true || name.len() > 4096 {
                    continue;
                }
                let Some(glob) = pattern(name) else { continue };
                exceptions.push(glob);
                skipped.retain(|folder| {
                    !name
                        .split(['/', '{', '}', ','])
                        .any(|part| part.eq_ignore_ascii_case(folder))
                });
                // A leading path to a re-included child must remain expandable.
                above.extend(parents(name).iter().filter_map(|name| pattern(name)));
                continue;
            }
            let key = key.strip_prefix("./").unwrap_or(key);
            let Some(glob) = pattern(key) else {
                continue;
            };
            let clause = match value {
                Value::Bool(true) => None,
                Value::Object(map) if let Some(Value::String(condition)) = map.get("when") => {
                    Some(condition.clone())
                }
                _ => continue,
            };
            excluded.push(glob);
            when.push(clause);
        }
        Self {
            excluded: Globs::new(excluded, IGNORE_CASE),
            exceptions: Globs::new(exceptions, IGNORE_CASE),
            parents: Globs::new(above, IGNORE_CASE),
            when,
            skipped,
        }
    }

    pub fn has_exceptions(&self) -> bool {
        !self.exceptions.is_empty()
    }

    fn protected(&self, rel: &Path) -> bool {
        rel.iter().any(|part| {
            self.skipped
                .iter()
                .any(|name| part.eq_ignore_ascii_case(name))
        })
    }

    pub fn excepted(&self, rel: &Path) -> bool {
        self.has_exceptions()
            && !self.protected(rel)
            && (rel.ancestors())
                .filter(|part| !part.as_os_str().is_empty())
                .any(|part| self.exceptions.is_match(&part.to_string_lossy()))
    }

    pub fn can_descend(&self, rel: &Path) -> bool {
        !self.parents.is_empty()
            && !self.protected(rel)
            && self.parents.is_match(&rel.to_string_lossy())
    }

    pub fn excluded_with_parents(&self, root: &Path, path: &Path) -> bool {
        path.ancestors()
            .take_while(|p| *p != root)
            .any(|p| self.excluded(root, p))
    }

    pub fn excluded(&self, root: &Path, path: &Path) -> bool {
        let Ok(rel) = path.strip_prefix(root) else {
            return true;
        };
        self.excluded.matches(&rel.to_string_lossy()).any(|index| {
            let Some(template) = &self.when[index] else {
                return true;
            };
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                return false;
            };
            let sibling = template.replacen("$(basename)", stem, 1);
            // Settings describe a sibling name, never a relative path.
            !sibling.contains(['/', '\\', ':', '\0'])
                && !matches!(sibling.as_str(), "" | "." | "..")
                && path.with_file_name(sibling).symlink_metadata().is_ok()
        })
    }
}

#[cfg(test)]
mod tests;
