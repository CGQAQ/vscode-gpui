//! The language of the app: the list, the question, texts of the app and of
//! an extension from a language pack, and English again.
use super::*;
use crate::workbench::gallery::page;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let folder = root.with_file_name("language");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("notes.txt"), "One\n").unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test");
    Launch {
        project: workspace::Project::open(vec![folder]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            tests.join("language-pack-fixture"),
            tests.join("localization-fixture"),
        ],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        let command = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
            app.command(&Cmd(id), w, cx);
        };
        view.downgrade().update_in(cx, command).unwrap();
        draw(cx, "");
    };
    let expect = |cx: &mut AsyncApp, question: &'static str, button: &'static str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let title = |app: &Workbench| {
        let commands = app.extensions.iter().flat_map(|ext| &ext.commands);
        let own = commands
            .into_iter()
            .find(|command| command.id == "gpui.localization.inspect");
        own.map(|command| command.title.clone())
    };
    let listed = |app: &Workbench| match &app.picker {
        Some(Picker::Extension {
            items: Some(items), ..
        }) => items.iter().map(|item| item.label.clone()).collect(),
        _ => Vec::<String>::new(),
    };
    let choices = settings::profile().unwrap().join("argv.json");
    let languages = ["English", "français", "Find Language Packs in Extensions…"];

    cx.update(answers::install_all);
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("Demo: Inspect"));
    assert_eq!(say("Save"), "Save");

    // Nothing changes without an answer. First a pack that was just installed
    // offers its language.
    let question = "Change the display language to français?";
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/language-pack-fixture");
    let offer = view.update(cx, |app, cx| {
        let before = std::mem::replace(&mut app.installed, vec![pack]);
        app.offer_language(&before, cx);
        app.installed = before;
        let texts = app.notices.list.items().iter();
        let mut offers = texts.filter(|notice| notice.text.shown.contains("français"));
        offers.next_back().unwrap().id
    });
    draw(cx, "language-offer");
    expect(cx, question, "Cancel");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.press_notice(offer, 0, w, cx))
        .unwrap();
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    run(cx, locale::CHOOSE);
    wait_for!(|app: &Workbench, _: &App| listed(app) == languages);
    draw(cx, "language-list");
    expect(cx, question, "Cancel");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| app.picker.is_none() && answers::done(cx));
    assert!(!choices.exists() && say("Save") == "Save");

    // The texts of the app change at once, and extensions start again.
    run(cx, locale::CHOOSE);
    wait_for!(|app: &Workbench, _: &App| listed(app) == languages);
    expect(cx, question, "Change Language");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("Démo: Examiner"));
    assert!(
        fs::read_to_string(&choices)
            .unwrap()
            .contains("\"locale\": \"fr\"")
    );
    let menus = main_menu::menus(false, &Default::default());
    let names: Vec<_> = menus.iter().map(|menu| menu.name.to_string()).collect();
    assert_eq!(
        names[..5],
        [
            "Fichier",
            "Édition",
            "Sélection",
            "Affichage",
            "Atteindre(G)"
        ]
    );
    draw(cx, "language-french");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_guide("Setup", w, cx))
        .unwrap();
    let found = screen_reader_probe::read(view, cx, &draw).await;
    found.find("Link", "Section suivante");
    found.find("Link", "Marquer comme terminé");
    found.find("CheckBox", "Choose your colors : non terminé");
    draw(cx, "language-walkthrough");
    run(cx, "close");
    key(cx, "alt-g");
    draw(cx, "language-menu");
    key(cx, "escape");
    key(cx, "escape");

    // Settings keep their names, but the pack describes them.
    let helps = || {
        let rows = view::preferences::native().collect::<Vec<_>>();
        ["editor.wordWrap", "files.autoSave", "git.path"].map(|key| {
            let row = rows.iter().find(|row| row.key == key).unwrap();
            row.help.clone()
        })
    };
    let [wrap, save, git] = helps();
    assert!(wrap.starts_with("Contrôle comment les lignes"), "{wrap}");
    assert!(save.starts_with("Contrôle l'enregistrement auto"), "{save}");
    assert!(git.starts_with("Chemin d'accès"), "{git}");
    let ids = "@id:editor.wordWrap,files.autoSave,git.path";
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_settings(Some(ids), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| match app.tabs.get(app.active) {
        Some(Tab::Settings(page)) => page.rows.len() == 3,
        _ => false,
    });
    draw(cx, "language-settings");
    let hint = "Rechercher dans les paramètres";
    let found = screen_reader_probe::read(view, cx, &draw).await;
    assert!(found.hints().any(|text| text == hint), "the search field");
    run(cx, "close");

    // The page of a pack takes its language back, or uses it.
    let id = "gpui.language-pack";
    let offered = |app: &Workbench| {
        let ids = [page::LANGUAGE, page::NO_LANGUAGE];
        ids.map(|command| app.release_available(command, id))
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| app.preview_local(id, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| offered(app) == [false, true]);
    draw(cx, "language-page");
    let name = view.read_with(cx, |app, _| app.tab_name(app.active));
    assert!(name.starts_with("Extension : "), "{name}");
    run(cx, "close");

    // The palette finds commands by both names.
    let titles = |app: &Workbench| {
        let rows = app.choices.iter();
        rows.map(|row| row.title.to_string()).collect::<Vec<_>>()
    };
    // The host has commands too, and asks in the same language.
    let typed = [
        ("enregistrer tout", "Fichier: Enregistrer tout"),
        ("save all", "Fichier: Enregistrer tout"),
        ("gérer les comptes", "Comptes: Gérer les comptes"),
        ("manage accounts", "Comptes: Gérer les comptes"),
    ];
    for (typed, title) in typed {
        run(cx, "commands");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let text = format!(">{typed}");
                app.query
                    .update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
        wait_for!(|app: &Workbench, _: &App| {
            titles(app).first().map(String::as_str) == Some(title)
        });
        if typed == "save all" {
            draw(cx, "language-palette");
        }
        key(cx, "escape");
    }

    view.update(cx, |app, _| app.execute("workbench.action.url.openUrl"));
    wait_for!(|app: &Workbench, _: &App| match &app.picker {
        Some(Picker::Extension { input, .. }) => {
            input.options.prompt.as_deref() == Some("URL à ouvrir")
        }
        _ => false,
    });
    draw(cx, "language-host");
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
    assert_eq!(say("About Code GPUI"), "À propos de Code GPUI");

    // A question of the app and a message of an extension.
    run(cx, "new");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].text_editor().unwrap().clone();
            editor.update(cx, |state, cx| state.replace_all("Text", w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
    let found = screen_reader_probe::read(view, cx, &draw).await;
    found.find("Button", "Espaces : 4");
    let question = "Voulez-vous enregistrer les modifications que vous avez apportées à Text ?";
    expect(cx, question, "Ne pas enregistrer");
    run(cx, "close");
    wait_for!(|app: &Workbench, cx: &App| app.tabs.is_empty() && answers::done(cx));
    view.update(cx, |app, _| {
        app.toast = None;
        app.execute("gpui.localization.inspect");
    });
    wait_for!(|app: &Workbench, _: &App| {
        let told = app.toast.as_ref().map(|toast| toast.1.as_str());
        told.is_some_and(|text| text.contains("Bienvenue, Ada !") && text.contains("\"fr\""))
    });

    // Without a choice the app has the language of the system.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.preview_local(id, w, cx))
        .unwrap();
    expect(
        cx,
        "Change the display language to English?",
        "Change Language",
    );
    run(cx, page::NO_LANGUAGE);
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("Demo: Inspect"));
    assert_eq!(view.read_with(cx, |app, _| offered(app)), [true, false]);
    let question = "Change the display language to français?";
    expect(cx, question, "Cancel");
    run(cx, page::LANGUAGE);
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    run(cx, locale::CLEAR);
    assert!(!fs::read_to_string(&choices).unwrap().contains("locale\":"));
    assert_eq!(say("Save"), "Save");
    assert!(!helps().iter().any(|help| help.contains("Contrôle")));
    println!(
        "Verified the list of display languages, its question, French menus, commands, questions and extensions from a language pack, and English again."
    );
}
