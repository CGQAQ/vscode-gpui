//! Compile the filter once per snapshot. Matching a file or message never
//! mutates the diagnostic collection used for squiggles and code actions.
use crate::{
    host::Problem,
    workspace::{Project, search::split_patterns},
};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use regex::Regex;
use std::{path::Path, sync::LazyLock};

#[derive(Default)]
struct Terms {
    sources: Vec<String>,
    text: Vec<String>,
    patterns: Vec<(bool, Gitignore)>,
}

impl Terms {
    fn push(&mut self, term: &str) {
        if term.starts_with('.') || term.contains(['*', '?', '[', '{']) {
            let mut builder = GitignoreBuilder::new("");
            builder.allow_unclosed_class(false);
            let pattern = if term.starts_with('.') && !term.starts_with("./") {
                format!("*{term}")
            } else if let Some(relative) = term.strip_prefix("./") {
                format!("/{relative}")
            } else {
                format!("**/{term}")
            };
            if builder.add_line(None, &pattern).is_ok()
                && let Ok(globs) = builder.build()
            {
                self.patterns.push((term.starts_with("./"), globs));
                return;
            }
        }
        self.text.push(term.to_owned());
    }

    fn matches(&self, path: &str, relative: Option<&str>, message: &str, source: &str) -> bool {
        self.text
            .iter()
            .any(|term| path.contains(term) || message.contains(term) || source.contains(term))
            || self.patterns.iter().any(|(anchored, matcher)| {
                let Some(candidate) = (if *anchored { relative } else { Some(path) }) else {
                    return false;
                };
                Path::new(candidate)
                    .ancestors()
                    .any(|ancestor| matcher.matched(ancestor, false).is_ignore())
            })
    }
}

#[derive(Default)]
struct Query {
    include: Terms,
    exclude: Terms,
}

impl Query {
    fn parse(filter: &str) -> Self {
        static SOURCE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"(!?)@source:("[^"]*"|[^\s,]+)"#).unwrap());
        let mut query = Self::default();
        let lower = filter.to_lowercase();
        let rest = SOURCE.replace_all(&lower, |capture: &regex::Captures<'_>| {
            let terms = if &capture[1] == "!" {
                &mut query.exclude
            } else {
                &mut query.include
            };
            terms.sources.push(capture[2].trim_matches('"').to_owned());
            ""
        });
        for pattern in split_patterns(&rest) {
            if let Some(negated) = pattern.strip_prefix('!') {
                if !negated.trim().is_empty() {
                    query.exclude.push(negated.trim());
                }
            } else {
                query.include.push(pattern);
            }
        }
        query
    }

    fn matches(&self, problem: &Problem, project: &Project) -> bool {
        let source = problem.source.as_deref().unwrap_or_default().to_lowercase();
        if self.exclude.sources.contains(&source)
            || (!self.include.sources.is_empty() && !self.include.sources.contains(&source))
        {
            return false;
        }
        let normalize = |path: &Path| path.to_string_lossy().replace('\\', "/").to_lowercase();
        let path = normalize(&project.relative(&problem.path));
        // Display paths include the folder name in multi-root workspaces.
        // A ./ glob always starts inside the resource's deepest owning folder.
        let relative = project
            .folder(&problem.path)
            .and_then(|folder| problem.path.strip_prefix(&folder.path).ok())
            .map(normalize);
        let message = problem.message.to_lowercase();
        let matches = |terms: &Terms| terms.matches(&path, relative.as_deref(), &message, &source);
        !matches(&self.exclude)
            && ((self.include.text.is_empty() && self.include.patterns.is_empty())
                || matches(&self.include))
    }
}

fn level(problem: &Problem) -> usize {
    match problem.severity.as_str() {
        "error" => 0,
        "warn" => 1,
        _ => 2,
    }
}

#[derive(Default)]
pub(in crate::workbench) struct Filter {
    pub text: String,
    pub hidden: [bool; 3],
    pub active_only: bool,
}

#[derive(Default)]
pub(in crate::workbench) struct Rows {
    pub indices: Vec<usize>,
    pub counts: [usize; 3],
}

impl Filter {
    pub fn enabled(&self) -> bool {
        self.active_only || self.hidden.contains(&true) || !self.text.trim().is_empty()
    }

    pub fn rows(&self, items: &[Problem], project: &Project, active: Option<&Path>) -> Rows {
        let filter = (!self.text.trim().is_empty()).then(|| Query::parse(&self.text));
        let mut rows = Rows::default();
        for (index, problem) in items.iter().enumerate() {
            if self.active_only && Some(problem.path.as_path()) != active
                || filter
                    .as_ref()
                    .is_some_and(|q| !q.matches(problem, project))
            {
                continue;
            }
            let bucket = level(problem);
            rows.counts[bucket] += 1;
            if !self.hidden[bucket] {
                rows.indices.push(index);
            }
        }
        rows.indices.sort_by_key(|&i| {
            let p = &items[i];
            (
                level(p),
                &p.path,
                p.line,
                p.character,
                p.end_line,
                p.end_character,
            )
        });
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(root: &Path) -> Vec<Problem> {
        [
            (
                "src/main.rs",
                "error",
                Some("Rust Analyzer"),
                "unexpected type",
            ),
            ("other/test.rs", "error", Some("rustc"), "unexpected import"),
            ("src/main.rs", "info", Some("rustc"), "helpful advice"),
            ("other/notes.txt", "warn", None, "unused import"),
            ("other/test.rs", "hint", Some("rustc"), "remove this"),
        ]
        .into_iter()
        .map(|(name, severity, source, message)| Problem {
            tags: Vec::new(),
            path: root.join(name),
            model_version_id: None,
            line: 0,
            character: 0,
            end_line: 0,
            end_character: 1,
            severity: severity.into(),
            source: source.map(String::from),
            message: message.into(),
            ..Default::default()
        })
        .collect()
    }

    #[test]
    fn filters_combine_paths_source_negation_globs_and_messages() {
        let root = Path::new("project");
        let project = Project::single(root.to_owned());
        let items = sample(root);
        let filtered = |term: &str| {
            let filter = Filter {
                text: term.into(),
                ..Default::default()
            };
            filter.rows(&items, &project, None).indices
        };
        assert_eq!(filtered("unexpected"), [1, 0]);
        assert_eq!(filtered("!*.rs"), [3]);
        assert_eq!(filtered("*.{txt,rs}, !src/**"), [1, 3, 4]);
        assert_eq!(filtered("Rust Analyzer"), [0]);
        assert_eq!(filtered(r#"@source:"RUST analyzer" .rs"#), [0]);
        assert_eq!(filtered("!@source:rustc"), [0, 3]);
        assert_eq!(filtered("@source:rustc !other"), [2]);
        assert_eq!(filtered("import, !unused"), [1]);
        assert!(filtered("@source:rustc !@source:RUSTC").is_empty());
        assert!(filtered("[").is_empty());
    }

    #[test]
    fn anchored_patterns_start_inside_each_owning_workspace_folder() {
        let mut project = Project::single("api".into());
        project
            .folders
            .extend(Project::single("api/client".into()).folders);
        let item = |root: &str| sample(Path::new(root)).remove(0);
        let api = item("api");
        let client = item("api/client");
        let nested = item("api/not_a_root");
        let outside = item("outside");
        let include = Query::parse("./src/**");
        let exclude = Query::parse("!./src/**");
        for problem in [&api, &client] {
            assert!(include.matches(problem, &project));
            assert!(!exclude.matches(problem, &project));
        }
        for problem in [&nested, &outside] {
            assert!(!include.matches(problem, &project));
            assert!(exclude.matches(problem, &project));
        }
        assert!(Query::parse("client/src").matches(&client, &project));
        assert!(!Query::parse("./client/src/**").matches(&client, &project));
    }

    #[test]
    fn counts_include_hidden_severities_but_never_another_file() {
        let root = Path::new("project");
        let project = Project::single(root.to_owned());
        let items = sample(root);
        let mut filter = Filter {
            active_only: true,
            hidden: [true, false, false],
            ..Default::default()
        };
        let active = filter.rows(&items, &project, Some(&items[1].path));
        assert_eq!(active.indices, [4]);
        assert_eq!(active.counts, [1, 0, 1]);
        assert!(filter.rows(&items, &project, None).indices.is_empty());
        filter.active_only = false;
        let workspace = filter.rows(&items, &project, None);
        assert_eq!(workspace.indices, [3, 4, 2]);
        assert_eq!(workspace.counts, [2, 1, 2]);
        assert_eq!(items.len(), 5);
    }
}
