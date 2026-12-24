//! Color themes with a preview, themes that follow the system, theme files,
//! and the choice between several formatters.
use super::*;
use color_themes::System;
use gpui::AsyncApp;

const DARK: u32 = 0x121314;
const LIGHT: u32 = 0xffffff;
const PAPER: u32 = 0xfffaf0;
const THEME_FILE: &str = r##"{
    // A theme that nobody has installed.
    "type": "dark",
    "colors": { "editor.background": "#102030", "sideBar.background": "#203040" },
    "tokenColors": [{ "scope": "comment", "settings": { "foreground": "#88cc88" } }],
}
"##;

fn formatter(root: &Path, name: &str, code: &str) -> PathBuf {
    let extension = root.with_file_name(name);
    fs::create_dir(&extension).unwrap();
    let info = json!({
        "name": name, "displayName": format!("{name} formatter"), "publisher": "fixture",
        "version": "1.0.0", "engines": {"vscode": "*"}, "main": "./extension.cjs",
        "activationEvents": ["onLanguage:javascript"],
    });
    fs::write(extension.join("package.json"), info.to_string()).unwrap();
    let code = format!(
        "const {{ languages, Range, TextEdit }} = require('vscode');
exports.activate = context => context.subscriptions.push(
  languages.registerDocumentFormattingEditProvider('javascript', {{
    provideDocumentFormattingEdits(doc) {{
      const text = doc.getText();
      return [TextEdit.replace(new Range(doc.positionAt(0), doc.positionAt(text.length)), {code})];
    }},
  }}));"
    );
    fs::write(extension.join("extension.cjs"), code).unwrap();
    extension
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("themes");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("sum.js"), "// Add two numbers.\nlet sum=a+b;\n").unwrap();
    fs::write(base.join("night-color-theme.json"), THEME_FILE).unwrap();
    let paper = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/paper-theme");
    let file = base.join("sum.js");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![
            paper,
            formatter(root, "spaces", "text.replace(/ *([=+]) */g, ' $1 ')"),
            formatter(root, "capitals", "text.toUpperCase()"),
        ],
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
    let base = workspace::canonicalize(root.with_file_name("themes")).unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| app.set_preference(false, key, value, cx));
        draw(cx, "");
    };
    let setting = |cx: &mut AsyncApp, key: &str| {
        view.read_with(cx, |app, _| app.settings.user.get(key).cloned())
    };
    let titles = |cx: &mut AsyncApp| -> Vec<String> {
        view.read_with(cx, |app, _| {
            let group = |row: &Choice| row.group.as_deref().unwrap_or_default().to_owned();
            let rows = app.choices.iter();
            rows.map(|row| format!("{}|{}|{}", group(row), row.title, row.detail))
                .collect()
        })
    };
    let hint = |cx: &mut AsyncApp| -> String {
        view.read_with(cx, |app, _| match &app.picker {
            Some(Picker::Themes) => app.theme_hint().to_owned(),
            picker => picker.as_ref().unwrap().prompt().to_owned(),
        })
    };
    let ask = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let asked = |_: &Workbench, cx: &App| answers::done(cx);
    let shows = |color: u32| move |_: &Workbench, cx: &App| theme::palette(cx).editor == color;
    // Nothing here may ask the registry.
    let searched = |cx: &mut AsyncApp| -> String {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let term = app.gallery.term(cx);
                app.set_extension_query(String::new(), w, cx);
                term
            })
            .unwrap()
    };
    cx.update(|cx| {
        answers::install(cx);
        cx.set_global(modal::MessageProbe::default());
    });
    // The theme of the extension is after the bundled ones.
    wait_for!(|app: &Workbench, _: &App| app.themes.len() == 20 && app.formatters.documents);
    let named = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| {
            app.choices
                .iter()
                .position(|row| row.title == name)
                .unwrap()
        })
    };

    // The list starts at the theme of now and shows each row that is selected.
    key(cx, "cmd-k");
    key(cx, "cmd-t");
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Themes)));
    let rows = titles(cx);
    assert_eq!(rows[0], "light themes|Light 2026|Default Light");
    for row in [
        "|Paper|Code GPUI Paper",
        "dark themes|Dark 2026|Default Dark",
    ] {
        assert!(rows.iter().any(|known| known == row), "{rows:?}");
    }
    let more = "|Install Additional Color Themes...|";
    assert_eq!(rows.last().unwrap(), more);
    assert_eq!(
        hint(cx),
        "Select Color Theme (detect system color mode disabled)"
    );
    let (here, paper) = (named(cx, "Dark 2026"), named(cx, "Paper"));
    assert_eq!(view.read_with(cx, |app, _| app.selected), here);
    for _ in paper..here {
        key(cx, "up");
    }
    wait_for!(shows(PAPER));
    draw(cx, "themes-preview");
    assert_eq!(setting(cx, "workbench.colorTheme"), None);
    write(cx, "editor.tabSize", json!(3));
    assert!(view.read_with(cx, shows(PAPER)));
    key(cx, "escape");
    wait_for!(shows(DARK));
    assert_eq!(setting(cx, "workbench.colorTheme"), None);

    // The two usual themes in a list of their own.
    run(cx, "workbench.action.tryNewDefaultThemes");
    assert_eq!(hint(cx), "Pick a new default theme");
    assert_eq!(
        titles(cx),
        [
            "light themes|Light 2026|Default Light",
            "dark themes|Dark 2026|Default Dark"
        ]
    );
    assert_eq!(
        view.read_with(cx, |app, _| app.choices[app.selected].title.clone()),
        "Dark 2026"
    );
    write(
        cx,
        "workbench.preferredDarkColorTheme",
        json!("Code GPUI Paper"),
    );
    key(cx, "up");
    wait_for!(shows(LIGHT));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
    assert_eq!(
        setting(cx, "workbench.colorTheme"),
        Some(json!("Light 2026"))
    );
    assert_eq!(setting(cx, "workbench.preferredDarkColorTheme"), None);
    write(cx, "workbench.colorTheme", Value::Null);
    run(cx, "workbench.action.tryNewDefaultThemes");
    key(cx, "escape");
    wait_for!(shows(DARK));
    run(cx, "theme");
    assert_eq!(titles(cx).last().unwrap(), more);
    key(cx, "escape");

    // Light and dark take turns, with the themes of the settings.
    run(cx, "workbench.action.toggleLightDarkThemes");
    assert!(view.read_with(cx, shows(LIGHT)));
    assert_eq!(
        setting(cx, "workbench.colorTheme"),
        Some(json!("Light 2026"))
    );
    run(cx, "workbench.action.toggleLightDarkThemes");
    assert!(view.read_with(cx, shows(DARK)));
    // The usual theme needs no entry.
    assert_eq!(setting(cx, "workbench.colorTheme"), None);
    write(cx, "workbench.colorTheme", json!("Default High Contrast"));
    assert!(view.read_with(cx, shows(0)));
    run(cx, "workbench.action.toggleLightDarkThemes");
    assert_eq!(
        setting(cx, "workbench.colorTheme"),
        Some(json!("Default High Contrast Light"))
    );
    write(cx, "workbench.colorTheme", Value::Null);
    assert!(view.read_with(cx, shows(DARK)));
    let light = "workbench.preferredLightColorTheme";
    write(cx, light, json!("Code GPUI Paper"));
    run(cx, "workbench.action.toggleLightDarkThemes");
    assert!(view.read_with(cx, shows(PAPER)));
    run(cx, "workbench.action.toggleLightDarkThemes");
    assert!(view.read_with(cx, shows(DARK)));

    // The system decides.
    let system = |cx: &mut AsyncApp, dark: bool| {
        let contrast = false;
        view.update(cx, |app, cx| {
            app.system_changed(System { dark, contrast }, cx)
        });
        draw(cx, "");
    };
    write(cx, "window.autoDetectColorScheme", json!(true));
    assert!(view.read_with(cx, shows(DARK)));
    system(cx, false);
    assert!(view.read_with(cx, shows(PAPER)));
    run(cx, "theme");
    assert_eq!(hint(cx), "Select Color Theme for System Light Mode");
    let paper = named(cx, "Paper");
    assert_eq!(view.read_with(cx, |app, _| app.selected), paper);
    for _ in 0..paper {
        key(cx, "up");
    }
    key(cx, "enter");
    wait_for!(shows(LIGHT));
    assert_eq!(setting(cx, light), None);
    system(cx, true);
    assert!(view.read_with(cx, shows(DARK)));
    let question = "Cannot toggle between light and dark themes when `window.autoDetectColorScheme` is enabled in settings.";
    ask(cx, question, "Open Settings");
    run(cx, "workbench.action.toggleLightDarkThemes");
    wait_for!(asked);
    wait_for!(|app: &Workbench, _: &App| {
        matches!(&app.tabs[app.active], Tab::Settings(page)
            if page.rows.len() < 5 && page.rows.iter().any(|row| row.key == "window.autoDetectColorScheme"))
    });
    draw(cx, "themes-settings");
    let rows = view.read_with(cx, |app, _| match &app.tabs[app.active] {
        Tab::Settings(page) => (page.rows.iter())
            .position(|row| row.key == "workbench.preferredDarkColorTheme")
            .unwrap(),
        _ => unreachable!(),
    });
    // The first one goes from the search to the list.
    for name in std::iter::repeat_n("down", rows + 1).chain(["enter"]) {
        key(cx, name);
        draw(cx, "");
    }
    assert_eq!(hint(cx), "Select Color Theme for System Dark Mode");
    assert_eq!(titles(cx)[0], "dark themes|Dark 2026|Default Dark");
    for name in ["p", "a", "p", "e", "r", "enter"] {
        key(cx, name);
    }
    wait_for!(shows(PAPER));
    let dark = "workbench.preferredDarkColorTheme";
    assert_eq!(setting(cx, dark), Some(json!("Code GPUI Paper")));
    write(cx, dark, Value::Null);
    write(cx, "window.autoDetectColorScheme", json!(false));

    // A theme file shows its colors before anybody installs it.
    let file = base.join("night-color-theme.json");
    let preview = "codeGPUI.previewThemeFile";
    assert!(view.read_with(cx, |app, _| app.hides_theme_command(preview)));
    view.downgrade()
        .update_in(cx, |app, w, cx| assert!(app.open_file(&file, None, w, cx)))
        .unwrap();
    draw(cx, "");
    assert!(!view.read_with(cx, |app, _| app.hides_theme_command(preview)));
    run(cx, preview);
    wait_for!(shows(0x102030));
    draw(cx, "themes-file");
    let toast = view.read_with(cx, |app, _| app.toast.clone().unwrap().1);
    assert!(toast.starts_with("This is a preview of night-color-theme.json."));
    write(cx, "editor.tabSize", json!(4));
    assert!(view.read_with(cx, shows(0x102030)));
    // The file itself is not in the list.
    run(cx, "theme");
    assert_eq!(titles(cx).len(), 21);
    key(cx, "escape");
    wait_for!(shows(DARK));
    assert!(view.read_with(cx, |app, _| app.toast.is_none()));

    // The colors of now as a new theme file, which works as a theme.
    write(
        cx,
        "workbench.colorCustomizations",
        json!({"editor.background": "#331122"}),
    );
    run(cx, "workbench.action.generateColorTheme");
    wait_for!(|app: &Workbench, _: &App| matches!(
        &app.tabs[app.active], Tab::Virtual(doc) if doc.language == "jsonc"
    ));
    draw(cx, "themes-generated");
    let text = view.read_with(cx, |app, _| match &app.tabs[app.active] {
        Tab::Virtual(doc) => doc.text.clone(),
        _ => unreachable!(),
    });
    for part in [
        "\"type\": \"dark\"",
        "\"editor.background\": \"#331122\"",
        "//\"banner.background\"",
        "\"tokenColors\"",
        "\"foreground\": \"#ff7b72\"",
    ] {
        assert!(text.contains(part), "{part} is missing in {text}");
    }
    write(cx, "workbench.colorCustomizations", json!({}));
    assert!(view.read_with(cx, shows(DARK)));
    run(cx, preview);
    wait_for!(shows(0x331122));
    // Another theme in the settings ends it too.
    write(cx, "workbench.colorTheme", json!("Paper"));
    assert!(view.read_with(cx, shows(PAPER)));
    write(cx, "workbench.colorTheme", json!("Dark 2026"));
    assert!(view.read_with(cx, shows(DARK)));

    // More themes are in the Extensions view.
    run(cx, "workbench.action.browseColorThemesInMarketplace");
    assert_eq!(searched(cx), "category:themes");
    run(cx, "theme");
    for name in ["n", "o", "r", "d"] {
        key(cx, name);
    }
    assert_eq!(titles(cx), [more]);
    key(cx, "enter");
    assert_eq!(searched(cx), "category:themes nord");

    // Two formatters need a default.
    let code = base.join("sum.js");
    view.downgrade()
        .update_in(cx, |app, w, cx| assert!(app.open_file(&code, None, w, cx)))
        .unwrap();
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| app.formatters.documents && !app.formatters.selection);
    let text = |app: &Workbench| app.tabs[app.active].doc().unwrap().text.to_string();
    let configure = if cfg!(windows) {
        "&Configure..."
    } else {
        "Configure..."
    };
    ask(cx, "Configure Default Formatter", configure);
    run(cx, "format");
    wait_for!(asked);
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Extension { .. })));
    assert_eq!(
        hint(cx),
        "Select a default formatter for 'JavaScript' files"
    );
    draw(cx, "themes-default-formatter");
    let pick = |cx: &mut AsyncApp, title: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = app.choices.iter().position(|row| row.title == title);
                app.choose(row.unwrap(), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    pick(cx, "spaces formatter");
    wait_for!(|app: &Workbench, _: &App| text(app).ends_with("let sum = a + b;\n"));
    wait_for!(|app: &Workbench, _: &App| {
        app.settings.user["[javascript]"]["editor.defaultFormatter"] == "fixture.spaces"
    });
    run(cx, "editor.action.formatDocument.multiple");
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Extension { .. })));
    draw(cx, "themes-formatters");
    let mut rows = titles(cx);
    assert_eq!(rows.pop().unwrap(), "|Configure Default Formatter...|");
    rows.sort();
    assert_eq!(
        rows,
        ["|capitals formatter|", "|spaces formatter|(default)"]
    );
    pick(cx, "capitals formatter");
    wait_for!(|app: &Workbench, _: &App| text(app).ends_with("LET SUM = A + B;\n"));

    // And a file without one leads to the extensions that can format it.
    let notes = base.join("notes.txt");
    fs::write(&notes, "a\n").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| assert!(app.open_file(&notes, None, w, cx)))
        .unwrap();
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| !app.formatters.document);
    let install = if cfg!(windows) {
        "&Install Formatter..."
    } else {
        "Install Formatter..."
    };
    let question = "There is no formatter for 'plaintext' files installed.";
    ask(cx, question, install);
    run(cx, "format");
    wait_for!(asked);
    wait_for!(|app: &Workbench, cx: &App| !app.gallery.term(cx).is_empty());
    assert_eq!(searched(cx), "category:formatters plaintext");
    println!(
        "Verified the preview of color themes, light and dark themes by command and by the system, theme files from settings and from the editor, and a default formatter for a language."
    );
}
