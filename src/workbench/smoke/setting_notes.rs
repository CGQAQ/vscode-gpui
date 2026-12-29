//! The words beside the name of a setting: where else it is changed, who
//! changed its default, and whether it counts. Links go to these places.
use super::{every_menu_probe::place_of, *};
use gpui::AsyncApp;
use settings::{Page, Scope, places::Notes};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notes");
    let (folder, extension) = (base.join("app"), base.join("extension"));
    fs::create_dir_all(folder.join(".vscode")).unwrap();
    fs::create_dir_all(&extension).unwrap();
    let own = json!({
        "editor.tabSize": 2, "editor.wordWrap": "on", "[python]": {"editor.wordWrap": "off"},
    });
    fs::write(folder.join(".vscode/settings.json"), own.to_string()).unwrap();
    let file = folder.join("a.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let manifest = json!({
        "name": "tidy", "displayName": "Tidy Rows", "publisher": "local", "version": "1.0.0",
        "engines": {"vscode": "*"},
        "contributes": {"configurationDefaults": {
            "editor.minimap.enabled": false, "[rust]": {"editor.wordWrap": "bounded"},
        }},
    });
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    Launch {
        project: workspace::Project::open(vec![folder]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

fn page(app: &Workbench) -> &Page {
    let Some(Tab::Settings(page)) = app.tabs.get(app.active) else {
        panic!("no settings: {}", app.active)
    };
    page
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let search = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_settings(Some(query), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // The notes of the only setting that is found.
    let notes = |cx: &mut AsyncApp| -> Notes {
        view.read_with(cx, |app, _| {
            let page = page(app);
            assert_eq!(page.rows.len(), 1, "{:?}", page.rows.len());
            app.setting_notes(page, &page.rows[0])
        })
    };
    let set = |cx: &mut AsyncApp, key: &'static str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
            app.refresh_preferences(cx);
        });
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &str| {
        let at = place_of(name, || draw(cx, "")).unwrap_or_else(|| panic!("no {name}"));
        click(cx, at.x.into(), at.y.into());
        draw(cx, "");
    };
    // Where the page is, and what it looks for.
    let place = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let page = page(app);
            (
                page.scope.clone(),
                page.filter.read(cx).value().to_string(),
                page.rows.len(),
            )
        })
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.default_sources
            .get("editor.minimap.enabled")
            .is_some_and(|names| *names == json!(["Tidy Rows"]))
    });

    // The folder changes it, and then the user as well.
    search(cx, "@id:editor.tabSize");
    assert_eq!(
        notes(cx).spoken().split(". ").next(),
        Some("Modified in Workspace")
    );
    set(cx, "editor.tabSize", json!(3));
    assert_eq!(notes(cx).elsewhere(), Some("Also modified elsewhere"));

    // One place is in the note. It leads to the page of the folder and back.
    search(cx, "@id:editor.wordWrap");
    let said = notes(cx).spoken();
    assert!(
        said.starts_with("Modified in Workspace, the workspace scope for Python. "),
        "{said}"
    );
    search(cx, "@id:editor.minimap.enabled");
    assert_eq!(notes(cx).spoken(), "Tidy Rows overrides the default value");
    assert_eq!(
        notes(cx).source().as_deref(),
        Some("Default setting value overridden by Tidy Rows")
    );
    view.read_with(cx, |app, _| {
        let page = page(app);
        let usual = page.scope.usual(&app.settings, &page.rows[0], "");
        assert_eq!(usual, &json!(false));
    });
    view.update(cx, |app, cx| {
        app.write_preference(true, "editor.minimap.enabled", json!(true), cx)
            .unwrap();
        app.refresh_preferences(cx);
    });
    draw(cx, "setting-notes-place");
    press(cx, "Workspace");
    let query = "@id:editor.minimap.enabled";
    assert_eq!(place(cx), (Scope::Workspace, query.into(), 1));
    assert_eq!(notes(cx).elsewhere(), None);

    // A language has places of its own, and its own default.
    search(cx, "@lang:rust @id:editor.wordWrap");
    let rust = notes(cx);
    assert_eq!(rust.sources, ["Tidy Rows"]);
    assert!(
        rust.languages
            .iter()
            .any(|place| place.label() == "Markdown")
    );
    view.read_with(cx, |app, _| {
        let page = page(app);
        let project = &app.workspace.project;
        let (value, source) =
            (page.scope).effective(&app.settings, &page.rows[0], &page.language, project);
        assert_eq!((value, &*source), (&json!("bounded"), "Default [rust]"));
    });
    draw(cx, "setting-notes-language");

    // The menu has the same places for the keyboard.
    let visit = view.read_with(cx, |app, _| {
        let places = notes_of(app).places;
        let python = places
            .iter()
            .find(|place| place.label() == "Python > Workspace");
        settings::places::Visit("editor.wordWrap".into(), python.unwrap().clone())
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.visit_setting(&visit, w, cx))
        .unwrap();
    draw(cx, "");
    let query = "@id:editor.wordWrap @lang:python";
    assert_eq!(place(cx), (Scope::Workspace, query.into(), 1));
    assert!(notes(cx).here);

    // Words for what is new, for experts, and for all profiles.
    set(
        cx,
        "workbench.settings.alwaysShowAdvancedSettings",
        json!(true),
    );
    view.update(cx, |app, cx| {
        let Some(Tab::Settings(page)) = app.tabs.get_mut(app.active) else {
            panic!("no settings");
        };
        page.scope = Scope::User;
        app.refresh_preferences(cx);
    });
    for (query, words) in [
        ("@id:editor.occurrencesHighlightDelay", "Preview"),
        ("@id:scm.repositories.explorer", "Experimental"),
        ("@id:editor.suggest.reopenOnDelete", "Advanced"),
        (
            "@id:update.mode",
            "Setting value retained when switching profiles",
        ),
    ] {
        search(cx, query);
        assert_eq!(notes(cx).spoken(), words, "{query}");
    }
    search(cx, "@tag:experimental");
    draw(cx, "setting-notes-experimental");

    // Without trust the file of the folder does not count.
    search(cx, "@id:editor.tabSize");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.set_trust(false, w, cx);
            app.preference_action(settings::Action::Scope(Scope::Workspace), w, cx);
        })
        .unwrap();
    draw(cx, "setting-notes-trust");
    let untrusted = notes(cx);
    assert!(untrusted.untrusted && !untrusted.here);
    press(cx, "Requires workspace trust");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.tab_name(app.active) == "Workspace Trust"
    });

    println!(
        "Verified notes beside settings: other places with links, languages, defaults of extensions, new settings, all profiles, and folders without trust."
    );
}

fn notes_of(app: &Workbench) -> Notes {
    let page = page(app);
    app.setting_notes(page, &page.rows[0])
}
