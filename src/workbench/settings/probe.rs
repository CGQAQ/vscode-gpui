//! Real extension settings in a disposable two-folder workspace.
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
        "settings":{"[rust]":{"fixtureUi.width":6}}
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
        assert_eq!(page.rows.len(), 6);
        assert!(
            page.rows
                .iter()
                .any(|p| p.help == "Width of the editor ruler.")
        );
    });
    filter(cx, "@lang:rust @id:fixtureUi.width");
    key(cx, "down");
    key(cx, "right");
    key(cx, "right");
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
        assert_eq!(source, "Workspace [rust]");
    });
    key(cx, "enter");
    let value = |cx: &mut AsyncApp, number: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Settings(page) = &app.tabs[app.active] else {
                    panic!()
                };
                page.input.update(cx, |s, cx| s.set_value(number, w, cx));
            })
            .unwrap();
    };
    value(cx, "14");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        assert!(page.notice.contains("Maximum"), "{}", page.notice);
    });
    value(cx, "9");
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
