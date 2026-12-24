//! Real extension settings in a disposable two-folder workspace.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use gpui::AsyncApp;

pub(in crate::workbench) static PROFILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub(in crate::workbench) fn launch(root: &Path, file: &Path) -> Launch {
    PROFILE.set(root.with_file_name("setting-profile")).unwrap();
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::create_dir_all(root.with_file_name("other")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        r#"{
        // Keep folder preferences
        "fixtureUi.width":8, "[rust]":{"editor.tabSize":2,},
    }"#,
    )
    .unwrap();
    let path = root.with_file_name("Settings.code-workspace");
    fs::write(
        &path,
        r#"{
        "folders":[{"path":"hello-world", "name":"API"}, {"path":"other", "name":"Web"}],
        "settings":{"[rust][go]":{"fixtureUi.width":6}, "[go]":{"fixtureUi.width":5}}
    }"#,
    )
    .unwrap();
    Launch::from_args([
        path.into_os_string(),
        file.to_owned().into_os_string(),
        "--extension".into(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("host/test/setting-ui-fixture")
            .into_os_string(),
    ])
    .unwrap()
}

pub(in crate::workbench) fn edit(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    key(cx, "cmd-,");
    let filter = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Settings(page) = &app.tabs[app.active] else {
                    panic!("Settings did not open")
                };
                page.filter.update(cx, |s, cx| s.set_value(query, w, cx));
            })
            .unwrap();
    };
    filter(cx, "@ext:fixture.setting-ui");
    draw(cx, "extension-settings");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert_eq!(page.rows.len(), 8);
        assert!(
            page.rows
                .iter()
                .any(|p| p.help == "Width of the editor ruler.")
        );
    });
    filter(cx, "@lang:rust @id:fixtureUi.width");
    key(cx, "down");
    key(cx, "alt-right");
    key(cx, "alt-right");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert_eq!(
            page.scope,
            Scope::Folder(app.workspace.project.folders[0].path.clone())
        );
        let (value, source) =
            page.scope
                .effective(&app.settings, &page.rows[0], "rust", &app.workspace.project);
        assert_eq!(*value, 6);
        assert_eq!(source, "Workspace [rust][go]");
    });
    key(cx, "enter");
    value(view, cx, "14");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert!(page.notice.contains("Maximum"), "{}", page.notice);
    });
    value(view, cx, "9");
    key(cx, "enter");
    draw(cx, "extension-settings-folder");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert_eq!(
            page.scope.slot(&app.settings, "fixtureUi.width", "rust"),
            Some(&json!(9)),
            "{}",
            page.notice
        );
    });
}

fn value(view: &Entity<Workbench>, cx: &mut AsyncApp, number: &'static str) {
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let Tab::Settings(page) = &app.tabs[app.active] else {
                panic!()
            };
            page.input.update(cx, |s, cx| s.set_value(number, w, cx));
        })
        .unwrap();
}

pub(in crate::workbench) fn collections(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let choose = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Settings(page) = &app.tabs[app.active] else {
                    panic!()
                };
                assert!(page.draft.is_none(), "{}", page.notice);
                assert_eq!(page.scope, Scope::Workspace);
                w.focus(&page.focus, cx);
                page.filter.update(cx, |s, cx| s.set_value(query, w, cx));
            })
            .unwrap();
        key(cx, "enter");
    };
    let save = |cx: &mut AsyncApp, setting: &str, expected: Value| {
        key(cx, "cmd-enter");
        view.read_with(cx, |app, _| {
            let Tab::Settings(page) = &app.tabs[app.active] else {
                panic!()
            };
            assert!(page.draft.is_none(), "{}", page.notice);
            assert_eq!(page.scope.slot(&app.settings, setting, ""), Some(&expected));
        });
    };
    choose(cx, "@id:fixtureUi.colors");
    key(cx, "a");
    value(view, cx, "green");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert!(page.notice.contains("unique"), "{}", page.notice);
    });
    value(view, cx, "blue");
    key(cx, "enter");
    draw(cx, "extension-settings-list");
    save(cx, "fixtureUi.colors", json!(["green", "blue"]));
    choose(cx, "@id:fixtureUi.layout");
    key(cx, "enter");
    key(cx, "right");
    key(cx, "enter");
    draw(cx, "extension-settings-object");
    save(cx, "fixtureUi.layout", json!({"mode":"em"}));
    // A text with several lines, and a setting that no folder can have.
    choose(cx, "@id:fixtureUi.note");
    let lines = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Settings(page) = &app.tabs[app.active] else {
                    panic!()
                };
                page.lines.update(cx, |s, cx| s.set_value(text, w, cx));
            })
            .unwrap();
    };
    lines(cx, "Oak");
    key(cx, "cmd-enter");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert!(page.notice.contains("small letters"), "{}", page.notice);
    });
    lines(cx, "oak\nelm");
    draw(cx, "extension-settings-lines");
    save(cx, "fixtureUi.note", json!("oak\nelm"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let Tab::Settings(page) = &app.tabs[app.active] else {
                panic!()
            };
            let query = "@id:fixtureUi.opacity";
            page.filter.update(cx, |s, cx| s.set_value(query, w, cx));
        })
        .unwrap();
    draw(cx, "extension-settings-scope");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert!(page.rows.is_empty());
    });
    choose(cx, "@id:files.exclude");
    key(cx, "a");
    value(view, cx, "**/cache/*.tmp");
    key(cx, "enter");
    key(cx, "enter");
    draw(cx, "extension-settings-map");
    save(cx, "files.exclude", json!({"**/cache/*.tmp":true}));
    key(cx, "delete");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        assert!(app.settings.workspace.get("files.exclude").is_none());
    });
}

pub(in crate::workbench) fn reset(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    key(cx, "delete");
    key(cx, "escape");
    key(cx, "delete");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        let file = app.workspace.project.folders[0]
            .path
            .join(".vscode/settings.json");
        let raw = fs::read_to_string(&file).unwrap();
        assert!(raw.contains("// Keep folder preferences"));
        assert_eq!(
            jsonc(&raw).unwrap(),
            json!({"fixtureUi.width":8,"[rust]":{"editor.tabSize":2}})
        );
    });
}

pub(in crate::workbench) fn edit_group(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    key(cx, "alt-left");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let Tab::Settings(page) = &app.tabs[app.active] else {
                panic!()
            };
            assert_eq!(page.scope, Scope::Workspace);
            assert_eq!(page.groups, ["[rust][go]"]);
            page.filter.update(cx, |s, cx| {
                s.set_value("@modified @lang:[go][rust] @id:fixtureUi.width", w, cx)
            });
        })
        .unwrap();
    draw(cx, "extension-settings-group");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert_eq!(page.language, "[rust][go]");
        assert_eq!(page.rows.len(), 1);
    });
    key(cx, "enter");
    draw(cx, "extension-settings-group-edit");
    value(view, cx, "10");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.get("fixtureUi.width", "rust"), 10);
        assert_eq!(app.settings.get("fixtureUi.width", "go"), 5);
    });
}

pub(in crate::workbench) fn reset_group(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    key(cx, "delete");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert!(page.rows.is_empty(), "{}", page.notice);
        let project = &app.workspace.project;
        let original = fs::read_to_string(project.file.as_ref().unwrap()).unwrap();
        let workspace = jsonc(&original).unwrap();
        assert_eq!(workspace["folders"][0]["name"], "API");
        assert_eq!(
            workspace["settings"],
            json!({"[rust][go]":{}, "[go]":{"fixtureUi.width":5}})
        );
        let folder = &project.folders[0].path;
        assert_eq!(app.settings.at(Some(folder), "fixtureUi.width", "rust"), 8);
        assert_eq!(app.settings.at(Some(folder), "fixtureUi.width", "go"), 5);
    });
}
