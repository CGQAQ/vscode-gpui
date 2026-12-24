//! Compile the filter once per snapshot. Matching a file or message never
//! mutates the diagnostic collection used for squiggles and code actions.
use crate::{
    host::Problem,
    workbench::texts::same_file,
    workspace::{Project, search::split_patterns},
};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::LazyLock,
};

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

    /// The texts are what the problem says, without its path.
    fn matches(&self, path: &str, relative: Option<&str>, texts: &[String]) -> bool {
        self.text
            .iter()
            .any(|term| path.contains(term) || texts.iter().any(|text| text.contains(term)))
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
        let mut texts = vec![problem.message.to_lowercase(), source];
        texts.extend(problem.code.iter().map(|code| code.value.to_lowercase()));
        if self.exclude.matches(&path, relative.as_deref(), &texts) {
            return false;
        }
        if self.include.text.is_empty() && self.include.patterns.is_empty() {
            return true;
        }
        // A place that belongs to a problem also finds it, but never hides it.
        for place in &problem.related {
            texts.push(place.message.to_lowercase());
            let name = place.path.file_name().unwrap_or_default();
            texts.push(name.to_string_lossy().to_lowercase());
        }
        (self.include).matches(&path, relative.as_deref(), &texts)
    }

    /// Finds the texts to show in bold.
    fn marks(&self) -> Option<Regex> {
        let terms: Vec<_> = (self.include.text.iter())
            .map(|term| regex::escape(term))
            .collect();
        (!terms.is_empty())
            .then(|| Regex::new(&format!("(?i){}", terms.join("|"))).ok())
            .flatten()
    }
}

/// What a problem says and where. Reports of the same problem for a newer
/// text, or by two providers, have the same number.
pub(super) fn id(problem: &Problem) -> u64 {
    let mut hasher = DefaultHasher::new();
    let place = (
        &problem.path,
        problem.line,
        problem.character,
        problem.end_line,
        problem.end_character,
    );
    let says = (
        &problem.severity,
        &problem.source,
        &problem.code,
        &problem.message,
    );
    (place, says).hash(&mut hasher);
    hasher.finish()
}

/// The place of a severity in the lists: errors come first.
pub(in crate::workbench) fn level(problem: &Problem) -> usize {
    match problem.severity.as_str() {
        "error" => 0,
        "warn" => 1,
        _ => 2,
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Filter {
    pub text: String,
    pub hidden: [bool; 3],
    pub active_only: bool,
    /// Leave out what `files.exclude` hides in the Explorer.
    pub skip_excluded: bool,
}

#[derive(Default)]
pub(in crate::workbench) struct Rows {
    /// What shows, in order.
    pub indices: Vec<usize>,
    /// How many have each severity, also the ones that are switched off.
    pub counts: [usize; 3],
    /// The same without any filter.
    pub all: [usize; 3],
    /// The number of each problem, also of the ones that do not show.
    pub ids: Vec<u64>,
    pub marks: Option<Regex>,
}

impl Rows {
    pub fn total(&self) -> usize {
        self.all.iter().sum()
    }
}

impl Filter {
    pub fn enabled(&self) -> bool {
        self.active_only
            || self.skip_excluded
            || self.hidden.contains(&true)
            || !self.text.trim().is_empty()
    }

    pub fn rows(
        &self,
        items: &[Problem],
        project: &Project,
        active: Option<&Path>,
        excluded: impl Fn(&Path) -> bool,
    ) -> Rows {
        let filter = (!self.text.trim().is_empty()).then(|| Query::parse(&self.text));
        let mut rows = Rows {
            ids: items.iter().map(id).collect(),
            marks: filter.as_ref().and_then(Query::marks),
            ..Default::default()
        };
        let mut seen = HashSet::new();
        let mut skipped: HashMap<&Path, bool> = HashMap::new();
        for (index, problem) in items.iter().enumerate() {
            // Mistakes in the playground are there to practice.
            if !seen.insert(rows.ids[index])
                || crate::workbench::playground::is_piece(&problem.path)
            {
                continue;
            }
            let path = problem.path.as_path();
            rows.all[level(problem)] += 1;
            if self.active_only && !active.is_some_and(|active| same_file(path, active))
                || self.skip_excluded && *skipped.entry(path).or_insert_with(|| excluded(path))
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
            path: root.join(name),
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
            filter.rows(&items, &project, None, |_| false).indices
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
        let rows = |filter: &Filter, active| filter.rows(&items, &project, active, |_| false);
        let active = rows(&filter, Some(items[1].path.as_path()));
        assert_eq!(active.indices, [4]);
        assert_eq!(active.counts, [1, 0, 1]);
        assert!(rows(&filter, None).indices.is_empty());
        filter.active_only = false;
        let workspace = rows(&filter, None);
        assert_eq!(workspace.indices, [3, 4, 2]);
        assert_eq!(workspace.counts, [2, 1, 2]);
        assert_eq!(active.all, [2, 1, 2]);
        assert_eq!(items.len(), 5);
    }

    #[test]
    fn codes_and_related_places_find_a_problem() {
        let root = Path::new("project");
        let project = Project::single(root.to_owned());
        let mut items = sample(root);
        items[0].code = Some(crate::host::ProblemCode {
            value: "E0308".into(),
            target: None,
        });
        items[3].related.push(crate::host::RelatedPlace {
            path: root.join("lib/shape.rs"),
            message: "First seen here".into(),
            ..Default::default()
        });
        let found = |text: &str| {
            let filter = Filter {
                text: text.into(),
                ..Default::default()
            };
            filter.rows(&items, &project, None, |_| false)
        };
        assert_eq!(found("e0308").indices, [0]);
        assert_eq!(found("first seen").indices, [3]);
        assert_eq!(found("Shape").indices, [3]);
        // Only what the problem itself says can hide it.
        assert_eq!(found("!shape").indices.len(), 5);
        let marks = found("import, *.md, IS").marks.unwrap();
        let bold: Vec<_> = (marks.find_iter("Unused import of this"))
            .map(|found| found.as_str())
            .collect();
        assert_eq!(bold, ["import", "is"]);
        assert!(found("*.rs").marks.is_none());
    }

    #[test]
    fn a_problem_that_is_reported_twice_shows_once() {
        let root = Path::new("project");
        let project = Project::single(root.to_owned());
        let mut items = sample(root);
        let mut again = items[1].clone();
        again.model_version_id = Some(7);
        again.owner = "task".into();
        items.push(again);
        let rows = |filter: &Filter| {
            let hidden = |path: &Path| path.starts_with("project/other");
            filter.rows(&items, &project, None, hidden)
        };
        let shown = rows(&Filter::default());
        assert_eq!(shown.indices.len(), 5);
        assert_eq!(shown.total(), 5);
        let filter = Filter {
            skip_excluded: true,
            ..Default::default()
        };
        assert!(filter.enabled());
        assert_eq!(rows(&filter).indices, [0, 2]);
        assert_eq!(rows(&filter).total(), 5);
    }
}
