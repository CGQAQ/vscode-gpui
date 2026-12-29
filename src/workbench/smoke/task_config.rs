//! Configure tasks across two folders and a saved workspace. Nothing runs.
use super::*;
use gpui::AsyncApp;

const FILE: &str = r#"{
    // keep this
    "version":"2.0.0",
    "tasks":[
        {"label":"Old","type":"process","command":"unused","group":{"kind":"build","isDefault":true}},
        {"label":"Compile","type":"process","command":"unused","group":"build"},
    ],
}"#;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let other = root.with_file_name("web");
    for dir in [root, &other] {
        fs::create_dir_all(dir.join(".vscode")).unwrap();
        fs::write(dir.join(".vscode/tasks.json"), FILE).unwrap();
    }
    let saved = root.with_file_name("Team.code-workspace");
    fs::write(
        &saved,
        r#"{
        // shared
        "folders":[{"path":"hello-world","name":"API"},{"path":"web","name":"Web"}],
    }"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![saved]).unwrap(),
        files: vec![file.to_owned().into()],
        disable_extensions: false,
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/tasks-extension"),
        ],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let other = root.with_file_name("web").join(".vscode/tasks.json");
    let first = root.join(".vscode/tasks.json");
    let saved = root.with_file_name("Team.code-workspace");
    // The saved workspace has no tasks yet. Later they open in its file.
    let open_workspace = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.task_command_listed(tasks::WORKSPACE));
                app.command(&Cmd(tasks::WORKSPACE), w, cx);
            })
            .unwrap();
    };
    open_workspace(cx);
    view.read_with(cx, |app, _| {
        let Some(Picker::TaskConfig(menu)) = &app.picker else {
            panic!("No list to add a task")
        };
        assert!(
            menu.choices()
                .any(|(label, _)| label == "Create Shell Task…")
        );
    });
    key(cx, "escape");
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let enter = |cx: &mut AsyncApp, name: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(matches!(app.picker, Some(Picker::TaskConfig(_))));
                app.query
                    .update(cx, |input, cx| input.set_value(name, w, cx));
                app.filter(cx);
            })
            .unwrap();
        key(cx, "enter");
    };
    // Existing tasks open pinned, directly at their JSONC object.
    command(cx, tasks::CONFIGURE);
    enter(cx, "Web");
    enter(cx, "Compile");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.active_path(), Some(other.as_path()));
        assert!(!app.groups.is_preview(app.active));
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        let cursor = FILE.find(r#"{"label":"Compile""#).unwrap();
        assert_eq!(editor.selected_range(), cursor..cursor);
    });
    for save in [false, true] {
        command(cx, tasks::DEFAULT_BUILD);
        enter(cx, "Web");
        enter(cx, "Compile");
        if !save {
            key(cx, "escape");
            assert_eq!(fs::read_to_string(&other).unwrap(), FILE);
            continue;
        }
        draw(cx, "configure-default-build");
        key(cx, "down");
        key(cx, "enter");
    }
    let raw = fs::read_to_string(&other).unwrap();
    let data = crate::jsonc::jsonc(&raw).unwrap();
    assert!(raw.contains("// keep this"));
    assert_eq!(data["tasks"][0]["group"]["isDefault"], false);
    assert_eq!(data["tasks"][1]["group"]["isDefault"], true);
    assert_eq!(fs::read_to_string(&first).unwrap(), FILE);
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert!(!doc.dirty() && doc.text.as_ref() == raw);
        assert!(!app.tasks.busy());
    });
    command(cx, tasks::DEFAULT_TEST);
    enter(cx, "Workspace");
    enter(cx, "Create Process Task");
    enter(cx, "Unit tests");
    enter(cx, "node");
    enter(cx, "Save Task Configuration");
    let raw = fs::read_to_string(&saved).unwrap();
    let data = crate::jsonc::jsonc(&raw).unwrap();
    assert!(raw.contains("// shared"));
    assert_eq!(
        data["tasks"]["tasks"][0]["group"],
        json!({"kind":"test","isDefault":true})
    );
    open_workspace(cx);
    view.read_with(cx, |app, cx| {
        assert_eq!(app.active_path(), Some(saved.as_path()));
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        let cursor = editor.selected_range().start;
        assert!(raw[cursor..].starts_with('{') && raw[cursor..].contains("Unit tests"));
        assert!(cursor > raw.find("\"tasks\"").unwrap());
    });
    // The real provider can offer a definition.
    command(cx, tasks::CONFIGURE);
    enter(cx, "Workspace");
    enter(cx, "Configure Detected Task");
    wait_until!(
        view,
        cx,
        |app: &Workbench, _: &App| matches!(&app.picker,Some(Picker::TaskConfig(menu)) if menu.choices().any(|(label,_)|label=="Say hello"))
    );
    enter(cx, "Say hello");
    enter(cx, "Save Task Configuration");
    let data = crate::jsonc::jsonc(&fs::read_to_string(&saved).unwrap()).unwrap();
    assert_eq!(data["tasks"]["tasks"][0]["type"], "gpui-greeting");
    view.read_with(cx, |app, _| assert!(!app.tasks.busy()));
    command(cx, "testTask");
    // It waits for a script until somebody stops it.
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.tasks
            .label()
            .is_some_and(|label| label.starts_with("#1 "))
            && app.tasks.busy()
    });
    command(cx, "stopTasks");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.tasks.busy());
    command(cx, tasks::DEFAULT_BUILD);
    enter(cx, "API");
    enter(cx, "Compile");
    fs::write(&first, "// changed externally\n{}").unwrap();
    enter(cx, "Save Task Configuration");
    assert_eq!(
        fs::read_to_string(first).unwrap(),
        "// changed externally\n{}"
    );
    // The chosen task file is already open. An edit during confirmation must win.
    let unchanged = fs::read_to_string(&other).unwrap();
    command(cx, tasks::DEFAULT_BUILD);
    enter(cx, "Web");
    enter(cx, "Old");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.index(&other).unwrap();
            app.tabs[ix]
                .doc()
                .unwrap()
                .editor
                .update(cx, |editor, cx| editor.replace_all("unsaved", w, cx));
        })
        .unwrap();
    enter(cx, "Save Task Configuration");
    view.read_with(cx, |app, cx| {
        let ix = app.index(&other).unwrap();
        assert_eq!(app.tabs[ix].editor().unwrap().read(cx).value(), "unsaved");
    });
    assert_eq!(fs::read_to_string(&other).unwrap(), unchanged);
    view.update(cx, |app, _| app.trust.trusted = false);
    command(cx, tasks::CONFIGURE);
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));
    println!(
        "Verified task configuration across folders, cancellation, stale edits and restricted mode."
    );
}
