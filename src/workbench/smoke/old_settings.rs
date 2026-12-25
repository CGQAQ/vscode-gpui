//! Settings with the names and values of earlier versions count, and the
//! user's own file gets the ones of today. A folder decides about its local
//! history, and an editor of a language about its folds.
use super::*;
use gpui::AsyncApp;

const OLD: &str = "{
    // Long lines
    \"editor.wordWrap\": true, // wrap
    \"zenMode.hideTabs\": true,
    \"[markdown]\": { \"editor.renderIndentGuides\": false, \"editor.folding\": false },
    \"workbench.localHistory.enabled\": false,
    \"workbench.localHistory.maxFileSize\": 1
}
";

const FOLDER: &str = "{
    \"editor.autoClosingBrackets\": false,
    \"workbench.localHistory.enabled\": true,
    \"workbench.localHistory.maxFileSize\": 64
}
";

fn base(root: &Path) -> PathBuf {
    root.with_file_name("old-settings")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = base(root);
    fs::create_dir_all(base.join(".vscode")).unwrap();
    fs::write(base.join(".vscode/settings.json"), FOLDER).unwrap();
    fs::write(base.join("a.md"), "# One\n\nText\n\n# Two\n\nText\n").unwrap();
    Launch {
        files: vec![base.join("a.md").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = base(root);
    let notes = base.join("a.md");
    let user = view.read_with(cx, |app, _| {
        let files = app.user_files().unwrap();
        files.all().next().unwrap().to_owned()
    });
    let type_into = |cx: &mut AsyncApp, path: &Path, text: &str| {
        view.downgrade()
            .update_here(cx, |app, w, cx| {
                app.open_file(path, None, w, cx);
                let ix = app.index(path).unwrap();
                let editor = app.tabs[ix].editor().unwrap().clone();
                editor.update(cx, |editor, cx| editor.replace_all(text, w, cx));
                app.changed(ix, w, cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let renew = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| app.watch_project_settings(cx));
        draw(cx, "");
    };

    // They count as soon as they are written, also those of a folder.
    fs::create_dir_all(user.parent().unwrap()).unwrap();
    fs::write(&user, OLD).unwrap();
    wait_for!(|app: &Workbench, _: &App| { app.settings.get("editor.wordWrap", "") == "on" });
    view.read_with(cx, |app, _| {
        let at = |key, language| app.settings.at(Some(&notes), key, language);
        assert_eq!(at("editor.guides.indentation", "markdown"), false);
        assert_ne!(at("editor.guides.indentation", "rust"), false);
        assert_eq!(at("editor.autoClosingBrackets", ""), "never");
        assert_eq!(at("zenMode.showTabs", ""), "single");
    });

    // Edits that aren't saved come first.
    let real = workspace::canonicalize(&user).unwrap();
    type_into(cx, &real, &format!("// Mine\n{OLD}"));
    renew(cx);
    assert_eq!(fs::read_to_string(&user).unwrap(), OLD);
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| {
        let ix = app.index(&real).unwrap();
        !app.tabs[ix].dirty()
    });
    // The next start writes today's names and values, and nothing else.
    renew(cx);
    let text = fs::read_to_string(&user).unwrap();
    for part in [
        "// Mine\n{\n    // Long lines\n    \"editor.wordWrap\": \"on\", // wrap\n",
        "\"zenMode.showTabs\": \"single\"",
        "\"editor.guides.indentation\": false",
        "\"workbench.localHistory.maxFileSize\": 1",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("hideTabs") && !text.contains("renderIndentGuides"));
    // The files of a folder belong to others, too.
    let folder = fs::read_to_string(base.join(".vscode/settings.json")).unwrap();
    assert_eq!(folder, FOLDER);
    wait_for!(|app: &Workbench, cx: &App| {
        let ix = app.index(&real).unwrap();
        app.tabs[ix].editor().unwrap().read(cx).value() == text.as_str()
    });
    draw(cx, "old-settings-file");

    // The folder keeps what the user's settings leave out.
    let long = format!("# One\n\n{}\n", "Text ".repeat(600));
    type_into(cx, &notes, &long);
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| {
        let entries = app.history_for(&notes).unwrap().entries(&notes);
        entries.is_ok_and(|all| !all.is_empty())
    });
    println!(
        "Verified settings with old names and values, their new ones in the file of the user, and local history that a folder turns on."
    );
}
