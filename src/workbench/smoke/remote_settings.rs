//! The settings that the user has on "another computer": they count without
//! trust, and the page, the commands and the file change them over there.
use super::*;
use crate::remote;
use distant::settings::{FILE, PAGE};
use gpui::AsyncApp;
use settings::{Page, Scope};

const SIZE: &str = "editor.fontSize";

/// The folder as the window knows it, and where the server keeps its files.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

fn file(there: &Path) -> PathBuf {
    there.join("server/data/Machine/settings.json")
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Restricted Mode");
    let (folder, there) = folder();
    let own = file(&there);
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    // Only the user decides here about updates.
    fs::write(
        &own,
        "{\n    // mine\n    \"editor.fontSize\": 21,\n    \"update.mode\": \"start\"\n}\n",
    )
    .unwrap();
    fs::write(there.join("files/notes.txt"), "over there\n").unwrap();
    let profile = root.with_file_name("remote-settings-profile");
    fs::create_dir_all(&profile).unwrap();
    let user = json!({ (SIZE): 15, "git.path": "here" });
    fs::write(profile.join("settings.json"), user.to_string()).unwrap();
    terminals::profiles::probe::PROFILE.set(profile).unwrap();
    let extension = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![extension],
        disable_extensions: false,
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
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let (folder, there) = &folder();
    let own = &file(there);
    let path = &{
        let path = own.to_str().unwrap().replace('\\', "/");
        remote::path("test+box", &format!("/{}", path.trim_start_matches('/'))).unwrap()
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &'static str| {
        for name in keys.split(' ') {
            key(cx, name);
            draw(cx, "");
        }
    };
    let filter = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let filter = page(app).filter.clone();
                filter.update(cx, |field, cx| field.replace_all(text, w, cx));
                w.focus(&page(app).filter.focus_handle(cx), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let rows = |cx: &mut AsyncApp| -> Vec<String> {
        view.read_with(cx, |app, _| {
            page(app).rows.iter().map(|row| row.key.clone()).collect()
        })
    };
    let says = |text: &'static str| {
        let own = own.clone();
        move |_: &Workbench, _: &App| fs::read_to_string(&own).unwrap().contains(text)
    };
    let user = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.settings.user.clone());
    let before = user(cx);

    // They count as soon as the server has said where they are.
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == distant::Reach::Here);
    // The connection starts again once with the extensions over there.
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    wait_for!(|app: &Workbench, _: &App| app.is_settled());
    wait_for!(|app: &Workbench, _: &App| *app.settings.get(SIZE, "") == 21);
    view.read_with(cx, |app, _| {
        assert!(!app.is_trusted());
        assert_eq!(app.settings.there, Some(json!({ (SIZE): 21 })));
        assert_eq!(app.settings_of_computer(), Some(path));
        assert_eq!(app.settings.user["git.path"], "here");
        assert_eq!(app.settings.get("git.path", ""), &Value::Null);
    });

    // The commands say which computer they mean.
    press(cx, "cmd-shift-p");
    for name in ["r", "e", "m", "o", "t", "e", "space", "s", "e", "t"] {
        key(cx, name);
    }
    draw(cx, "remote-settings-commands");
    let titles = view.read_with(cx, |app, _| {
        app.choices
            .iter()
            .map(|row| row.title.to_string())
            .collect::<Vec<_>>()
    });
    for title in [
        "Preferences: Open Remote Settings (Test: box)",
        "Preferences: Open Remote Settings (JSON) (Test: box)",
    ] {
        assert!(titles.iter().any(|other| other == title), "{titles:?}");
    }
    press(cx, "escape");

    // The page, with the settings of each side.
    run(cx, PAGE);
    assert!(view.read_with(cx, |app, _| page(app).scope == Scope::There));
    filter(cx, "@id:git.path");
    assert_eq!(rows(cx), ["git.path"]);
    press(cx, "alt-left");
    assert!(view.read_with(cx, |app, _| page(app).scope == Scope::User));
    assert_eq!(rows(cx), [""; 0]);
    press(cx, "alt-right");
    filter(cx, "@id:update.mode");
    assert_eq!(rows(cx), [""; 0]);
    filter(cx, "@modified");
    assert_eq!(rows(cx), [SIZE]);
    draw(cx, "remote-settings-page");
    filter(cx, "@id:editor.tabSize");
    press(cx, "enter enter cmd-a 3 enter");
    wait_for!(says("\"editor.tabSize\": 3"));
    assert!(fs::read_to_string(own).unwrap().contains("// mine"));
    view.read_with(cx, |app, _| {
        assert_eq!(*app.settings.get("editor.tabSize", ""), 3);
    });
    assert_eq!(user(cx), before);

    // Somebody else changes the file.
    fs::write(
        own,
        r#"{"editor.fontSize": 17, "files.associations": {"*.txt": "markdown"}}"#,
    )
    .unwrap();
    wait_for!(|app: &Workbench, _: &App| *app.settings.get(SIZE, "") == 17);
    let notes = folder.join("notes.txt");
    assert_eq!(document::languages::detect(&notes, ""), "markdown");
    assert_eq!(
        document::languages::detect(Path::new("notes.txt"), ""),
        "markdown"
    );

    // A command changes the value where it is, and others here.
    view.update(cx, |app, cx| {
        app.write_preference(false, SIZE, json!(18), cx).unwrap();
        app.write_preference(false, "editor.wordWrap", json!("on"), cx)
            .unwrap();
        app.write_preference(false, "files.dialog.defaultPath", json!("/box"), cx)
            .unwrap();
    });
    wait_for!(says("\"editor.fontSize\": 18"));
    wait_for!(says("\"files.dialog.defaultPath\": \"/box\""));
    let mine = user(cx);
    assert_eq!(
        (&mine[SIZE], &mine["editor.wordWrap"]),
        (&json!(15), &json!("on"))
    );
    assert!(mine.get("files.dialog.defaultPath").is_none());

    // The file in an editor.
    run(cx, FILE);
    let shown = path.clone();
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.is_some_and(|doc| doc.path.as_ref() == Some(&shown) && doc.language() == "jsonc")
    });
    draw(cx, "remote-settings-file");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| {
                state.replace_all("{\"editor.fontSize\": 19}\n", w, cx)
            });
        })
        .unwrap();
    draw(cx, "");
    run(cx, "save");
    wait_for!(says("19"));
    wait_for!(|app: &Workbench, _: &App| *app.settings.get(SIZE, "") == 19);
    // From the file to its page.
    run(cx, settings::files::SAME);
    assert!(view.read_with(cx, |app, _| page(app).scope == Scope::There));

    // Without the file the settings here count again.
    fs::remove_file(own).unwrap();
    wait_for!(|app: &Workbench, _: &App| *app.settings.get(SIZE, "") == 15);
    assert!(!folder.join(".vscode").exists());

    println!(
        "Verified the settings of the user on another computer: they count without trust, the page, commands and the file change them there, and everything else stays here."
    );
}
