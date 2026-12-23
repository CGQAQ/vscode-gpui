//! Writing an extension: the manifest with suggestions and problems from the
//! schema and the checks of VS Code. The message of a commit has its colors
//! and folds, also from a built-in extension.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::RopeExt;

const MANIFEST: &str = r#"{
  "name": "sample",
  "publisher": "gpui",
  "version": "1.0.0",
  "engines": { "vscode": "^1.100.0" },
  "icon": "picture.svg",
  "contributes": {
    "commands": [{ "command": "sample.run", "title": 5 }],
    "menus": {
      "editor/title": [{ "command": "sample.run", "when": "isWindows && (isMac" }]
    },

  }
}
"#;
const MESSAGE: &str = "Say what this does\n\nWith a reason.\n\n# Please enter the commit message for your changes.\n# Changes to be committed:\n#\tmodified:   a.txt\ndiff --git a/a.txt b/a.txt\n@@ -1 +1 @@\n-one\n+two\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("sample");
    fs::create_dir_all(&base).unwrap();
    let manifest = base.join("package.json");
    fs::write(&manifest, MANIFEST).unwrap();
    fs::write(base.join("COMMIT_EDITMSG"), MESSAGE).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![manifest.into()],
        extensions: vec![],
    }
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
    macro_rules! settle {
        () => {
            for _ in 0..15 {
                draw(cx, "");
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
        };
    }
    let has = |app: &Workbench, text: &str| app.problems.iter().any(|p| p.message.contains(text));
    wait_for!(|app: &Workbench, _: &App| {
        has(app, "SVGs are not a valid")
            && has(app, "Expected \"string\"")
            && has(app, "Error parsing the when-clause")
    });

    // The empty line inside "contributes".
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            let editor = app.tabs[app.active].doc().unwrap().editor.clone();
            editor.update(cx, |state, cx| {
                let at = state.text().line_start_offset(11);
                state.set_selected_range(at..at, cx);
            });
        })
        .unwrap();
    key(cx, "\"");
    key(cx, "v");
    key(cx, "i");
    wait_for!(|app: &Workbench, _: &App| {
        let found = suggested(app);
        ["viewsContainers", "views", "viewsWelcome"]
            .iter()
            .all(|name| found.contains(name))
    });
    settle!();
    draw(cx, "extension-manifest");
    key(cx, "escape");

    let message = root.with_file_name("sample").join("COMMIT_EDITMSG");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&message, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.language() == "git-commit")
    });
    settle!();
    draw(cx, "commit-message");
    println!(
        "Verified suggestions and problems in the manifest of an extension, and the language of commit messages."
    );
}
