//! A real folder-open task writes one marker in the explicitly chosen root.
//! The other tasks are declined, skipped or invalidated by a config change.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let second = root.with_file_name("second");
    for dir in [root, &second] {
        fs::create_dir_all(dir.join(".vscode")).unwrap();
        let mut tasks = vec![startup("Boot", "ran")];
        if dir == root {
            tasks.push(startup("Stale", "stale"));
            tasks.push(startup("Skip", "skipped"));
            tasks.push(json!({"label":"Manual","type":"process","command":"unused"}));
        }
        fs::write(
            dir.join(".vscode/tasks.json"),
            json!({"version":"2.0.0","tasks":tasks}).to_string(),
        )
        .unwrap();
    }
    Launch {
        project: workspace::Project::open(vec![root.to_owned(), second]).unwrap(),
        files: vec![file.to_owned().into()],
        disable_extensions: false,
        extensions: vec![],
    }
}
fn startup(label: &str, marker: &str) -> Value {
    json!({"label":label,"type":"process","command":"node","args":["-e",format!("require('node:fs').writeFileSync('{marker}', 'ok')")],"runOptions":{"runOn":"folderOpen"}})
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let second = root.with_file_name("second");
    let choose = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd(tasks::MANAGE), w, cx);
                assert!(matches!(app.picker, Some(Picker::FolderTasks(_))));
                app.query
                    .update(cx, |input, cx| input.set_value(query, w, cx));
                app.filter(cx);
            })
            .unwrap();
        key(cx, "enter");
    };
    let answer = |cx: &mut AsyncApp, approved| {
        view.update(cx, |app, cx| {
            app.answer_task(app.tasks.reviewing().unwrap(), approved, cx)
        });
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .pending_folder_tasks()
        == 4);
    view.read_with(cx, |app, _| {
        assert!(app.host.is_none() && !app.tasks.busy())
    });
    draw(cx, "pending-folder-tasks");
    choose(cx, "Skip Skip");
    view.read_with(cx, |app, _| {
        assert!(app.host.is_none() && app.pending_folder_tasks() == 3)
    });
    choose(cx, "Review Boot");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .tasks
        .reviewing()
        .is_some());
    draw(cx, "review-folder-task");
    answer(cx, false);
    assert!(!root.join("ran").exists());
    assert!(!second.join("ran").exists());
    choose(cx, "Review Boot");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .tasks
        .reviewing()
        .is_some());
    answer(cx, true);
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.tasks.busy()
        && second.join("ran").exists());
    assert_eq!(fs::read_to_string(second.join("ran")).unwrap(), "ok");
    choose(cx, "Review Stale");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .tasks
        .reviewing()
        .is_some());
    fs::write(root.join(".vscode/tasks.json"), "{\"tasks\":[]}").unwrap();
    answer(cx, true);
    view.update(cx, |app, cx| {
        assert!(!app.tasks.busy());
        assert_eq!(app.pending_folder_tasks(), 0);
        app.refresh_folder_tasks(cx);
        assert_eq!(app.pending_folder_tasks(), 0);
    });
    for name in ["ran", "skipped", "stale"] {
        assert!(!root.join(name).exists());
    }
    println!(
        "Verified folder-open task selection, rejection, execution in the selected root and stale configuration checks."
    );
}
