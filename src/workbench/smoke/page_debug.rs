//! The debugger for pages: a hidden browser opens a file, its script stops at
//! a breakpoint, and the page answers in the console.
use super::*;
use gpui::AsyncApp;
use host::debug::Status;

const PAGE: &str = "<!doctype html>
<html lang=\"en\">
  <title>Orchard</title>
  <body>
    <ul id=\"trees\"></ul>
    <script src=\"trees.js\"></script>
  </body>
</html>
";

const SCRIPT: &str = "const trees = ['Boskoop', 'Gala', 'Elstar'];
const list = document.getElementById('trees');
trees.forEach(kind => {
  const row = document.createElement('li');
  row.textContent = kind;
  list.append(row);
});
console.log('shown', list.children.length);
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("orchard-page");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let script = base.join("trees.js");
    fs::write(&script, SCRIPT).unwrap();
    fs::write(base.join("index.html"), PAGE).unwrap();
    // Windows always has Edge.
    let browser = if cfg!(windows) { "msedge" } else { "chrome" };
    let configuration = json!({
        "type": browser,
        "request": "launch",
        "name": "Orchard",
        "file": "${workspaceFolder}/index.html",
        "runtimeArgs": ["--headless=new"],
        "timeout": 60000,
    });
    let text = json!({"version": "0.2.0", "configurations": [configuration]});
    fs::write(base.join(".vscode/launch.json"), text.to_string()).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![script.into()],
        extensions: vec![],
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
    let printed = |text: &'static str| {
        move |app: &Workbench, _: &App| {
            let lines = app.repl.output();
            lines.iter().any(|line| line.text.contains(text))
        }
    };
    let kind = |wanted: &'static str| {
        move |app: &Workbench, _: &App| {
            let rows = app.debug.value_rows(debug::values::Pane::Variables);
            let row = rows.iter().find(|row| row.item.name == "kind");
            app.debug.status == Status::Paused && row.is_some_and(|row| row.item.value == wanted)
        }
    };

    wait_for!(|app: &Workbench, _: &App| {
        let known = app.debug.debuggers.as_ref();
        known.is_some_and(|list| list.iter().any(|language| language == "html"))
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            let start = Pos {
                line: 4,
                character: 2,
            };
            app.set_selection(app.active, start, start, cx);
        })
        .unwrap();
    draw(cx, "");
    key(cx, "f9");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.len() == 1);
    key(cx, "f5");
    // The configuration of a folder waits for a yes.
    wait_for!(|app: &Workbench, _: &App| app.choices.iter().any(|item| item.title == "Orchard"));
    key(cx, "enter");
    wait_for!(kind("'Boskoop'"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.debug.points[0].binding.verified, Some(true));
        assert_eq!(app.debug.frames[0].line, 5);
    });
    draw(cx, "page-debug");
    key(cx, "f5");
    wait_for!(kind("'Gala'"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.evaluate_in_console("document.title + list.children.length", w, cx)
        })
        .unwrap();
    wait_for!(printed("Orchard1"));
    draw(cx, "page-debug-console");
    // Without the breakpoint the page goes on to its end.
    key(cx, "f9");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.is_empty());
    key(cx, "f5");
    wait_for!(printed("shown 3"));
    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    println!(
        "Verified a page in a browser that stops at a breakpoint, its values, its answers in the console and its end."
    );
}
