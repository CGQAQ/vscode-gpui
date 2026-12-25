//! What functions of VS Code return, compared with those of the app.
//! `node scripts/conform-functions.mjs names` writes the examples.
use super::{
    Project, normalize,
    search::{places, replace},
    shorten,
    tree::path_key,
};
use crate::glob::{Glob, Globs};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{
    path::{MAIN_SEPARATOR_STR, Path},
    sync::atomic::AtomicUsize,
};

pub fn examples<T: DeserializeOwned>(name: &str) -> Vec<T> {
    let all: Value = serde_json::from_str(include_str!("conform/names.json")).unwrap();
    serde_json::from_value(all[name].clone()).unwrap()
}

#[test]
fn paths_have_the_same_order() {
    let [names]: [Vec<String>; 1] = examples("paths").try_into().unwrap();
    let paths = names.iter().map(|name| path_key(Path::new(name)));
    for (pair, names) in paths.collect::<Vec<_>>().windows(2).zip(names.windows(2)) {
        assert!(pair[0] <= pair[1], "{names:?}");
    }
}

#[test]
fn paths_become_as_short() {
    for (paths, separator, short) in examples::<(Vec<String>, String, Vec<String>)>("shorten") {
        assert_eq!(shorten(&paths, &separator), short, "{paths:?}");
    }
}

#[test]
fn patterns_match_the_same_files() {
    let files: Vec<String> = examples("files");
    for (pattern, ignore_case, found) in examples::<(String, bool, Vec<String>)>("globs") {
        let glob = Glob::new(&pattern, ignore_case);
        let same = files.iter().filter(|file| glob.is_match(file));
        assert!(same.eq(&found), "{pattern:?} {ignore_case}");
        let globs = Globs::new([Glob::new("none", false), glob], ignore_case);
        let same = files.iter().filter(|file| globs.is_match(file));
        assert!(same.eq(&found), "{pattern:?} {ignore_case} among others");
    }
}

#[test]
fn matches_become_the_same_text() {
    type Row = (String, String, String, bool, String);
    for (pattern, text, template, keeps_case, expected) in examples::<Row>("replace") {
        let regex = regex::Regex::new(&pattern).unwrap();
        let names: Vec<_> = regex.capture_names().flatten().collect();
        let captures = regex.captures(&text).unwrap();
        let budget = AtomicUsize::new(100);
        let new = replace::replacement(&template, Some(&names), &captures, keeps_case, &budget);
        assert_eq!(new.unwrap(), expected, "{pattern} {text} {template}");
    }
}

#[test]
fn searches_look_at_the_same_files() {
    let dir = tempfile::tempdir().unwrap();
    let base = super::canonicalize(dir.path()).unwrap();
    for name in ["pr1", "pr2", "other", "unopened"] {
        std::fs::create_dir(base.join(name)).unwrap();
    }
    let placed = base.to_string_lossy().replace('\\', "/");
    let looked: Vec<String> = examples("looked");
    let file = |name: &String| normalize(base.join(name.replace('/', MAIN_SEPARATOR_STR)));
    let open = looked.iter().filter(|name| !name.starts_with("unopened/"));
    let open: Vec<_> = open.map(file).collect();
    for (roots, include, exclude, found) in
        examples::<(Vec<String>, String, String, Value)>("places")
    {
        let roots = roots.iter().map(|root| base.join(root)).collect();
        let project = Project::open(roots).unwrap();
        let [included, excluded] = [&include, &exclude].map(|text| text.replace("$base", &placed));
        let scopes = match places::scopes(&project, &included, &excluded, open.iter()) {
            Ok(scopes) => scopes,
            Err(error) => {
                assert_eq!(found, error.to_string());
                continue;
            }
        };
        let walked = |path: &Path| {
            let mut walked = scopes.iter().filter(|scope| !scope.open);
            walked.any(|scope| path.starts_with(&scope.root))
        };
        let same = looked.iter().filter(|name| {
            let path = file(name);
            let looks = |scope: &places::Scope| {
                path.starts_with(&scope.root)
                    && project.folder(&path) == scope.folder
                    && (!scope.open || open.contains(&path) && !walked(&path))
                    && scope.has(&path)
            };
            scopes.iter().any(looks)
        });
        let same: Vec<_> = same.collect();
        // Case only counts on Linux.
        if include != "SRC" || cfg!(any(windows, target_os = "macos")) {
            assert_eq!(
                found,
                serde_json::json!(same),
                "{include:?} without {exclude:?}"
            );
        }
    }
}
