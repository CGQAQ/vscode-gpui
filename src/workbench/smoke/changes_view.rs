//! The list of changes in Source Control and the message above it, in a
//! repository of its own.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{changes::*, git_fixture::run};

const FILES: [&str; 5] = [
    "readme.md",
    "src/main.rs",
    "src/view/list.rs",
    "docs/guide/part9.md",
    "docs/guide/part10.md",
];

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("changes-view")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    for name in FILES {
        let file = base.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "one\n").unwrap();
    }
    run(&base, &["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
    ] {
        run(&base, &["config", name, value]);
    }
    run(&base, &["add", "--all"]);
    run(&base, &["commit", "-m", "base"]);
    for name in &FILES[..4] {
        fs::write(base.join(name), "two\n").unwrap();
    }
    run(&base, &["add", "src/main.rs"]);
    fs::remove_file(base.join(FILES[4])).unwrap();
    fs::write(base.join("notes.txt"), "new\n").unwrap();
    Launch::from_args([
        "--disable-extensions".into(),
        base.clone().into_os_string(),
        base.join("src/view/list.rs").into_os_string(),
    ])
    .unwrap()
}

/// The rows as text, with a space for each level and a plus where it is closed.
fn shown(app: &Workbench) -> Vec<String> {
    let text = |row: &Row| {
        let name = match &row.key {
            Key::Group(group) => app.change_group(*group).0,
            Key::Folder(..) => row.names.replace('\\', "/") + "/",
            Key::Repository => format!("[{}]", row.names),
            Key::Message(_) => "message".into(),
            Key::File(_, path) => path.file_name().unwrap().to_string_lossy().into_owned(),
        };
        let mark = if row.open == Some(false) { "+" } else { "" };
        format!("{}{mark}{name}", " ".repeat(row.depth))
    };
    app.changes.rows.iter().map(text).collect()
}

fn selected(app: &Workbench) -> Option<String> {
    Some(shown(app).remove(app.changes.position()?).trim().to_owned())
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    cx.update(answers::install);
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| shown(app));
    let current = |cx: &mut AsyncApp| view.read_with(cx, |app, _| selected(app));
    let hit = |cx: &mut AsyncApp, name: &str| {
        let (x, y) = view.read_with(cx, |app, _| {
            let row = shown(app).iter().position(|row| row.trim() == name);
            let scroll = app.changes.scroll.0.borrow();
            let area = scroll.base_handle.bounds();
            let top = area.top() + scroll.base_handle.offset().y;
            (
                f32::from(area.left()) + 60.,
                f32::from(top) + row.unwrap() as f32 * 22. + 11.,
            )
        });
        click(cx, x, y);
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let file = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(&file, None, w, cx)))
            .unwrap();
        draw(cx, "");
    };
    let message = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.git_commit.input.read(cx).value().to_string()
        })
    };

    press(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 6 && shown(app).len() == 8);
    assert_eq!(
        rows(cx),
        [
            "Staged Changes",
            " main.rs",
            "Changes",
            " notes.txt",
            " readme.md",
            " part9.md",
            " part10.md",
            " list.rs",
        ]
    );
    // The file in the editor is selected.
    assert_eq!(current(cx).as_deref(), Some("list.rs"));
    draw(cx, "changes-list");

    command(cx, BY_NAME);
    assert_eq!(
        rows(cx)[3..],
        [
            " list.rs",
            " notes.txt",
            " part9.md",
            " part10.md",
            " readme.md"
        ]
    );
    command(cx, BY_STATUS);
    assert_eq!(
        rows(cx)[3..],
        [
            " part10.md",
            " readme.md",
            " part9.md",
            " list.rs",
            " notes.txt"
        ]
    );
    command(cx, TREE);
    let tree = [
        "Staged Changes",
        " src/",
        "  main.rs",
        "Changes",
        " docs/guide/",
        "  part9.md",
        "  part10.md",
        " src/view/",
        "  list.rs",
        " notes.txt",
        " readme.md",
    ];
    assert_eq!(rows(cx), tree);
    draw(cx, "changes-tree");
    set(cx, "scm.compactFolders", json!(false));
    assert_eq!(rows(cx)[4..7], [" docs/", "  guide/", "   part9.md"]);
    set(cx, "scm.compactFolders", json!(true));

    // Folders close with the mouse and with the keys.
    hit(cx, "docs/guide/");
    assert_eq!(rows(cx)[4..6], [" +docs/guide/", " src/view/"]);
    press(cx, "right");
    assert_eq!(rows(cx), tree);
    press(cx, "right");
    assert_eq!(current(cx).as_deref(), Some("part9.md"));
    press(cx, "left");
    press(cx, "left");
    assert_eq!(current(cx).as_deref(), Some("+docs/guide/"));
    press(cx, "down");
    assert_eq!(current(cx).as_deref(), Some("src/view/"));
    press(cx, "r");
    assert_eq!(current(cx).as_deref(), Some("readme.md"));

    // The group before the first one is the last one.
    command(cx, NEXT_GROUP);
    assert_eq!(current(cx).as_deref(), Some("Staged Changes"));
    command(cx, PREVIOUS_GROUP);
    assert_eq!(current(cx).as_deref(), Some("Changes"));
    command(cx, COLLAPSE);
    let closed = [
        "Changes",
        " +docs/guide/",
        " +src/view/",
        " notes.txt",
        " readme.md",
    ];
    assert_eq!(rows(cx)[3..], closed);

    // Another file in the editor opens its folder, unless a setting says no.
    set(cx, "scm.autoReveal", json!(false));
    open(cx, "docs/guide/part9.md");
    assert_eq!(rows(cx)[3..], closed);
    set(cx, "scm.autoReveal", json!(true));
    open(cx, "src/view/list.rs");
    assert_eq!(rows(cx)[4..7], [" +docs/guide/", " src/view/", "  list.rs"]);
    assert_eq!(current(cx).as_deref(), Some("list.rs"));

    set(cx, "scm.alwaysShowActions", json!(true));
    draw(cx, "changes-actions");
    set(cx, "scm.alwaysShowActions", json!(false));
    command(cx, LIST);
    command(cx, BY_PATH);
    assert_eq!(rows(cx).len(), 8);

    // A click compares a file and leaves the keys in the list. Enter goes to
    // the comparison.
    hit(cx, "main.rs");
    wait_for!(
        |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
        Some(Tab::Diff(editor, _)) if editor.title.contains("Index"))
    );
    press(cx, "down");
    press(cx, "down");
    assert_eq!(current(cx).as_deref(), Some("notes.txt"));
    press(cx, "down");
    press(cx, "enter");
    wait_for!(
        |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
        Some(Tab::Diff(editor, _)) if editor.title.contains("readme.md"))
    );

    let in_list = handle
        .update(cx, |_, w, cx| view.read(cx).changes.focus.is_focused(w))
        .unwrap();
    assert!(!in_list);

    // The field grows with the message, between two limits.
    let height = |cx: &mut AsyncApp| {
        let bounds = view.read_with(cx, |app, cx| app.git_commit.input.read(cx).input_bounds());
        f32::from(bounds.size.height)
    };
    command(cx, NEXT_INPUT);
    let one = height(cx);
    press(cx, "a");
    press(cx, "enter");
    press(cx, "enter");
    let three = height(cx);
    assert!(three > one + 20., "{one} {three}");
    set(cx, "scm.inputMaxLineCount", json!(2));
    let two = height(cx);
    assert!(one < two && two < three, "{one} {two} {three}");
    set(cx, "scm.inputMaxLineCount", json!(10));
    press(cx, "cmd-a");
    press(cx, "backspace");
    set(cx, "scm.inputMinLineCount", json!(3));
    assert_eq!(height(cx), three);
    set(cx, "scm.inputMinLineCount", json!(1));

    // Escape clears the message, and Undo brings it back.
    press(cx, "a");
    press(cx, "b");
    press(cx, "escape");
    assert_eq!(message(cx), "");
    press(cx, "cmd-z");
    assert_eq!(message(cx), "ab");
    press(cx, "cmd-enter");
    wait_for!(|app: &Workbench, cx: &App| !app.git_commit.running
        && app.git_commit.input.read(cx).value().is_empty()
        && shown(app).len() == 6);
    assert_eq!(run(&base, &["log", "-1", "--format=%s"]), "ab");
    assert_eq!(rows(cx)[0], "Changes");

    // Old messages come back, and the new one stays.
    press(cx, "c");
    press(cx, "alt-up");
    assert_eq!(message(cx), "ab");
    press(cx, "alt-down");
    assert_eq!(message(cx), "c");
    press(cx, "up");
    press(cx, "home");
    press(cx, "up");
    assert_eq!(message(cx), "ab");
    press(cx, "end");
    press(cx, "down");
    assert_eq!(message(cx), "c");
    let memory = view.read_with(cx, |app, _| json!(app.changes.memory()));
    assert_eq!(memory["mode"], "list");
    assert_eq!(memory["messages"][0][2], json!(["ab", "c"]));

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.git_commit
                .input
                .update(cx, |input, cx| input.set_value("", w, cx));
            app.changes.recall(serde_json::from_value(memory).unwrap());
            app.fill_message(w, cx);
        })
        .unwrap();
    assert_eq!(message(cx), "c");
    press(cx, "alt-up");
    assert_eq!(message(cx), "ab");
    press(cx, "alt-down");

    // What the setting says about badges, buttons and the repositories.
    let count = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.scm_count());
    assert_eq!(count(cx), 5);
    set(cx, "scm.countBadge", json!("off"));
    assert_eq!(count(cx), 0);
    set(cx, "scm.countBadge", json!("focused"));
    assert_eq!(count(cx), 5);
    set(cx, "scm.showActionButton", json!(false));
    set(cx, "scm.alwaysShowRepositories", json!(true));
    set(cx, "scm.providerCountBadge", json!("auto"));
    draw(cx, "changes-settings");
    println!(
        "Verified changes as list and tree, their order, folders and keys, and commit messages that grow, clear and come back."
    );
}
