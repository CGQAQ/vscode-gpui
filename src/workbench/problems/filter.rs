//! Which problems show, as in `markersFilterOptions.ts` and
//! `markersTreeViewer.ts` of Code - OSS. The filter is read once for each
//! list. It never changes what editors underline.
use crate::{
    host::{Problem, RelatedPlace},
    workbench::{
        completions::score::{Scorer, Word},
        quick_access::fuzzy::Marks,
        quick_input::matching,
        texts::same_file,
    },
    workspace::{Project, search::split_patterns, tree::plain_key},
};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use regex::Regex;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::LazyLock,
};

/// What was typed, as one text that names and messages can have.
pub(in crate::workbench) struct Text {
    message: matching::Query,
    name: Word,
    /// Its tables are large, so that all names share them.
    scorer: RefCell<Scorer>,
    /// Hides what it finds.
    pub(in crate::workbench) negated: bool,
}

impl Text {
    pub(in crate::workbench) fn new(filter: &str) -> Option<Self> {
        let text = filter.trim_start_matches('!').trim();
        (!text.is_empty()).then(|| Self {
            message: matching::Query::new(text),
            name: Word::new(text),
            scorer: RefCell::new(Scorer::new(true, false)),
            negated: filter.starts_with('!'),
        })
    }

    /// Where a line of a message has the text.
    pub fn in_message(&self, line: &str) -> Marks {
        self.message.marks(line).unwrap_or_default()
    }

    /// Where a file, a source or a code has the letters.
    pub fn in_name(&self, name: &str) -> Marks {
        let score = (self.scorer.borrow_mut()).score(&self.name, 0, &Word::new(name));
        let places = score.map(|score| score.places).unwrap_or_default();
        let mut letters = name.char_indices().enumerate();
        let mut marks: Marks = vec![];
        for place in places {
            let Some((_, (at, c))) = letters.find(|(index, _)| *index == place) else {
                break;
            };
            match marks.last_mut() {
                Some(last) if last.end == at => last.end += c.len_utf8(),
                _ => marks.push(at..at + c.len_utf8()),
            }
        }
        marks
    }

    fn matches(&self, problem: &Problem, table: bool) -> bool {
        let named = |name: Option<&str>| name.is_some_and(|name| !self.in_name(name).is_empty());
        let says = |line: &str| !self.in_message(line).is_empty();
        named(problem.source.as_deref())
            || named(problem.code.as_ref().map(|code| code.value.as_str()))
            || match table {
                true => says(&problem.message),
                false => problem.message.lines().any(says),
            }
    }
}

/// The names of files and folders that a filter has.
#[derive(Default)]
struct Files {
    any: GlobSet,
    /// Those with `./` begin in the folder of the workspace.
    here: GlobSet,
}

impl Files {
    fn new<'a>(patterns: impl Iterator<Item = &'a str>) -> Self {
        let mut any = GlobSetBuilder::new();
        let mut here = GlobSetBuilder::new();
        for pattern in patterns {
            let (set, pattern) = match pattern.strip_prefix("./") {
                Some(rest) => (&mut here, rest.to_owned()),
                None if pattern.starts_with('.') => (&mut any, format!("**/*{pattern}")),
                None => (&mut any, format!("**/{pattern}")),
            };
            for pattern in [format!("{pattern}/**"), pattern] {
                let glob = GlobBuilder::new(&pattern)
                    .literal_separator(true)
                    .backslash_escape(false)
                    .build();
                if let Ok(glob) = glob {
                    set.add(glob);
                }
            }
        }
        let build = |set: GlobSetBuilder| set.build().unwrap_or_default();
        Self {
            any: build(any),
            here: build(here),
        }
    }

    fn has(&self, path: &Path, project: &Project) -> bool {
        let inside = || {
            let folder = project.folder(path)?;
            path.strip_prefix(&folder.path).ok()
        };
        self.any.is_match(path)
            || !self.here.is_empty() && inside().is_some_and(|path| self.here.is_match(path))
    }
}

struct Query {
    sources: Vec<String>,
    other_sources: Vec<String>,
    files: Files,
    other_files: Files,
    text: Option<Text>,
}

impl Query {
    fn parse(filter: &str) -> Self {
        static SOURCE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"(?i)(!?)@source:("[^"]*"|[^\s,]+)\s*"#).unwrap());
        let (mut sources, mut other_sources) = (vec![], vec![]);
        let mut rest = filter.trim().to_owned();
        while let Some(found) = SOURCE.captures(&rest) {
            let name = &found[2];
            let quoted = name
                .strip_prefix('"')
                .and_then(|name| name.strip_suffix('"'));
            let list = match &found[1] {
                "!" => &mut other_sources,
                _ => &mut sources,
            };
            list.push(quoted.unwrap_or(name).to_lowercase());
            let place = found.get(0).map(|all| all.range()).unwrap_or_default();
            rest.replace_range(place, "");
            rest = rest.trim().to_owned();
        }
        let patterns = || split_patterns(&rest);
        let others = patterns().filter_map(|name| name.strip_prefix('!'));
        let others = others.map(|name| name.trim_start_matches('!'));
        Self {
            sources,
            other_sources,
            files: Files::new(patterns().filter(|name| !name.starts_with('!'))),
            other_files: Files::new(others.filter(|name| !name.is_empty())),
            text: Text::new(&rest),
        }
    }

    fn has_source(&self, problem: &Problem) -> bool {
        let source = problem
            .source
            .as_deref()
            .filter(|source| !source.is_empty());
        let source = source.map(str::to_lowercase);
        let within = |list: &[String]| source.as_ref().is_some_and(|name| list.contains(name));
        !within(&self.other_sources) && (self.sources.is_empty() || within(&self.sources))
    }

    /// `None` if the problem does not show, or the places below it that don't.
    /// The table compares the path that it shows, and the tree the name of the
    /// file.
    fn find(&self, problem: &Problem, project: &Project, table: bool) -> Option<Vec<usize>> {
        let path = problem.path.as_path();
        let shows = |shows: bool| shows.then(Vec::new);
        if self.other_files.has(path, project) {
            return None;
        }
        if self.files.has(path, project) {
            return shows(table || self.has_source(problem));
        }
        if !self.has_source(problem) {
            return None;
        }
        let Some(text) = &self.text else {
            return shows(true);
        };
        let name = |path: &Path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        if table {
            let label = project.relative(path);
            let found = text.matches(problem, true)
                || !text.in_message(&label.to_string_lossy()).is_empty();
            return shows(found != text.negated);
        }
        if text.negated {
            return shows(!text.matches(problem, false));
        }
        if !text.in_name(&name(path)).is_empty() || text.matches(problem, false) {
            return shows(true);
        }
        // A place that belongs to a problem also finds it, but not the others.
        let is_other = |place: &RelatedPlace| {
            let last = place.message.rsplit(std::path::is_separator).next();
            text.in_name(&name(&place.path)).is_empty()
                && text.in_message(last.unwrap_or_default()).is_empty()
        };
        let places = problem.related.iter().enumerate();
        let others = places.filter(|(_, place)| is_other(place));
        let others: Vec<_> = others.map(|(index, _)| index).collect();
        (others.len() < problem.related.len()).then_some(others)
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
    /// Which places below a problem do not show.
    pub hidden_places: HashMap<usize, Vec<usize>>,
    /// The text that rows show in bold.
    pub text: Option<Text>,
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
        table: bool,
    ) -> Rows {
        let filter = (!self.text.trim().is_empty()).then(|| Query::parse(&self.text));
        let mut rows = Rows {
            ids: items.iter().map(id).collect(),
            ..Default::default()
        };
        let mut seen = HashSet::new();
        let mut skipped: HashMap<&Path, bool> = HashMap::new();
        // The worst problem of each file, whether it shows or not.
        let mut files: HashMap<&Path, usize> = HashMap::new();
        for (index, problem) in items.iter().enumerate() {
            // Mistakes in the playground are there to practice.
            if !seen.insert(rows.ids[index])
                || crate::workbench::playground::is_piece(&problem.path)
            {
                continue;
            }
            let path = problem.path.as_path();
            let bucket = level(problem);
            rows.all[bucket] += 1;
            let worst = files.entry(path).or_insert(bucket);
            *worst = bucket.min(*worst);
            if self.active_only && !active.is_some_and(|active| same_file(path, active))
                || self.skip_excluded && *skipped.entry(path).or_insert_with(|| excluded(path))
            {
                continue;
            }
            if let Some(filter) = &filter {
                match filter.find(problem, project, table) {
                    None => continue,
                    Some(places) if places.is_empty() => {}
                    Some(places) => _ = rows.hidden_places.insert(index, places),
                }
            }
            rows.counts[bucket] += 1;
            if !self.hidden[bucket] {
                rows.indices.push(index);
            }
        }
        let mut order: Vec<_> = files.into_iter().collect();
        if table {
            order.sort_by_key(|(path, _)| *path);
        } else {
            // Files with errors come first.
            order.sort_by_cached_key(|(path, worst)| (*worst, plain_key(&path.to_string_lossy())));
        }
        let order: HashMap<&Path, usize> = (order.iter().enumerate())
            .map(|(place, (path, _))| (*path, place))
            .collect();
        rows.indices.sort_by_key(|&index| {
            let problem = &items[index];
            let (file, level) = (order[problem.path.as_path()], level(problem));
            let start = (problem.line, problem.character);
            let end = (problem.end_line, problem.end_character);
            let first = if table { (level, file) } else { (file, level) };
            (first, start, end)
        });
        rows.text = filter
            .and_then(|filter| filter.text)
            .filter(|text| !text.negated);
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
            filter
                .rows(&items, &project, None, |_| false, false)
                .indices
        };
        assert_eq!(filtered("unexpected"), [1, 0]);
        assert_eq!(filtered("!*.rs"), [3]);
        assert_eq!(filtered("*.{txt,rs}, !src/**"), [1, 4, 3]);
        assert_eq!(filtered("Rust Analyzer"), [0]);
        assert_eq!(filtered(r#"@source:"RUST analyzer" .rs"#), [0]);
        assert_eq!(filtered("!@source:rustc"), [0, 3]);
        assert_eq!(filtered("@source:rustc !other"), [2]);
        assert_eq!(filtered("!unused"), [1, 4, 0, 2]);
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
            assert!(include.find(problem, &project, false).is_some());
            assert!(exclude.find(problem, &project, false).is_none());
        }
        for problem in [&nested, &outside] {
            assert!(include.find(problem, &project, false).is_none());
            assert!(exclude.find(problem, &project, false).is_some());
        }
        let finds = |text| Query::parse(text).find(&client, &project, false);
        assert!(finds("client/src").is_some());
        assert!(finds("./client/src/**").is_none());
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
        let rows =
            |filter: &Filter, active| filter.rows(&items, &project, active, |_| false, false);
        let active = rows(&filter, Some(items[1].path.as_path()));
        assert_eq!(active.indices, [4]);
        assert_eq!(active.counts, [1, 0, 1]);
        assert!(rows(&filter, None).indices.is_empty());
        filter.active_only = false;
        let workspace = rows(&filter, None);
        assert_eq!(workspace.indices, [4, 2, 3]);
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
            filter.rows(&items, &project, None, |_| false, false)
        };
        assert_eq!(found("e0308").indices, [0]);
        assert_eq!(found("first seen").indices, [3]);
        assert_eq!(found("Shape").indices, [3]);
        // Only what the problem itself says can hide it.
        assert_eq!(found("!shape").indices.len(), 5);
        let text = found("import").text.unwrap();
        assert_eq!(text.in_message("Unused import of this"), vec![7..13]);
        assert!(text.in_name("my_port.rs").is_empty());
        let text = found("mrs").text.unwrap();
        assert_eq!(text.in_name("main.rs"), vec![0..1, 5..7]);
        assert!(text.in_message("firmware").is_empty());
        assert!(found("!import").text.is_none());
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
            filter.rows(&items, &project, None, hidden, false)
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
