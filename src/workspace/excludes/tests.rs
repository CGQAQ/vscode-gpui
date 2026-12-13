use super::*;
use crate::workspace::{
    Workspace, list_files,
    search::{self, Buffers, EditorOptions, Query},
};
use anyhow::Result;
use serde_json::json;
use std::fs;

fn write(root: &Path, file: &str) -> Result<PathBuf> {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, "match")?;
    Ok(path)
}

fn search_paths(ws: &Workspace, query: &Query, buffers: &Buffers) -> Result<Vec<PathBuf>> {
    let results = search::find_all(
        &ws.project,
        &ws.excludes,
        query,
        buffers,
        |_| Default::default(),
        || false,
    )?;
    Ok(results.hits.into_iter().map(|hit| hit.path).collect())
}

#[test]
fn user_file_and_folder_scopes_merge_by_pattern_with_independent_search_overrides() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = crate::workspace::canonicalize(tmp.path())?;
    let shared = base.join("shared");
    for root in [&base, &shared] {
        for file in [
            "one.txt",
            "two.txt",
            "three.txt",
            "target/file.txt",
            "node_modules/file.txt",
            "snapshot.code-search",
        ] {
            write(root, file)?;
        }
    }
    let mut ws = Workspace::from_project(Project::open(vec![base.clone(), shared.clone()])?);
    let user = json!({"files.exclude":{"one.txt":true,"two.txt":true}, "search.exclude":{"**/target":false}});
    let workspace = json!({"files.exclude":{"two.txt":false},"search.exclude":{"three.txt":true}});
    let folders = [(
        shared.clone(),
        json!({"files.exclude":{"two.txt":true},"search.exclude":{"one.txt":false,"**/node_modules":false}}),
    )];
    let old = ws.excludes.clone();
    assert!(ws.excludes.update(&ws.project, &user, &workspace, &folders));
    ws.refresh();
    let visible = |path: &Path| ws.rows().iter().any(|entry| entry.path == path);
    assert!(
        !visible(&base.join("one.txt"))
            && visible(&base.join("two.txt"))
            && visible(&base.join("three.txt"))
    );
    assert!(
        !visible(&shared.join("one.txt"))
            && !visible(&shared.join("two.txt"))
            && visible(&shared.join("three.txt"))
    );
    assert!(visible(&base.join("snapshot.code-search")));
    let mut expected = vec![
        base.join("two.txt"),
        base.join("target/file.txt"),
        shared.join("target/file.txt"),
        shared.join("node_modules/file.txt"),
        shared.join("one.txt"),
    ];
    expected.sort();
    let mut quick = list_files(&ws.project, &ws.excludes);
    quick.sort();
    assert_eq!(quick, expected);
    let mut matches = search_paths(
        &ws,
        &Query {
            term: "match".into(),
            ..Default::default()
        },
        &Default::default(),
    )?;
    matches.sort();
    assert_eq!(matches, expected);
    assert!(!ws.excludes.same_snapshot(&old));
    let old = ws.excludes.clone();
    assert!(!ws.excludes.update(&ws.project, &user, &workspace, &folders));
    assert!(ws.excludes.same_snapshot(&old));
    Ok(())
}

#[test]
fn anchored_globs_sibling_conditions_and_exceptions_match_both_views() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = crate::workspace::canonicalize(scratch.path())?;
    for path in [
        "file.tmp",
        "nested/file.tmp",
        "a.js",
        "a.ts",
        "lone.js",
        "nested/b.min.js",
        "nested/b.min.ts",
        "temp/drop.txt",
        "temp/keep/deep.txt",
        "temp/a/README",
        "temp/a/drop.txt",
        "README",
        ".git/README",
        "hidden.map",
    ] {
        write(&root, path)?;
    }
    fs::write(root.join(".gitignore"), "temp/\n")?;
    let mut ws = Workspace::new(root.clone());
    let settings = json!({
        "files.exclude":{
            "file.tmp":true, "**/*.{map,css}":true, "**/*.js":{"when":"$(basename).ts"},
            "temp":true, "!temp/keep":true, "!**/README":true, "!/absolute":true,
            "bad[":true, "**/*.ts":{"when":"../README"}
        },
        "explorer.excludeGitIgnore":true
    });
    ws.excludes
        .update(&ws.project, &settings, &Value::Null, &[]);
    ws.refresh();
    for path in ["nested", "temp", "temp/keep", "temp/a"] {
        ws.expand(&root.join(path));
    }
    let mut files = list_files(&ws.project, &ws.excludes);
    let mut explorer: Vec<_> = ws
        .rows()
        .iter()
        .filter(|r| !r.is_dir)
        .map(|r| r.path.clone())
        .collect();
    let mut expected = [
        ".gitignore",
        "nested/file.tmp",
        "a.ts",
        "lone.js",
        "nested/b.min.ts",
        "temp/keep/deep.txt",
        "temp/a/README",
        "README",
    ]
    .map(|path| root.join(path));
    expected.sort();
    files.sort();
    explorer.sort();
    assert_eq!(files, expected);
    assert_eq!(explorer, expected);
    fs::remove_file(root.join("a.ts"))?;
    ws.refresh();
    assert!(ws.rows().iter().any(|r| r.path == root.join("a.js")));
    Ok(())
}

#[test]
fn exceptions_revive_only_matching_ancestor_chains_even_below_ignored_directories() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = crate::workspace::canonicalize(scratch.path())?;
    let keep = write(&root, "generated/src/pkg/api.ts")?;
    write(&root, "generated/src/pkg/hidden.txt")?;
    write(&root, "generated/src/other/skip.ts")?;
    write(&root, "generated/root.ts")?;
    fs::write(root.join(".gitignore"), "generated/\n")?;
    let mut ws = Workspace::new(root.clone());
    let config = json!({"files.exclude":{"generated":true,"!generated/src/pkg/*.ts":true}, "explorer.excludeGitIgnore":true});
    ws.excludes.update(&ws.project, &config, &Value::Null, &[]);
    ws.refresh();
    ws.expand(&root.join("generated/src/pkg"));
    assert!(ws.rows().iter().any(|r| r.path == keep));
    assert!(
        !ws.rows()
            .iter()
            .any(|r| r.path == root.join("generated/src/other"))
    );
    let mut found = list_files(&ws.project, &ws.excludes);
    found.sort();
    assert_eq!(found, [root.join(".gitignore"), keep]);
    Ok(())
}

#[test]
fn bypass_preserves_manual_filters_dirty_buffers_and_repository_boundaries() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = crate::workspace::canonicalize(scratch.path())?;
    for path in [
        "hidden.txt",
        "ignored.txt",
        "rgignored.txt",
        "nested/ignore.txt",
        "skip.txt",
        "visible.txt",
        "target/nested.txt",
        ".git/private.txt",
        "other.md",
        "only-search.txt",
    ] {
        write(&root, path)?;
    }
    fs::write(root.join(".gitignore"), "ignored.txt\n")?;
    fs::write(root.join(".rgignore"), "rgignored.txt\n")?;
    fs::write(root.join("nested/.ignore"), "ignore.txt\n")?;
    let mut ws = Workspace::new(root.clone());
    let config =
        json!({"files.exclude":{"hidden.txt":true},"search.exclude":{"only-search.txt":true}});
    ws.excludes.update(&ws.project, &config, &Value::Null, &[]);
    ws.refresh();
    assert!(ws.rows().iter().any(|r| r.path == root.join("ignored.txt")));
    let mut query = Query {
        term: "match".into(),
        include: "*.txt".into(),
        exclude: "skip.txt".into(),
        ..Default::default()
    };
    let buffers = Buffers::from([
        (root.join("hidden.txt"), (7, "unsaved match".into())),
        (root.join("visible.txt"), (9, "match".into())),
    ]);
    assert_eq!(
        search_paths(&ws, &query, &buffers)?,
        [root.join("visible.txt")]
    );
    query.ignore_excludes = true;
    assert_eq!(
        search_paths(&ws, &query, &buffers)?,
        [
            "hidden.txt",
            "ignored.txt",
            "nested/ignore.txt",
            "only-search.txt",
            "rgignored.txt",
            "target/nested.txt",
            "visible.txt"
        ]
        .map(|name| root.join(name))
    );
    query.editor = Some(EditorOptions {
        only_open: true,
        ..Default::default()
    });
    assert_eq!(search_paths(&ws, &query, &buffers)?.len(), 2);
    query.ignore_excludes = false;
    assert_eq!(
        search_paths(&ws, &query, &buffers)?,
        [root.join("visible.txt")]
    );
    query.editor = None;
    let override_config = json!({"search.useIgnoreFiles":false, "explorer.excludeGitIgnore":true});
    ws.excludes
        .update(&ws.project, &config, &override_config, &[]);
    ws.refresh();
    assert!(!ws.rows().iter().any(|r| r.path == root.join("ignored.txt")));
    assert_eq!(
        search_paths(&ws, &query, &buffers)?,
        [
            "ignored.txt",
            "nested/ignore.txt",
            "rgignored.txt",
            "visible.txt"
        ]
        .map(|name| root.join(name))
    );
    Ok(())
}
