//! Show related files under one parent, such as `app.js` under `app.ts`.
//! Patterns, captures and flattening follow VS Code's file nesting trie.
use serde_json::{Map, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

/// Give up on patterns that make most files the parents of each other.
const STEPS: usize = 1_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nesting(Vec<(Pattern, Vec<String>)>);

#[derive(Clone, Debug, PartialEq)]
struct Pattern {
    start: String,
    /// What follows the star, if there is one.
    end: Option<String>,
}

fn fold(name: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

impl Pattern {
    fn new(text: &str) -> Option<Self> {
        let mut parts = text.split('*').map(str::to_owned);
        let start = parts.next()?;
        let end = parts.next();
        parts.next().is_none().then_some(Self { start, end })
    }

    /// The part of the name that the star stands for.
    fn capture<'a>(&self, name: &'a str) -> Option<&'a str> {
        let rest = name.strip_prefix(self.start.as_str())?;
        match &self.end {
            Some(end) => rest.strip_suffix(end.as_str()),
            None => rest.is_empty().then_some(""),
        }
    }
}

fn substitute(template: &str, capture: &str, name: &str, folder: &str) -> String {
    static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\$[({](capture|basename|dirname|extname)[)}]").unwrap()
    });
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot + 1..]),
        _ => (name, ""),
    };
    TOKEN
        .replace_all(template, |found: &regex::Captures| {
            match &found[1] {
                "capture" => capture,
                "basename" => stem,
                "dirname" => folder,
                _ => extension,
            }
            .to_owned()
        })
        .into_owned()
}

impl Nesting {
    pub fn defaults() -> Map<String, Value> {
        [
            ("*.ts", "${capture}.js"),
            (
                "*.js",
                "${capture}.js.map, ${capture}.min.js, ${capture}.d.ts",
            ),
            ("*.jsx", "${capture}.js"),
            ("*.tsx", "${capture}.ts"),
            ("tsconfig.json", "tsconfig.*.json"),
            (
                "package.json",
                "package-lock.json, yarn.lock, pnpm-lock.yaml, bun.lockb, bun.lock",
            ),
        ]
        .into_iter()
        .map(|(parent, children)| (parent.to_owned(), children.into()))
        .collect()
    }

    pub fn new(patterns: &Map<String, Value>) -> Self {
        Self(
            patterns
                .iter()
                .filter_map(|(parent, children)| {
                    let children: Vec<_> = children
                        .as_str()?
                        .split(',')
                        .map(|child| fold(child.replace('\u{200b}', "").trim()))
                        .filter(|child| !child.is_empty())
                        .collect();
                    Some((Pattern::new(&fold(parent.trim()))?, children))
                })
                .filter(|(_, children)| !children.is_empty())
                .collect(),
        )
    }

    /// For each file, the files to show under it, or none if it is itself
    /// under another file. All nests are flat, whatever the patterns say.
    pub fn arrange(&self, files: &[String], folder: &str) -> Vec<Option<Vec<usize>>> {
        let mut result: Vec<Option<Vec<usize>>> = vec![None; files.len()];
        let folder = fold(folder);
        let names: Vec<_> = files.iter().map(|name| fold(name)).collect();
        let mut exact: HashMap<String, Vec<usize>> = HashMap::new();
        // Look up stars by the text before them, so that a pattern for each
        // of many files does not compare every pair of names.
        let mut stars: HashMap<String, Vec<(String, usize)>> = HashMap::new();
        for (parent, name) in names.iter().enumerate() {
            for (pattern, children) in &self.0 {
                let Some(capture) = pattern.capture(name) else {
                    continue;
                };
                for child in children {
                    match Pattern::new(&substitute(child, capture, name, &folder)) {
                        Some(Pattern { start, end: None }) => {
                            exact.entry(start).or_default().push(parent)
                        }
                        Some(Pattern {
                            start,
                            end: Some(end),
                        }) => stars.entry(start).or_default().push((end, parent)),
                        None => {}
                    }
                }
            }
        }
        let parents: Vec<Vec<usize>> = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let mut found = exact.get(name).cloned().unwrap_or_default();
                let starts = name.char_indices().map(|(at, _)| at).chain([name.len()]);
                for at in starts.take_while(|_| !stars.is_empty()) {
                    let rest = &name[at..];
                    found.extend(
                        stars
                            .get(&name[..at])
                            .into_iter()
                            .flatten()
                            .filter(|(end, _)| rest.ends_with(end.as_str()))
                            .map(|(_, parent)| *parent),
                    );
                }
                found.retain(|parent| *parent != index);
                found
            })
            .collect();
        let mut steps = 0;
        for index in 0..files.len() {
            let mut seen = HashSet::new();
            let mut pending = vec![index];
            let mut top = None;
            while let Some(file) = pending.pop() {
                if !seen.insert(file) {
                    continue;
                }
                steps += 1 + parents[file].len();
                if parents[file].is_empty() {
                    // Two parents would show the same file twice. Take the
                    // first one in the folder.
                    top = Some(top.map_or(file, |other: usize| other.min(file)));
                }
                pending.extend(&parents[file]);
                if steps > STEPS {
                    return vec![Some(vec![]); files.len()];
                }
            }
            let top = top.unwrap_or(index);
            let nest = result[top].get_or_insert_default();
            if top != index {
                nest.push(index);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn nest(patterns: Value, files: &[&str]) -> Vec<String> {
        let files: Vec<_> = files.iter().map(|f| (*f).to_owned()).collect();
        Nesting::new(patterns.as_object().unwrap())
            .arrange(&files, "my-folder")
            .into_iter()
            .enumerate()
            .filter_map(|(parent, nest)| {
                let nest = nest?
                    .into_iter()
                    .map(|child| files[child].as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                Some(format!("{} > {nest}", files[parent]).trim_end().to_owned())
            })
            .collect()
    }

    #[test]
    fn files_nest_as_in_vs_code() {
        use crate::workbench::conform;
        type Row = (
            Vec<(String, Vec<String>)>,
            Vec<String>,
            Vec<(String, Vec<String>)>,
        );
        conform::same(conform::examples::<Row>("nests").into_iter().map(|row| {
            let (patterns, files, expected) = row;
            let rules = patterns
                .iter()
                .map(|(parent, all)| (parent.clone(), all.join(",").into()));
            let nests = Nesting::new(&rules.collect()).arrange(&files, "folder");
            let mut own: Vec<(String, Vec<String>)> = vec![];
            for (at, nest) in nests.into_iter().enumerate() {
                let Some(nest) = nest else { continue };
                let mut nest: Vec<_> = nest.into_iter().map(|child| files[child].clone()).collect();
                nest.sort();
                own.push((files[at].clone(), nest));
            }
            own.sort();
            // VS Code shows a file with two parents under both.
            let count = |name: &String| {
                expected
                    .iter()
                    .filter(|(_, nest)| nest.contains(name))
                    .count()
            };
            let expected = expected.iter().map(|(parent, nest)| {
                let first = own
                    .iter()
                    .find(|(name, _)| name == parent)
                    .map(|(_, nest)| nest);
                let here = |name: &&String| {
                    count(name) < 2 || first.is_some_and(|nest| nest.contains(name))
                };
                (parent.clone(), nest.iter().filter(here).cloned().collect())
            });
            (
                format!("{patterns:?} for {files:?}"),
                own.clone(),
                expected.collect(),
            )
        }));
    }

    #[test]
    fn default_patterns_flatten_generated_files() {
        assert_eq!(
            nest(
                Value::Object(Nesting::defaults()),
                &[
                    "a.d.ts",
                    "a.js",
                    "a.js.map",
                    "a.min.js",
                    "a.ts",
                    "b.js",
                    "bun.lock",
                    "package.json",
                    "tsconfig.base.json",
                    "tsconfig.json",
                    "yarn.lock",
                ],
            ),
            [
                "a.ts > a.d.ts a.js a.js.map a.min.js",
                "b.js >",
                "package.json > bun.lock yarn.lock",
                "tsconfig.json > tsconfig.base.json",
            ]
        );
    }

    #[test]
    fn names_folders_and_stars_can_be_parts_of_a_child() {
        assert_eq!(
            nest(
                json!({"*.vue": "${basename}.*.vue, $(dirname).$(extname)", "*": "$(capture)~"}),
                &[
                    "app.vue",
                    "app.test.vue",
                    "my-folder.vue",
                    "notes",
                    "notes~"
                ],
            ),
            ["app.vue > app.test.vue my-folder.vue", "notes > notes~"]
        );
    }

    #[test]
    fn a_file_is_never_its_own_parent_and_circles_stay_flat() {
        assert_eq!(nest(json!({"*.ts": "*.ts"}), &["a.ts"]), ["a.ts >"]);
        assert_eq!(
            nest(json!({"a": "b", "b": "a"}), &["a", "b", "c"]),
            ["a >", "b >", "c >"]
        );
        // Unsupported patterns are left out instead of failing.
        assert_eq!(
            nest(json!({"*x*": "a", "b": 1, "c": ""}), &["a", "xx"]),
            ["a >", "xx >"]
        );
    }

    #[test]
    fn large_folders_nest_quickly() {
        let files: Vec<_> = (0..20_000)
            .flat_map(|n| [format!("f{n}.ts"), format!("f{n}.test.ts")])
            .collect();
        let nesting = Nesting::new(json!({"*.ts": "${capture}.*.ts"}).as_object().unwrap());
        let nests = nesting.arrange(&files, "x");
        assert_eq!(nests.iter().flatten().count(), 20_000);
    }
}
