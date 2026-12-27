use super::*;
use serde_json::json;
use std::fs;

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Show rows as indented text. Joined folders are separated by a slash.
fn show(ws: &Workspace) -> Vec<String> {
    let name = |path: &PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    ws.rows()
        .iter()
        .map(|row| {
            let state = match (row.branch(), row.expanded) {
                (false, _) => ' ',
                (true, true) => '-',
                (true, false) => '+',
            };
            let names = row.parts().map(name).collect::<Vec<_>>().join("/");
            format!("{}{state}{names}", "  ".repeat(row.depth))
        })
        .collect()
}

#[test]
fn open_branches_survive_and_new_files_are_revealed() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    for file in [
        "src/lib/mod.rs",
        "src/main.rs",
        "README.md",
        "Cargo.toml",
        ".git/index",
    ] {
        write(root, file, "");
    }
    let mut ws = Workspace::new(root.to_owned());
    let initial = show(&ws);
    assert_eq!(initial, ["+src", " Cargo.toml", " README.md"]);
    ws.reveal(&root.join("src/lib/mod.rs"));
    let open = ["-src", "  -lib", "     mod.rs", "   main.rs"];
    assert_eq!(show(&ws)[..4], open);
    assert_eq!(
        (ws.parent(2), ws.parent(3), ws.parent(0)),
        (Some(1), Some(0), None)
    );
    let src = root.join("src");
    ws.toggle(&src);
    assert_eq!(show(&ws), initial);
    ws.toggle(&src);
    assert_eq!(show(&ws)[..4], open);
    let stamps = ws.stamps();
    assert!(!stamps.changed());
    write(root, "src/lib/new.rs", "");
    // Some file systems keep coarse times.
    let later = SystemTime::now() + std::time::Duration::from_secs(5);
    let _ = fs::File::open(src.join("lib")).and_then(|dir| dir.set_modified(later));
    assert!(stamps.changed());
    ws.refresh();
    assert_eq!(show(&ws)[3], "     new.rs");
}

#[test]
fn a_folder_opens_again_with_the_folders_in_it() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    for file in ["src/a/one.txt", "src/b/two.txt", "src/c/three.txt", "z.txt"] {
        write(root, file, "");
    }
    let mut ws = Workspace::new(root.to_owned());
    let src = root.join("src");
    ws.toggle_all(&src);
    // Nobody has seen what is in these.
    let seen = ["-src", "  +a", "  +b", "  +c", " z.txt"];
    assert_eq!(show(&ws), seen);
    ws.toggle(&src.join("a"));
    ws.toggle(&src.join("b"));
    ws.toggle(&src.join("b"));
    ws.toggle_all(&src);
    assert_eq!(show(&ws), ["+src", " z.txt"]);
    ws.toggle(&src);
    assert_eq!(show(&ws), seen);
    ws.toggle(&src);
    ws.toggle_all(&src);
    let open = [
        "-src",
        "  -a",
        "     one.txt",
        "  -b",
        "     two.txt",
        "  +c",
        " z.txt",
    ];
    assert_eq!(show(&ws), open);
    // A search has folders of its own.
    let find = |ws: &Workspace, query, fuzzy| {
        let none = Default::default();
        super::super::names::find(&ws.project, &ws.excludes, &none, query, fuzzy, || false)
    };
    let found = find(&ws, "o.txt", true);
    ws.filter(Some(found.unwrap().shown()));
    ws.toggle_all(&src);
    assert_eq!(show(&ws), ["+src"]);
    ws.toggle(&src);
    assert_eq!(show(&ws)[..2], ["-src", "  +a"]);
    ws.filter(None);
    assert_eq!(show(&ws), open);
}

#[test]
fn rows_read_elsewhere_never_replace_newer_ones() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    write(root, "src/main.rs", "");
    let mut ws = Workspace::new(root.to_owned());
    ws.toggle(&root.join("src"));
    write(root, "src/new.rs", "");
    let mut read = ws.unread();
    assert!(read.rows().is_empty() && !ws.swap_rows(&mut read));
    read.refresh();
    assert!(ws.swap_rows(&mut read));
    assert_eq!(show(&ws), ["-src", "   main.rs", "   new.rs"]);
    assert!(!ws.stamps().changed());
    // Somebody closes the folder while another thread reads it.
    let mut read = ws.unread();
    ws.toggle(&root.join("src"));
    read.refresh();
    assert!(!ws.swap_rows(&mut read));
    assert_eq!(show(&ws), ["+src"]);
}

#[test]
fn expansion_survives_rename_and_drops_only_the_removed_subtree() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().join("project");
    write(&root, "src/nested/file", "");
    write(&root, "src-copy/other", "");
    let mut ws = Workspace::new(root.clone());
    let src = root.join("src");
    let other = root.join("src-copy");
    ws.expand(&src.join("nested"));
    ws.expand(&src.join("nested"));
    ws.expand(&other);
    assert_eq!(
        show(&ws),
        ["-src/nested", "   file", "-src-copy", "   other"]
    );
    ws.toggle(&src);
    let moved = root.join("source");
    fs::rename(&src, &moved).unwrap();
    ws.remap(&src, Some(&moved));
    ws.expand(&moved.join("nested"));
    assert_eq!(show(&ws)[..2], ["-source/nested", "   file"]);
    assert!(!ws.expanded.iter().any(|p| p.starts_with(&src)));
    // Simulate a move out of the workspace without touching the system Trash.
    fs::rename(&moved, project.path().join("removed")).unwrap();
    ws.remap(&moved, None);
    assert_eq!(ws.expanded, HashSet::from([other.clone()]));
    assert_eq!(show(&ws), ["-src-copy", "   other"]);
    ws.collapse_all();
    assert!(ws.expanded.is_empty());
    assert_eq!(show(&ws), ["+src-copy"]);
}

#[test]
fn a_filter_has_open_folders_of_its_own() {
    let project = tempfile::tempdir().unwrap();
    let root = super::super::canonicalize(project.path()).unwrap();
    for file in ["src/a/one.rs", "src/a/two.rs", "docs/x/y/one.md", "top"] {
        write(&root, file, "");
    }
    let mut ws = Workspace::new(root.clone());
    ws.expand(&root.join("docs"));
    let before = show(&ws);
    assert_eq!(before, ["-docs/x/y", "   one.md", "+src", " top"]);
    let find = |ws: &Workspace, query| {
        let none = Default::default();
        let find = super::super::names::find;
        let found = find(&ws.project, &ws.excludes, &none, query, false, || false);
        Some(found.unwrap().shown())
    };
    ws.filter(find(&ws, "one"));
    let all = ["-docs/x/y", "   one.md", "-src/a", "   one.rs"];
    assert_eq!(show(&ws), all);
    ws.toggle(&root.join("docs/x/y"));
    ws.collapse_all();
    assert_eq!(show(&ws), ["+docs", "+src"]);
    // Closed folders stay closed for the next letter, and open in one go.
    ws.filter(find(&ws, "one."));
    assert_eq!(show(&ws), ["+docs", "+src"]);
    ws.toggle(&root.join("docs"));
    ws.toggle(&root.join("src"));
    assert_eq!(show(&ws), all);
    // A folder that matches has nothing to open.
    ws.filter(find(&ws, "docs"));
    assert_eq!(show(&ws), ["+docs"]);
    fs::remove_file(root.join("src/a/one.rs")).unwrap();
    ws.filter(find(&ws, "o"));
    ws.filter(None);
    assert_eq!(show(&ws), before);
    assert!(!ws.filtered());
}

#[test]
fn folders_with_one_folder_inside_share_a_row() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    write(root, "java/com/example/App.java", "");
    write(root, "java/com/example/util/List.java", "");
    write(root, "lone/file", "");
    let mut ws = Workspace::new(root.to_owned());
    assert_eq!(show(&ws), ["+java", "+lone"]);
    ws.toggle(&root.join("java"));
    let open = ["-java/com/example", "  +util", "   App.java", "+lone"];
    assert_eq!(show(&ws), open);
    ws.refresh();
    assert_eq!(show(&ws), open);
    // Any part of the row stands for it.
    ws.toggle(&root.join("java/com"));
    assert_eq!(show(&ws), ["+java/com/example", "+lone"]);
    ws.toggle(&root.join("java"));
    assert_eq!(show(&ws), open);
    // Typing a new name in the middle needs a row to put it under.
    ws.keep_apart(Some(root.join("java/com")));
    assert_eq!(show(&ws)[..3], ["-java", "  -com", "    -example"]);
    ws.keep_apart(None);
    assert_eq!(show(&ws), open);
    write(root, "java/com/README", "");
    ws.refresh();
    assert_eq!(show(&ws)[..2], ["-java/com", "  -example"]);
    ws.configure(Options {
        compact: false,
        ..Default::default()
    });
    ws.refresh();
    assert_eq!(show(&ws)[..3], ["-java", "  -com", "    -example"]);
    ws.collapse_all();
    ws.toggle(&root.join("java"));
    assert_eq!(show(&ws), ["-java", "  +com", "+lone"]);
}

#[test]
fn nests_open_close_and_reveal_their_files() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    for file in ["app.ts", "app.js", "app.js.map", "b.ts", "c.md"] {
        write(root, file, "");
    }
    let nesting = Nesting::new(&Nesting::defaults());
    let options = |open_nests| Options {
        open_nests,
        order: Order::FoldersNestFiles,
        nesting: HashMap::from([(root.to_owned(), nesting.clone())]),
        ..Default::default()
    };
    let mut ws = Workspace::new(root.to_owned());
    assert!(ws.configure(options(true)));
    assert!(!ws.configure(options(true)));
    ws.refresh();
    let open = ["-app.ts", "   app.js", "   app.js.map", " b.ts", " c.md"];
    assert_eq!(show(&ws), open);
    ws.toggle(&root.join("app.ts"));
    assert_eq!(show(&ws), ["+app.ts", " b.ts", " c.md"]);
    ws.refresh();
    assert_eq!(show(&ws).len(), 3);
    ws.reveal(&root.join("app.js.map"));
    assert_eq!(show(&ws), open);
    ws.configure(options(false));
    ws.refresh();
    assert_eq!(show(&ws).len(), 3);
    // A nest follows its parent to another name.
    ws.toggle(&root.join("app.ts"));
    fs::rename(root.join("app.ts"), root.join("app.tsx")).unwrap();
    fs::rename(root.join("app.js"), root.join("app.ts")).unwrap();
    ws.remap(&root.join("app.ts"), Some(&root.join("app.tsx")));
    assert_eq!(show(&ws)[..2], ["-app.tsx", "   app.ts"]);
}

#[test]
fn collapsing_all_keeps_workspace_folders_open_at_first() {
    let scratch = tempfile::tempdir().unwrap();
    let base = super::super::canonicalize(scratch.path()).unwrap();
    for file in ["one/src/a", "one/b", "two/c"] {
        write(&base, file, "");
    }
    let mut ws =
        Workspace::from_project(Project::open(vec![base.join("one"), base.join("two")]).unwrap());
    ws.toggle(&base.join("one/src"));
    assert_eq!(ws.rows().len(), 6);
    ws.collapse_all();
    assert_eq!(show(&ws), ["-one", "  +src", "   b", "-two", "   c"]);
    ws.collapse_all();
    assert_eq!(show(&ws), ["+one", "+two"]);
    ws.toggle(&base.join("one"));
    assert_eq!(show(&ws), ["-one", "  +src", "   b", "+two"]);
}

#[test]
fn each_workspace_folder_has_its_own_patterns() {
    let scratch = tempfile::tempdir().unwrap();
    let base = super::super::canonicalize(scratch.path()).unwrap();
    for file in ["one/a.x", "one/a.y", "two/a.x", "two/a.y"] {
        write(&base, file, "");
    }
    let mut ws =
        Workspace::from_project(Project::open(vec![base.join("one"), base.join("two")]).unwrap());
    let patterns = json!({"*.x": "${capture}.y"});
    ws.configure(Options {
        nesting: HashMap::from([(
            base.join("two"),
            Nesting::new(patterns.as_object().unwrap()),
        )]),
        ..Default::default()
    });
    ws.refresh();
    assert_eq!(
        show(&ws),
        ["-one", "   a.x", "   a.y", "-two", "  -a.x", "     a.y"]
    );
}

#[cfg(unix)]
#[test]
fn explorer_does_not_descend_through_cycles_or_outside_links() {
    use std::os::unix::fs::symlink;
    let project = tempfile::tempdir().unwrap();
    let root = project.path().join("root");
    write(&root, "a/file", "");
    write(&root, "b/file", "");
    symlink(&root, root.join("self")).unwrap();
    symlink(project.path(), root.join("outside")).unwrap();
    symlink(root.join("b"), root.join("a/b")).unwrap();
    symlink(root.join("a"), root.join("b/a")).unwrap();
    let mut ws = Workspace::new(root.clone());
    ws.expand(&root.join("a/b"));
    assert!(ws.rows().iter().any(|r| r.path == root.join("a/b/file")));
    for name in ["self", "outside", "a/b/a"] {
        let path = root.join(name);
        ws.expand(&path);
        assert!(!ws.expanded.contains(&path));
        assert!(!ws.rows().iter().any(|r| r.path.parent() == Some(&path)));
    }
}

#[test]
fn open_folders_and_nests_return_with_the_session() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::workspace::canonicalize(dir.path())?;
    fs::create_dir_all(root.join("a/b"))?;
    for name in ["a/b/one", "a/two", "x.ts", "x.js"] {
        fs::write(root.join(name), "")?;
    }
    let options = Options {
        nesting: [(root.clone(), Nesting::new(&Nesting::defaults()))].into(),
        ..Default::default()
    };
    let open = |root: &Path| {
        let mut ws = Workspace::new(root.to_owned());
        ws.configure(options.clone());
        ws.refresh();
        ws
    };
    let mut ws = open(&root);
    ws.expand(&root.join("a/b"));
    ws.toggle(&root.join("x.ts"));
    let names = |ws: &Workspace| ws.rows().iter().map(|r| r.path.clone()).collect::<Vec<_>>();
    let before = names(&ws);
    let saved = serde_json::to_value(ws.memory())?;
    let mut again = open(&root);
    assert_ne!(names(&again), before);
    again.recall(serde_json::from_value(saved.clone())?, true);
    assert_eq!(names(&again), before);
    // A workspace file with a single folder can start closed.
    let file = root.join("only.code-workspace");
    fs::write(&file, r#"{"folders":[{"path":"a"}]}"#)?;
    for (open_only, rows) in [(false, 1), (true, 3)] {
        let mut ws = Workspace::from_project(Project::open(vec![file.clone()])?);
        ws.collapse_all();
        let memory = ws.memory();
        ws.recall(memory, open_only);
        assert_eq!(ws.rows().len(), rows);
    }
    Ok(())
}
