//! The folder of an extension starts without a configuration, in a window of
//! its own. A breakpoint stops the extension there, also after a new start. With
//! a configuration, a page of the extension stops as well.
use super::*;
use gpui::AsyncApp;
use host::debug::Status;

const CODE: &str = "const vscode = require('vscode');

exports.activate = context => {
  const { extensionMode } = context;
  const born = Date.now();
  console.log('hatched in mode', extensionMode, born, vscode.version);
  if (!process.env.NEST_PAGE) return;
  const { webview } = vscode.window.createWebviewPanel('nest', 'Nest', 1, { enableScripts: true });
  const script = webview.asWebviewUri(vscode.Uri.joinPath(context.extensionUri, 'page.js'));
  webview.html = `<!doctype html><title>Eggs</title><script src=\"${script}\"></script>`;
};
";

const PAGE: &str = "(() => {
  const eggs = 3;
  console.log('laid', eggs);
})();
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("nest");
    fs::create_dir_all(&base).unwrap();
    let about = json!({
        "name": "nest", "publisher": "local", "version": "1.0.0", "main": "./extension.js",
        "engines": {"vscode": "^1.100.0"}, "activationEvents": ["onStartupFinished"],
    });
    fs::write(base.join("package.json"), about.to_string()).unwrap();
    let script = base.join("extension.js");
    fs::write(&script, CODE).unwrap();
    fs::write(base.join("page.js"), PAGE).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![script.into()],
        extensions: vec![],
    }
}

/// The value of a variable in the open scopes.
fn value(app: &Workbench, name: &str) -> Option<String> {
    let rows = app.debug.value_rows(debug::values::Pane::Variables);
    let row = rows.iter().find(|row| row.item.name == name)?;
    Some(row.item.value.clone())
}

pub(super) async fn exercise(
    root: &Path,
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
    wait_for!(|app: &Workbench, _: &App| {
        let runs = app.debug.debuggers.as_ref();
        runs.is_some_and(|list| list.iter().any(|language| language == "javascript"))
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            let start = Pos {
                line: 5,
                character: 2,
            };
            app.set_selection(app.active, start, start, cx);
        })
        .unwrap();
    draw(cx, "");
    key(cx, "f9");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.len() == 1);
    key(cx, "f5");
    let stopped = |app: &Workbench, _: &App| {
        let top = app.debug.frames.first();
        app.debug.status == Status::Paused
            && top.is_some_and(|frame| frame.line == 6)
            && value(app, "born").is_some()
    };
    wait_for!(stopped);
    let first = view.read_with(cx, |app, _| {
        assert_eq!(value(app, "extensionMode").as_deref(), Some("2"));
        value(app, "born")
    });
    // The window has the profile of this one, and a list of its own.
    let data = match std::env::var_os("CODE_GPUI_DATA_DIR") {
        Some(data) => PathBuf::from(data),
        None => root.with_file_name("smoke-state"),
    };
    assert!(data.join("development").is_dir());
    draw(cx, "extension-debug");
    key(cx, "ctrl-shift-f5");
    wait_for!(|app: &Workbench, cx: &App| stopped(app, cx) && value(app, "born") != first);
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        let mut lines = app.repl.output().iter();
        lines.any(|line| line.text.contains("hatched in mode 2"))
    });
    draw(cx, "extension-debug-printed");
    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    // WebKit has nothing for debuggers.
    if !cfg!(target_os = "macos") {
        let base = root.with_file_name("nest");
        fs::create_dir_all(base.join(".vscode")).unwrap();
        let configuration = json!({
            "type": "extensionHost",
            "request": "launch",
            "name": "Nest",
            "args": ["--extensionDevelopmentPath=${workspaceFolder}"],
            "env": {"NEST_PAGE": "1"},
            "debugWebviews": true,
        });
        let text = json!({"version": "0.2.0", "configurations": [configuration]});
        fs::write(base.join(".vscode/launch.json"), text.to_string()).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.refresh_launch();
                app.focus_editor(w, cx);
            })
            .unwrap();
        key(cx, "f9");
        wait_for!(|app: &Workbench, _: &App| app.debug.points.is_empty());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let at = Pos {
                    line: 2,
                    character: 2,
                };
                assert!(app.open_file(&base.join("page.js"), Some(at), w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
        key(cx, "f9");
        wait_for!(|app: &Workbench, _: &App| app.debug.points.len() == 1);
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| {
            app.debug.status == Status::Paused && value(app, "eggs").as_deref() == Some("3")
        });
        draw(cx, "extension-debug-page");
        key(cx, "f5");
        wait_for!(|app: &Workbench, _: &App| {
            let mut lines = app.repl.output().iter();
            lines.any(|line| line.text.contains("laid 3"))
        });
        key(cx, "shift-f5");
        wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    }
    println!(
        "Verified an extension that is debugged in a window of its own without a configuration, a new start of that window, its end, and a page of the extension that stops at a breakpoint."
    );
}
