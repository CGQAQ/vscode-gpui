//! The scripts of a package in a view of a built-in extension: it is hidden
//! at first, opens scripts, runs them as tasks and names the debugger that is
//! missing. A hover runs them too. Nothing asks a registry.
use super::*;
use crate::workbench::view_locations::{Builtin, PaneAction};
use gpui::AsyncApp;

const MANIFEST: &str = r#"{
  "name": "farm",
  "scripts": {
    "build": "node work.mjs build",
    "test": "node work.mjs test"
  },
  "dependencies": {
    "sheep": "^3.0.0"
  }
}
"#;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("farm");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    fs::create_dir_all(base.join("packages/barn")).unwrap();
    let manifest = base.join("package.json");
    fs::write(&manifest, MANIFEST).unwrap();
    fs::write(
        base.join("packages/barn/package.json"),
        r#"{"scripts":{"clean":"node -v"}}"#,
    )
    .unwrap();
    let script = "console.log('did ' + process.argv[2]);";
    fs::write(base.join("work.mjs"), script).unwrap();
    let settings = json!({"npm.scriptRunner": "node", "npm.fetchOnlinePackageInfo": false});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![manifest.into()],
        extensions: vec![],
    }
}

fn labels(app: &Workbench) -> Vec<String> {
    let rows = app.visible_tree("npm").map_or(&[][..], |tree| &tree.rows);
    rows.iter()
        .map(|row| row.label.trim_end().replace('\\', "/"))
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let answer = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
        });
    };
    let said = |text: &'static str| {
        move |app: &Workbench, cx: &App| {
            let front = app.active_terminal();
            front.is_some_and(|terminal| terminal.read(cx).contents().contains(text))
        }
    };
    // The buttons of a row are at its right end, the last one runs it.
    let row = |cx: &mut AsyncApp, row: usize| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let area = app.view_locations.panes.bounds.borrow()["npm"];
            let top = f32::from(area.top()) + explorer::sections::HEADER;
            let middle = top + (row as f32 + 0.5) * explorer::sections::ROW;
            (f32::from(area.left()), f32::from(area.right()), middle)
        })
    };

    // The extension says when there are scripts, and the user turns the view on.
    key(cx, "cmd-shift-e");
    wait_for!(|app: &Workbench, _: &App| {
        let guests = app.view_locations.guests(Builtin::Explorer);
        !guests.views.is_empty() && app.view_locations.shown(&guests).is_empty()
    });
    let toggle = PaneAction::Toggle("npm".into());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.pane_action(&toggle, w, cx))
        .unwrap();
    view.read_with(cx, |app, _| app.execute("npm.focus"));
    wait_for!(|app: &Workbench, _: &App| labels(app).len() >= 5);
    view.read_with(cx, |app, _| {
        let expected = [
            "package.json",
            "build",
            "test",
            "packages/barn/package.json",
            "clean",
        ];
        assert_eq!(labels(app)[..5], expected);
    });

    // A click shows the script in its file.
    let (left, right, y) = row(cx, 2);
    click(cx, left + 60., y);
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc();
        doc.is_some_and(|doc| doc.selection.1.line == 4)
    });
    draw(cx, "npm-scripts");
    click(cx, right - 18., y);
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    draw(cx, "npm-run");
    answer(cx);
    wait_for!(said("did test"));

    // The other button needs an extension that isn't there.
    let (left, right, y) = row(cx, 1);
    click(cx, left + 60., y);
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc();
        doc.is_some_and(|doc| doc.selection.1.line == 3)
    });
    draw(cx, "");
    click(cx, right - 38., y);
    // The task that ran before can have left a message too.
    wait_for!(|app: &Workbench, _: &App| {
        let mut items = app.notices.list.items().iter();
        items.any(|item| item.text.raw.contains("JavaScript Debugger"))
    });
    draw(cx, "npm-debug");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.notice_command("notifications.clearAll", w, cx)
        })
        .unwrap();

    // The names of scripts in the file have links.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            let start = Pos {
                line: 3,
                character: 6,
            };
            app.set_selection(app.active, start, start, cx);
        })
        .unwrap();
    draw(cx, "");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("hover"), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let text = hovers_probe::says(app).concat();
        text.contains("Run Script") && text.contains("Debug Script")
    });
    draw(cx, "npm-hover");
    println!(
        "Verified the scripts of a package in the view of the built-in extension, running one, the missing debugger and links in a hover."
    );
}
