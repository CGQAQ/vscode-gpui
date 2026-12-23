//! The files that configure the editor, with names, texts and problems from
//! what it and its extensions really have.
use super::*;
use gpui::AsyncApp;

const LAUNCH: &str = "{\n  \"version\": \"0.2.0\",\n  \"configurations\": [\n    \n  ]\n}\n";
const TASKS: &str = "{\n  \"version\": \"2.0.0\",\n  \"tasks\": [\n    { \"type\": \"shell\", \"label\": \"a\",  }\n  ]\n}\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("configured");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let (first, second) = (
        base.join(".vscode/launch.json"),
        base.join(".vscode/tasks.json"),
    );
    fs::write(&first, LAUNCH).unwrap();
    fs::write(&second, TASKS).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/thread-debug");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![first.into(), second.into()],
        extensions: vec![fixture],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    macro_rules! settle {
        () => {
            for _ in 0..12 {
                draw(cx, "");
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // Writes into the file that is open, with `|` where the cursor goes.
    let write = |cx: &mut AsyncApp, marked: &str| {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.dismiss(w, cx);
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |state, cx| {
                    let all = 0..state.text().len();
                    state.set_selected_range(all, cx);
                    state.replace(text, w, cx);
                    state.set_selected_range(at..at, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let named = |name: &'static str| {
        move |app: &Workbench, _: &App| {
            let path = app.active_path();
            path.is_some_and(|path| path.file_name().is_some_and(|file| file == name))
        }
    };
    let offers = |names: &'static [&'static str]| {
        move |app: &Workbench, _: &App| {
            let found = suggested(app);
            names.iter().all(|name| found.contains(name))
        }
    };
    let has = |text: &'static str| {
        move |app: &Workbench, _: &App| app.problems.iter().any(|p| p.message.contains(text))
    };
    wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());

    // Settings of the editor itself, with its own explanations.
    run(cx, "settings.user");
    wait_for!(named("settings.json"));
    write(cx, "{\n    \"editor.tabSize\": \"wide\",\n    |\n}\n");
    wait_for!(has("Expected \"number\""));
    for letter in ["\"", "s", "e", "a", "r", "c", "h"] {
        key(cx, letter);
    }
    wait_for!(offers(&["search.exclude", "search.smartCase"]));
    settle!();
    draw(cx, "settings-names");
    view.read_with(cx, |app, _| {
        assert!(!suggested(app).iter().any(|name| name.starts_with("chat.")));
    });
    write(cx, "{\n    \"files.autoSave\": |\n}\n");
    run(cx, "complete");
    wait_for!(offers(&["\"afterDelay\"", "\"onFocusChange\""]));
    settle!();
    draw(cx, "settings-values");

    // Shortcuts name every command by its title.
    run(cx, "keybindings");
    wait_for!(named("keybindings.json"));
    write(cx, "[\n    { \"key\": \"f9\", \"command\": | }\n]\n");
    run(cx, "complete");
    wait_for!(offers(&[
        "\"workbench.action.files.save\"",
        "\"cursorMove\""
    ]));
    settle!();
    draw(cx, "shortcut-commands");
    write(
        cx,
        "[\n    { \"key\": \"f9\", \"command\": \"undo\", \"when\": \"editor|\" }\n]\n",
    );
    run(cx, "complete");
    wait_for!(offers(&["editorTextFocus", "editorHasSelection"]));

    // Debuggers and kinds of tasks come from the extensions.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.activate(0, w, cx))
        .unwrap();
    wait_for!(named("launch.json"));
    write(cx, &LAUNCH.replace("    \n", "    { | }\n"));
    run(cx, "complete");
    wait_for!(offers(&["console", "name", "preLaunchTask", "type"]));
    write(cx, &LAUNCH.replace("    \n", "    { \"type\": | }\n"));
    run(cx, "complete");
    wait_for!(offers(&["\"threaded\""]));
    settle!();
    draw(cx, "launch-types");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.activate(1, w, cx))
        .unwrap();
    wait_for!(named("tasks.json"));
    write(cx, &TASKS.replace(",  }", ", | }"));
    run(cx, "complete");
    wait_for!(offers(&["command", "problemMatcher", "dependsOn"]));
    println!(
        "Verified names, texts, values and problems in the files for settings, shortcuts, launch configurations and tasks."
    );
}
