//! Settings and shortcuts as JSON, with their defaults, and key mappings.
use super::*;
use crate::workbench::{menus::shortcuts::inspect, settings::Page};
use gpui::AsyncApp;

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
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
    fn file(app: &Workbench) -> &str {
        let path = app.tabs[app.active].path();
        path.and_then(|path| path.to_str()).unwrap_or_default()
    }
    let run = |cx: &mut AsyncApp, id: &'static str, arg: Value| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                if !app.native_command(id, &arg, w, cx) {
                    app.command(&Cmd(id), w, cx);
                }
            })
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let choose = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = app.query.clone();
                input.update(cx, |input, cx| input.replace_all(query, w, cx));
            })
            .unwrap();
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |app, w, cx| app.choose(0, w, cx))
            .unwrap();
        draw(cx, "");
    };
    // The text before and behind the cursor.
    let around = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            let (text, at) = (state.text().to_string(), state.cursor());
            (text[..at].to_owned(), text[at..].to_owned())
        })
    };
    wait_for!(|app: &Workbench, _: &App| {
        (app.preferences.iter()).any(|p| p.key == "fixtureUi.width")
    });

    // Advanced settings wait until somebody asks for them.
    let found = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("settings"), w, cx);
                let filter = page(app).filter.clone();
                filter.update(cx, |input, cx| input.set_value(query, w, cx));
            })
            .unwrap();
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let names = page(app).rows.iter().map(|row| row.key.clone());
            names.collect::<Vec<_>>()
        })
    };
    let advanced = "editor.suggest.reopenOnDelete";
    // Others have two of the words in their names.
    let others = found(cx, "reopen on delete");
    assert!(!others.iter().any(|name| name == advanced), "{others:?}");
    let experts = found(cx, "@tag:advanced");
    assert!(experts.iter().any(|name| name == advanced), "{experts:?}");
    assert_eq!(found(cx, advanced), [advanced]);
    set(
        cx,
        "workbench.settings.alwaysShowAdvancedSettings",
        json!(true),
    );
    assert_eq!(found(cx, "reopen on delete"), [advanced]);

    // The JSON files take the place of the page.
    set(cx, "workbench.settings.editor", json!("json"));
    run(cx, "settings", Value::Null);
    wait_for!(|app: &Workbench, _: &App| file(app).ends_with("settings.json"));
    let user = view.read_with(cx, |app, _| file(app).to_owned());
    run(
        cx,
        "workbench.action.openWorkspaceSettings",
        json!({"query": "@id:fixtureUi.width"}),
    );
    wait_for!(|app: &Workbench, _: &App| file(app).ends_with("Settings.code-workspace"));
    run(cx, "workbench.action.openSettings2", Value::Null);
    view.read_with(cx, |app, _| assert!(!page(app).rows.is_empty()));
    run(
        cx,
        "workbench.action.openSettings",
        json!({"query": "editor.tabSize"}),
    );
    view.read_with(cx, |app, cx| {
        assert_eq!(page(app).filter.read(cx).value(), "editor.tabSize");
    });

    // A language gets its own part, with the cursor inside.
    run(
        cx,
        "workbench.action.configureLanguageBasedSettings",
        Value::Null,
    );
    choose(cx, "rust");
    wait_for!(|app: &Workbench, _: &App| file(app) == user);
    draw(cx, "settings-files-language");
    let (before, after) = around(cx);
    assert!(before.ends_with("\"[rust]\": {"), "{before}|{after}");
    assert!(after.starts_with('}'), "{before}|{after}");
    run(
        cx,
        "workbench.action.openSettingsJson",
        json!({"revealSetting": {"key": "workbench.settings.editor"}}),
    );
    let (_, after) = around(cx);
    assert!(
        after.starts_with("\"workbench.settings.editor\": \"json\""),
        "{after}"
    );
    run(cx, "undo", Value::Null);
    run(cx, "close", Value::Null);

    // The defaults are beside the file.
    let sides = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let shown = (0..app.groups.len()).filter_map(|group| app.groups.selected(group));
            shown
                .map(|ix| app.tabs[ix].title().to_owned())
                .collect::<Vec<_>>()
        })
    };
    set(cx, "workbench.settings.openDefaultSettings", json!(true));
    run(cx, "settings", Value::Null);
    draw(cx, "settings-files-defaults");
    let halved = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            assert!(app.half(app.active).is_some());
        });
    };
    assert_eq!(sides(cx), ["settings.json"]);
    halved(cx);
    run(cx, "settings", Value::Null);
    assert_eq!(sides(cx), ["settings.json"]);
    halved(cx);
    set(cx, "workbench.settings.openDefaultKeybindings", json!(true));
    run(cx, "keybindings", Value::Null);
    draw(cx, "settings-files-keys");
    let shown = sides(cx);
    assert!(
        shown.contains(&"Default Keybindings".to_owned()),
        "{shown:?}"
    );
    view.read_with(cx, |app, _| {
        assert!(file(app).ends_with("keybindings.json"));
    });

    // What the keyboard says.
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert!(doc.path.is_none());
            doc.text.to_string()
        })
    };
    run(cx, inspect::TEXT, Value::Null);
    draw(cx, "settings-files-keyboard");
    let shown = text(cx);
    assert!(shown.starts_with("Layout info:\n{"), "{shown}");
    assert!(shown.contains("\nDefault Resolved Keybindings (unique only):\n"));
    assert!(shown.contains("\nUser Resolved Keybindings (unique only):"));
    assert!(shown.contains("\nRaw mapping:\n{") && shown.contains(" => "));
    run(cx, inspect::JSON, Value::Null);
    let shown: Value = serde_json::from_str(&text(cx)).unwrap();
    assert!(shown["layout"]["id"].is_string() && shown["rawMapping"].is_object());
    println!(
        "Verified advanced settings, settings and shortcuts as JSON files beside their defaults, a part for a language, and key mappings."
    );
}
