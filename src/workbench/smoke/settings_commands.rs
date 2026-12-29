//! The table of contents of the settings and the commands around them.
use super::*;
use crate::workbench::settings::Page;
use gpui::AsyncApp;

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    fn page(app: &Workbench) -> &Page {
        let Some(Tab::Settings(page)) = app.tabs.get(app.active) else {
            panic!("no settings: {}", app.active)
        };
        page
    }
    fn path(app: &Workbench) -> &Path {
        app.tabs[app.active].path().map_or(Path::new(""), |p| p)
    }
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let choose = |cx: &mut AsyncApp, prompt: &str, query: &'static str, count: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert_eq!(app.picker.as_ref().unwrap().prompt(), prompt);
                let input = app.query.clone();
                input.update(cx, |input, cx| input.replace_all(query, w, cx));
            })
            .unwrap();
        draw(cx, "settings-list");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let titles: Vec<_> = app.choices.iter().map(|c| c.title.clone()).collect();
                assert_eq!(app.choices.len(), count, "{titles:?}");
                app.choose(0, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let search = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let filter = page(app).filter.clone();
                filter.update(cx, |input, cx| input.set_value(query, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let keys = |cx: &mut AsyncApp| -> Vec<String> {
        view.read_with(cx, |app, _| {
            page(app).rows.iter().map(|row| row.key.clone()).collect()
        })
    };
    let shown = |cx: &mut AsyncApp| -> Vec<String> {
        view.read_with(cx, |app, _| {
            let entries = page(app).contents.entries.iter();
            entries
                .map(|e| format!("{}{} {}", "-".repeat(e.depth), e.label, e.count))
                .collect()
        })
    };
    let category =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).contents.category.clone());

    wait_for!(|app: &Workbench, _: &App| {
        (app.preferences.iter()).any(|p| p.key == "fixtureUi.width")
    });

    // The first view has the settings that people change most.
    run(cx, "workbench.action.openGlobalSettings");
    assert_eq!(category(cx), "commonlyUsed");
    let common = keys(cx);
    assert_eq!(common[..2], ["editor.fontSize", "editor.formatOnSave"]);
    assert!(common.len() >= 8, "{common:?}");
    draw(cx, "settings-contents");
    press(cx, "tab");
    press(cx, "left");
    press(cx, "down");
    assert_eq!(category(cx), "editor");
    let closed = shown(cx).len();
    press(cx, "right");
    assert!(shown(cx).len() > closed, "{:?}", shown(cx));
    press(cx, "right");
    for _ in 0..4 {
        if category(cx) != "editor/font" {
            press(cx, "down");
        }
    }
    assert_eq!(category(cx), "editor/font");
    draw(cx, "settings-category");
    let font = keys(cx);
    assert!(
        font.iter().all(|key| key.starts_with("editor.font")),
        "{font:?}"
    );
    press(cx, "enter");
    assert!(
        view.downgrade()
            .update_in(cx, |app, w, _| page(app).focus.is_focused(w))
            .unwrap()
    );
    press(cx, "escape");
    press(cx, "left");
    assert_eq!(category(cx), "editor");

    // A search has all categories again and counts what it finds.
    search(cx, "fixture");
    assert_eq!(category(cx), "");
    let found = shown(cx);
    assert!(found.contains(&"Extensions 8".to_owned()), "{found:?}");
    assert!(found.contains(&"-Measurements 8".to_owned()), "{found:?}");
    draw(cx, "settings-search");
    let set = |cx: &mut AsyncApp, value: &'static str| {
        view.update(cx, |app, cx| {
            let key = "workbench.settings.settingsSearchTocBehavior";
            app.write_preference(false, key, json!(value), cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    set(cx, "hide");
    draw(cx, "settings-search-hidden");
    assert!(!view.read_with(cx, |app, _| page(app).contents.shown));
    set(cx, "filter");
    assert!(view.read_with(cx, |app, _| page(app).contents.shown));
    search(cx, "");
    assert_eq!(category(cx), "");

    // A narrow editor only has room for the list.
    run(cx, "secondary");
    draw(cx, "settings-narrow");
    assert!(!view.read_with(cx, |app, _| page(app).contents.shown));
    run(cx, "secondary");
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| page(app).contents.shown));

    // The scopes have their own commands.
    let scope = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).scope.clone());
    run(cx, "workbench.action.openWorkspaceSettings");
    assert_eq!(scope(cx), settings::Scope::Workspace);
    let other = workspace::canonicalize(root.with_file_name("other")).unwrap();
    run(cx, "workbench.action.openFolderSettings");
    choose(cx, "Select workspace folder", "web", 1);
    assert_eq!(scope(cx), settings::Scope::Folder(other.clone()));
    let file = other.join(".vscode/settings.json");
    assert!(!file.exists());
    run(cx, "workbench.action.openFolderSettingsFile");
    choose(cx, "Select workspace folder", "web", 1);
    assert_eq!(fs::read_to_string(&file).unwrap(), "{\n}\n");
    wait_for!(|app: &Workbench, _: &App| path(app).ends_with("other/.vscode/settings.json"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let root = app.workspace.project.folders[0].path.clone();
            let action = menus::ExplorerAction::Settings(root);
            app.explorer_action(&action, w, cx);
        })
        .unwrap();
    draw(cx, "settings-folder");
    assert!(matches!(scope(cx), settings::Scope::Folder(path) if path != other));

    // A language, and the settings for accessibility.
    run(cx, "workbench.action.openGlobalSettings");
    run(cx, "workbench.action.configureLanguageBasedSettings");
    choose(cx, "Select Language", "rust", 1);
    let query = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| page(app).filter.read(cx).value().to_string())
    };
    assert_eq!(query(cx), "@lang:rust");
    assert_eq!(
        view.read_with(cx, |app, _| page(app).language.clone()),
        "rust"
    );
    draw(cx, "settings-language");
    run(cx, "workbench.action.openAccessibilitySettings");
    assert_eq!(query(cx), "@tag:accessibility");
    let found = keys(cx);
    let own = |key: &&String| !key.starts_with("accessibility.");
    let others: Vec<_> = found.iter().filter(own).collect();
    let expected = [
        "editor.accessibilitySupport",
        "editor.ariaLabel",
        "editor.screenReaderAnnounceInlineSuggestion",
        "workbench.reduceMotion",
        "window.zoomLevel",
        "window.zoomPerWindow",
        "terminal.integrated.focusAfterRun",
        "terminal.integrated.minimumContrastRatio",
    ];
    assert_eq!(others, expected);
    assert!(found.len() > 25, "{found:?}");

    // The entries of an object can be changed by commands.
    search(cx, "@id:files.exclude");
    press(cx, "tab");
    press(cx, "enter");
    let entry = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let draft = page(app).draft.as_ref().unwrap();
            let list = draft.collection.as_ref().unwrap();
            let rows = list.rows(&draft.item).0;
            (rows[0].value.clone().unwrap(), rows[0].local, list.typing())
        })
    };
    assert_eq!(entry(cx), (json!(true), false, false));
    run(cx, "workbench.action.resetListItem");
    assert_eq!(entry(cx).0, true);
    run(cx, "workbench.action.editListItem");
    press(cx, "down");
    press(cx, "enter");
    assert_eq!(entry(cx), (json!(false), true, false));
    draw(cx, "settings-item");
    run(cx, "workbench.action.resetListItem");
    assert_eq!(entry(cx), (json!(true), false, false));
    press(cx, "escape");
    search(cx, "");

    // Documents with the defaults cannot be changed.
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let Some(Tab::Virtual(doc)) = app.tabs.get(app.active) else {
                panic!("no document")
            };
            assert!(!doc.writable && doc.editor.read(cx).value() == doc.text);
            doc.text.to_string()
        })
    };
    run(cx, "workbench.action.openRawDefaultSettings");
    draw(cx, "settings-defaults");
    let defaults = text(cx);
    press(cx, "x");
    assert_eq!(text(cx), defaults);
    assert!(
        defaults.contains("\t\"editor.tabSize\": 4,\n"),
        "{defaults}"
    );
    assert!(
        defaults.contains("\t\"fixtureUi.width\": 4,\n"),
        "{defaults}"
    );
    let tabs = view.read_with(cx, |app, _| app.tabs.len());
    run(cx, "workbench.action.openRawDefaultSettings");
    assert_eq!(view.read_with(cx, |app, _| app.tabs.len()), tabs);
    run(cx, "workbench.action.openDefaultKeybindingsFile");
    draw(cx, "settings-default-keys");
    let defaults = text(cx);
    assert!(defaults.contains("\"command\": \"workbench.action.files.save\" }"));
    assert!(defaults.contains("\n// - workbench.action.openFolderSettings\n"));

    // A shortcut is recorded and becomes a rule in the file.
    run(cx, "keybindings");
    wait_for!(|app: &Workbench, _: &App| path(app).ends_with("keybindings.json"));
    draw(cx, "settings-keys");
    let source = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().text.to_string()
        })
    };
    let recording =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.contributions.define.is_some());
    let before = source(cx);
    assert!(before.starts_with("// Place your key bindings in this file"));
    press(cx, "cmd-k");
    press(cx, "cmd-k");
    assert!(recording(cx));
    press(cx, "cmd-k");
    press(cx, "escape");
    assert!(recording(cx));
    press(cx, "escape");
    assert!(!recording(cx) && source(cx) == before);
    run(cx, "editor.action.defineKeybinding");
    press(cx, "ctrl-alt-j");
    press(cx, "ctrl-alt-l");
    draw(cx, "settings-define");
    press(cx, "enter");
    draw(cx, "settings-defined");
    assert!(!recording(cx));
    let after = source(cx);
    assert!(
        after.contains("\"key\": \"ctrl+alt+j ctrl+alt+l\",\n"),
        "{after}"
    );
    let selected = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            let ranges = state.selections();
            state.text().to_string()[ranges[0].0.clone()].to_owned()
        })
    };
    assert_eq!(selected(cx), "commandId");
    press(cx, "tab");
    assert_eq!(selected(cx), "editorTextFocus");
    run(cx, "revert");
    println!(
        "Verified the categories of the settings, their search, the commands for scopes, languages, accessibility and list items, the documents with all defaults, and a recorded shortcut."
    );
}
