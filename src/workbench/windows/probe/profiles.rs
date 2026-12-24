//! Profiles over several windows and starts, with the questions answered.
use super::*;
use crate::workbench::profiles::{
    self, Ask, Part,
    page::{Act, Page, Source},
};

const DISCARD: &str =
    "A new profile is already being created. Do you want to discard it and create a new one?";

fn page(app: &Workbench) -> &Page {
    let mut pages = app.tabs.iter().filter_map(|tab| match tab {
        Tab::Profiles(page) => Some(&**page),
        _ => None,
    });
    pages.next().expect("no page for profiles")
}

fn act(cx: &mut AsyncApp, item: &Item, act: Act) {
    with(cx, item, |app, w, cx| app.profile_action(act, w, cx));
    draw(cx, item, "");
}

fn name(cx: &mut AsyncApp, item: &Item, text: &'static str) {
    with(cx, item, |app, w, cx| {
        let input = page(app).name.clone();
        input.update(cx, |input, cx| input.replace_all(text, w, cx));
    });
    draw(cx, item, "");
}

/// The name of the window's profile, or nothing for the default one.
fn used(app: &Workbench) -> &str {
    app.profiles.mark().map_or("", |(name, _)| name)
}

fn titles(app: &Workbench) -> Vec<String> {
    app.choices.iter().map(|row| row.title.clone()).collect()
}

fn size_of_text(app: &Workbench) -> Option<i64> {
    app.settings.user["editor.fontSize"].as_i64()
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let folder = base.join("project");
    fs::create_dir_all(&folder).unwrap();
    let extension = base.join("extension");
    fs::create_dir_all(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        json!({"name":"size", "publisher":"local", "version":"1.0.0", "main":"./index.cjs",
            "engines":{"vscode":"^1.90.0"}, "activationEvents":["*"]})
        .to_string(),
    )
    .unwrap();
    fs::write(
        extension.join("index.cjs"),
        "const v = require('vscode');
        exports.activate = () => v.window.setStatusBarMessage(
            'Size ' + v.workspace.getConfiguration('editor').get('fontSize'));",
    )
    .unwrap();
    let data = settings::profile().unwrap();
    let read = |path: &Path| settings::read(path, Value::Null).unwrap();
    let file = |cx: &mut AsyncApp, item: &Item, part: Part| {
        item.1
            .read_with(cx, |app, _| app.profiles.file(part).unwrap())
    };
    let status = |cx: &App, text: &str| {
        items(cx).iter().any(|item| {
            let mut status = item.1.read(cx).status.iter();
            status.any(|item| item.entry.text == text)
        })
    };

    // One profile is there from the start, and the lists have nothing to offer.
    configure(cx, json!({"editor.fontSize": 15, "editor.tabSize": 3}));
    let launch = || Launch {
        extensions: vec![extension.clone()],
        ..Launch::empty(false)
    };
    cx.update(|cx| start(launch(), Ask::Usual, true, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "the first size", |cx| status(cx, "Size 15")).await;
    with(cx, &first, |app, _, _| {
        assert_eq!(used(app), "");
        assert!(app.hides_profile_command(profiles::DELETE));
        assert!(!app.hides_profile_command(profiles::SWITCH));
    });
    command(cx, &first, profiles::DELETE);
    with(cx, &first, |app, _, _| assert!(app.picker.is_none()));

    // A new profile starts in the page. It has files of its own.
    command(cx, &first, profiles::CREATE);
    draw(cx, &first, "profiles-new");
    with(cx, &first, |app, _, _| {
        assert_eq!(page(app).draft.as_ref().unwrap().name, "Untitled 1");
    });
    name(cx, &first, "Default");
    draw(cx, &first, "profiles-problem");
    with(cx, &first, |app, _, _| {
        assert!(page(app).problem.is_some());
    });
    act(cx, &first, Act::Icons);
    draw(cx, &first, "profiles-icons");
    act(cx, &first, Act::Icon(Some("rocket")));
    act(cx, &first, Act::Take(Part::Keys, Source::Default));
    name(cx, &first, "Rust");
    draw(cx, &first, "profiles-draft");
    expect(cx, &[(DISCARD, "Cancel")]);
    command(cx, &first, profiles::CREATE);
    settled(cx, "the question about the draft", asked).await;
    act(cx, &first, Act::Create);
    let rust = with(cx, &first, |app, _, _| {
        assert!(page(app).draft.is_none() && page(app).problem.is_none());
        assert_eq!(used(app), "");
        page(app).chosen.clone().unwrap()
    });
    assert!(data.join("profiles").join(&rust).is_dir());

    // The window uses it. Its extensions start again with its settings.
    act(cx, &first, Act::Use);
    settled(cx, "the usual size", |cx| status(cx, "Size 13")).await;
    with(cx, &first, |app, w, cx| {
        assert_eq!((used(app), size_of_text(app)), ("Rust", None));
        assert!(app.window_title(app.active, w, cx).contains("Rust"));
        app.write_preference(false, "editor.fontSize", json!(20), cx)
            .unwrap();
        app.apply_settings(cx);
        assert_eq!(size_of_text(app), Some(20));
    });
    draw(cx, &first, "profiles-used");
    let own = file(cx, &first, Part::Settings);
    assert_eq!(own, data.join("profiles").join(&rust).join("settings.json"));
    assert_eq!(read(&own)["editor.fontSize"], 20);
    assert_eq!(read(&data.join("settings.json"))["editor.fontSize"], 15);
    // It shares the shortcuts.
    assert_eq!(file(cx, &first, Part::Keys), data.join("keybindings.json"));

    // Its snippets and tasks are its own.
    let snippets = file(cx, &first, Part::Snippets);
    assert_eq!(snippets, own.with_file_name("snippets"));
    fs::create_dir_all(&snippets).unwrap();
    let text = json!({"Main": {"prefix":"main", "body":"fn main() {}"}}).to_string();
    fs::write(snippets.join("rust.json"), text).unwrap();
    with(cx, &first, |app, w, cx| {
        app.open_preference_file("tasks", w, cx);
        assert_eq!(app.active_path(), Some(&*own.with_file_name("tasks.json")));
    });
    command(cx, &first, profiles::MANAGE);
    act(cx, &first, Act::Show(Some(rust.clone())));
    act(cx, &first, Act::Open(Part::Snippets));
    draw(cx, &first, "profiles-snippets");
    with(cx, &first, |app, w, cx| {
        assert_eq!(app.choices[0].title, "rust.json");
        app.choose(0, w, cx);
        assert_eq!(app.active_path(), Some(&*snippets.join("rust.json")));
    });

    // Every profile can take a setting from the default one.
    with(cx, &first, |app, w, cx| {
        app.command(&Cmd("settings"), w, cx);
        let Some(Tab::Settings(page)) = app.tabs.get(app.active) else {
            panic!("no settings")
        };
        let row = |key: &str| page.rows.iter().find(|row| row.key == key);
        assert!(app.setting_per_profile(row("editor.fontSize").unwrap()));
        app.apply_everywhere("editor.fontSize", true, cx).unwrap();
        assert!(app.applies_everywhere("editor.fontSize"));
        assert_eq!(size_of_text(app), Some(20));
    });
    assert_eq!(read(&data.join("settings.json"))["editor.fontSize"], 20);
    draw(cx, &first, "profiles-settings");
    with(cx, &first, |app, _, cx| {
        app.apply_everywhere("editor.fontSize", false, cx).unwrap();
        assert_eq!(size_of_text(app), Some(20));
    });
    configure(cx, json!({"editor.fontSize": 15}));

    // A copy has the same settings. It opens in a window of its own.
    command(cx, &first, profiles::SAVE_AS);
    with(cx, &first, |app, _, _| {
        assert_eq!(page(app).draft.as_ref().unwrap().name, "Rust (Copy)");
    });
    act(cx, &first, Act::Create);
    command(cx, &first, profiles::NEW_WINDOW);
    draw(cx, &first, "profiles-list");
    with(cx, &first, |app, w, cx| {
        assert_eq!(titles(app), ["Default", "Rust", "Rust (Copy)"]);
        app.choose(2, w, cx);
    });
    let second = count(cx, 2, "a window with the copy").await.remove(1);
    with(cx, &second, |app, _, _| {
        assert_eq!((used(app), size_of_text(app)), ("Rust (Copy)", Some(20)));
    });

    let copy = file(cx, &second, Part::Snippets);
    assert!(copy != snippets && copy.join("rust.json").is_file());
    assert!(file(cx, &second, Part::Tasks).is_file());

    // Only the window with this profile has its shortcut.
    let keys = file(cx, &second, Part::Keys);
    assert!(keys.starts_with(data.join("profiles")));
    fs::write(&keys, r#"[{"key": "ctrl+k f12", "command": "settings"}]"#).unwrap();
    settled(cx, "the shortcut", |cx| {
        second.1.read(cx).contributions.has_user_keys()
    })
    .await;
    with(cx, &first, |app, _, _| {
        assert!(!app.contributions.has_user_keys());
    });

    // A new window has the profile of the last one, or that of a setting.
    configure(cx, json!({"window.newWindowProfile": "Rust"}));
    command(cx, &second, NEW);
    let third = count(cx, 3, "a third window").await.remove(2);
    with(cx, &third, |app, _, _| assert_eq!(used(app), "Rust"));

    // A new name reaches all windows and the setting.
    command(cx, &second, profiles::MANAGE);
    act(cx, &second, Act::Show(Some(rust.clone())));
    name(cx, &second, "Crab");
    settled(cx, "the new name", |cx| {
        items(cx)
            .iter()
            .filter(|item| used(item.1.read(cx)) == "Crab")
            .count()
            == 2
    })
    .await;
    assert_eq!(
        read(&data.join("settings.json"))["window.newWindowProfile"],
        "Crab"
    );
    draw(cx, &second, "profiles-renamed");

    // A folder remembers its profile, also in the next start.
    let project = workspace::Project::open(vec![folder.clone()]);
    with(cx, &third, |app, w, cx| {
        app.open_project(project, Place::Same, w, cx)
    });
    drop(third);
    settled(cx, "the folder", |cx| {
        let windows = items(cx);
        let mut views = windows.iter().map(|item| item.1.read(cx));
        views.any(|app| app.workspace.root == folder && used(app) == "Crab")
    })
    .await;
    act(cx, &second, Act::Show(Some(rust.clone())));
    settled(cx, "the folder in the page", |cx| {
        second.1.read(cx).profiles.folders(&rust).len() == 1
    })
    .await;
    draw(cx, &second, "profiles-folders");
    configure(cx, json!({}));
    command(cx, &second, QUIT);
    drop((first, second));
    restart(cx, true, plain()).await;
    let list = count(cx, 3, "the restored windows").await;
    let names = |cx: &App| {
        let windows = items(cx);
        let mut names: Vec<_> = windows
            .iter()
            .map(|item| used(item.1.read(cx)).to_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(cx.update(|cx| names(cx)), ["Crab", "Crab", "Rust (Copy)"]);
    let with_folder = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            let mut windows = items(cx).into_iter();
            windows.find(|item| item.1.read(cx).workspace.root == folder)
        })
        .unwrap()
    };
    let main = with_folder(cx);
    drop(list);

    // Reset gives the folder the usual profile. Windows without one stay.
    command(cx, &main, profiles::RESET);
    settled(cx, "the reset", |cx| {
        names(cx) == ["", "Crab", "Rust (Copy)"]
    })
    .await;

    // The list marks the profile in use. Another one brings its colors.
    let colors = |cx: &App| cx.global::<theme::Active>().kind.clone();
    command(cx, &main, profiles::SWITCH);
    let light = json!({"editor.fontSize": 20, "workbench.colorTheme": "Default Light Modern"});
    fs::write(&own, light.to_string()).unwrap();
    with(cx, &main, |app, w, cx| {
        assert_eq!(colors(cx), "dark");
        assert_eq!(titles(app), ["Crab", "Default", "Rust (Copy)"]);
        assert!(app.choices[1].glyph.is_some() && app.choices[0].glyph.is_none());
        app.choose(0, w, cx);
        assert_eq!((used(app), size_of_text(app)), ("Crab", Some(20)));
        assert_eq!(colors(cx), "light");
    });
    draw(cx, &main, "profiles-switched");

    // A temporary profile goes with its last window.
    command(cx, &main, profiles::TEMPORARY);
    let list = count(cx, 4, "the temporary window").await;
    let temporary = list.last().unwrap().clone();
    let place = file(cx, &temporary, Part::Settings);
    with(cx, &temporary, |app, _, _| {
        assert_eq!(used(app), "Temp 1");
        assert!(app.profiles.temporary());
    });
    assert!(place.parent().unwrap().is_dir());
    draw(cx, &temporary, "profiles-temporary");
    drop(list);
    command(cx, &temporary, CLOSE);
    drop(temporary);
    settled(cx, "the temporary files", |_| {
        !place.parent().unwrap().exists()
    })
    .await;

    // The page asks before it deletes. A window goes back to the usual one.
    command(cx, &main, profiles::MANAGE);
    act(cx, &main, Act::Show(Some(rust.clone())));
    let question = "Are you sure you want to delete the profile 'Crab'?";
    expect(cx, &[(question, "Cancel")]);
    act(cx, &main, Act::Delete);
    settled(cx, "the first question", asked).await;
    assert!(own.exists());
    expect(cx, &[(question, "Delete")]);
    act(cx, &main, Act::Delete);
    settled(cx, "the deleted profile", |cx| {
        names(cx) == ["", "", "Rust (Copy)"]
    })
    .await;
    assert!(!own.exists());
    assert_eq!(cx.update(|cx| colors(cx)), "dark");

    // The list deletes those that are checked, and nothing without a check.
    command(cx, &main, profiles::DELETE);
    with(cx, &main, |app, w, cx| {
        assert_eq!(titles(app), ["Rust (Copy)"]);
        app.choose(0, w, cx);
        assert!(app.profiles.several() && app.picker.is_none());
    });
    command(cx, &main, profiles::DELETE);
    with(cx, &main, |app, w, cx| {
        assert!(app.toggle_choice(0, w, cx));
    });
    draw(cx, &main, "profiles-delete");
    with(cx, &main, |app, w, cx| app.choose(0, w, cx));
    settled(cx, "the last profile", |cx| names(cx) == ["", "", ""]).await;

    // Folders that no profile has are left over from a crash.
    let left = data.join("profiles").join("0badc0de");
    fs::create_dir_all(&left).unwrap();
    command(cx, &main, profiles::CLEAN_UP);
    assert!(!left.exists());

    // A name on the command line creates a profile for the window.
    command(cx, &main, QUIT);
    drop(main);
    settled(cx, "the end of the windows", |cx| {
        cx.global::<Windows>().open.is_empty() && cx.global::<Windows>().store.is_none()
    })
    .await;
    configure(cx, json!({"window.restoreWindows": "none"}));
    cx.update(|cx| {
        cx.remove_global::<Windows>();
        start(plain(), Ask::Named("Shell".into()), true, None, cx);
    });
    let last = count(cx, 1, "the named profile").await.remove(0);
    with(cx, &last, |app, _, _| assert_eq!(used(app), "Shell"));
    command(cx, &last, QUIT);
    drop(last);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified new, copied and temporary profiles, their settings in windows and extensions, folders that remember them, a new name, deletion after a question, and a profile named at the start."
    );
}
