//! The bundled color themes and file icons in a window without an extension
//! host: lists, previews, what is saved, and what the system decides.
use super::*;
use color_themes::{DETECT, PREFERRED, System, THEME};
use gpui::AsyncApp;

const ICONS: &str = "workbench.iconTheme";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("notes.md"), "# Notes\n\n*text* and `code`\n").unwrap();
    fs::write(root.join("style.css"), "a { color: red }\n").unwrap();
    fs::write(root.join("data.json"), "{ \"key\": [1, true] }\n").unwrap();
    let file = root.join("sample.rs");
    fs::write(
        &file,
        "// A comment\nuse std::fmt;\n\n#[derive(Debug)]\npub struct Point {\n    x: f64,\n}\n\nimpl Point {\n    fn new(x: f64) -> Self {\n        println!(\"at {x}\\n\");\n        Self { x: x * 2.5 }\n    }\n}\n",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: true,
        files: vec![file.into()],
        extensions: vec![],
    }
}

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
    let set = |cx: &mut AsyncApp, name: &str, value: Option<Value>| {
        view.update(cx, |app, cx| {
            app.write_setting(false, &[name], value, cx).unwrap();
        });
        draw(cx, "");
    };
    let saved = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| app.settings.user.get(name).cloned())
    };
    let shown = |cx: &App| cx.global::<theme::Active>().id.clone();
    let has = |id: &'static str| move |_: &Workbench, cx: &App| shown(cx) == id;
    let hint = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.theme_hint());
    let row = |app: &Workbench| app.choices.get(app.selected).map(|row| row.title.clone());

    wait_for!(|app: &Workbench, cx: &App| app.host.is_none()
        && shown(cx) == theme::DARK
        && app.file_icons.has_file(&root.join("notes.md")));
    run(cx, "workbench.action.toggleMaximizedPanel");
    run(cx, "workbench.action.toggleMaximizedPanel");
    draw(cx, "theme-usual");

    // Every theme by its name. Moving through the list shows it at once,
    // and only Enter saves it.
    let themes = view.read_with(cx, |app, _| app.themes.clone());
    assert_eq!(themes.len(), 19);
    run(cx, "theme");
    assert!(hint(cx).starts_with("Select Color Theme (detect"));
    view.read_with(cx, |app, _| {
        assert_eq!(row(app).as_deref(), Some("Dark 2026"));
        let groups: Vec<_> = app
            .choices
            .iter()
            .filter_map(|row| row.group.as_deref())
            .collect();
        assert_eq!(
            groups,
            ["light themes", "dark themes", "high contrast themes"]
        );
        let detail = |ix: usize| app.choices[ix].detail.as_str();
        assert_eq!(
            (detail(0), detail(1)),
            ("Default Light", "Visual Studio Light")
        );
    });
    draw(cx, "theme-list");
    press(cx, "down");
    wait_for!(has("Abyss"));
    assert_eq!(saved(cx, THEME), None);
    press(cx, "escape");
    wait_for!(has(theme::DARK));
    for theme in &themes {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.pick_theme(None, w, cx);
            })
            .unwrap();
        let find = |app: &Workbench| {
            let is = |row: &picker::Choice| app.themes[row.index].id == theme.id;
            app.choices.iter().position(is)
        };
        wait_for!(|app: &Workbench, _: &App| find(app).is_some());
        view.update(cx, |app, cx| {
            app.selected = find(app).unwrap();
            app.choice_focused(cx);
        });
        wait_for!(|_: &Workbench, cx: &App| shown(cx) == theme.id);
        press(cx, "enter");
        wait_for!(|_: &Workbench, cx: &App| shown(cx) == theme.id);
        let name = theme.id.to_lowercase().replace([' ', '+'], "-");
        draw(cx, &format!("theme-{name}"));
        // The usual theme needs no entry.
        let entry = (theme.id != theme::DARK).then(|| json!(theme.id));
        assert_eq!(saved(cx, THEME), entry);
    }

    // High contrast has lines around what other themes fill.
    for (id, name) in [
        (theme::CONTRAST_DARK, "dark"),
        (theme::CONTRAST_LIGHT, "light"),
    ] {
        set(cx, THEME, Some(json!(id)));
        for (command, part) in [
            ("theme", "list"),
            ("extensions", "extensions"),
            ("settings", "settings"),
            ("scm", "changes"),
        ] {
            run(cx, command);
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            draw(cx, &format!("lines-{name}-{part}"));
            press(cx, "escape");
        }
        run(cx, "close");
        run(cx, "explorer");
        view.downgrade()
            .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
            .unwrap();
        press(cx, "cmd-f");
        press(cx, "n");
        draw(cx, &format!("lines-{name}-find"));
        press(cx, "escape");
        if !cfg!(target_os = "macos") {
            press(cx, "alt-v");
            draw(cx, &format!("lines-{name}-menu"));
            press(cx, "escape");
            press(cx, "escape");
        }
    }

    // The list for file icons.
    set(cx, THEME, None);
    run(cx, "workbench.action.selectIconTheme");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 6);
    view.read_with(cx, |app, _| {
        assert_eq!(row(app).as_deref(), Some("Seti (Visual Studio Code)"));
        assert_eq!(app.choices[0].group.as_deref(), Some("file icon themes"));
        assert_eq!(app.choices[0].detail, "Disable File Icons");
    });
    draw(cx, "icons-list");
    press(cx, "up");
    wait_for!(|app: &Workbench, _: &App| app.active_file_icons() == Some("vs-minimal"));
    assert_eq!(saved(cx, ICONS), None);
    press(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.active_file_icons() == Some("vs-seti"));
    for id in [
        "vscode-modern-icons",
        "vscode-modern-color-icons",
        "vs-minimal",
        "vs-seti",
    ] {
        run(cx, "workbench.action.selectIconTheme");
        let entry = |app: &Workbench| {
            let Some(Picker::IconThemes { items, .. }) = &app.picker else {
                return None;
            };
            let is = |row: &picker::Choice| items[row.index].id.as_deref() == Some(id);
            app.choices.iter().position(is)
        };
        wait_for!(|app: &Workbench, _: &App| entry(app).is_some());
        view.update(cx, |app, _| app.selected = entry(app).unwrap());
        press(cx, "enter");
        wait_for!(
            |app: &Workbench, _: &App| app.active_file_icons() == Some(id)
                && app.file_icons.is_ready()
        );
        assert_eq!(saved(cx, ICONS), (id != "vs-seti").then(|| json!(id)));
        view.read_with(cx, |app, _| {
            assert_eq!(app.file_icons.missing(), Vec::<&String>::new(), "{id}")
        });
        draw(cx, "");
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        draw(cx, &format!("icons-{id}"));
    }
    set(cx, ICONS, Some(Value::Null));
    wait_for!(|app: &Workbench, _: &App| app.active_file_icons().is_none());
    draw(cx, "icons-none");
    set(cx, ICONS, None);

    // The system decides about high contrast, and about light and dark if
    // the settings say so. The list then changes that theme.
    let look = |cx: &mut AsyncApp, dark, contrast| {
        view.update(cx, |app, cx| {
            app.system_changed(System { dark, contrast }, cx)
        });
        draw(cx, "");
    };
    look(cx, false, false);
    wait_for!(has(theme::DARK));
    set(cx, DETECT, Some(json!(true)));
    wait_for!(has(theme::LIGHT));
    run(cx, "theme");
    assert_eq!(hint(cx), "Select Color Theme for System Light Mode");
    for letter in ["q", "u", "i", "e", "t"] {
        press(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1);
    press(cx, "enter");
    wait_for!(has("Quiet Light"));
    assert_eq!(saved(cx, PREFERRED[1].1), Some(json!("Quiet Light")));
    assert_eq!(saved(cx, THEME), None);
    look(cx, false, true);
    wait_for!(has(theme::CONTRAST_LIGHT));
    look(cx, true, true);
    wait_for!(has(theme::CONTRAST_DARK));
    set(cx, color_themes::DETECT_CONTRAST, Some(json!(false)));
    wait_for!(has(theme::DARK));

    // Settings from before the themes got their names of today.
    set(cx, DETECT, None);
    let colors = json!({ "[Default Light+]": { "sideBar.background": "#ffede3" } });
    set(cx, "workbench.colorCustomizations", Some(colors));
    set(cx, THEME, Some(json!("Default Light+")));
    wait_for!(
        |_: &Workbench, cx: &App| shown(cx) == "Light+" && theme::palette(cx).sidebar == 0xffede3
    );
    println!(
        "Verified bundled color themes and file icons without a host, their lists, previews and settings, and themes that follow the system."
    );
}
