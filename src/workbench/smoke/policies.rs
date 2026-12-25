//! Settings that an administrator fixes for everybody, from a file that only
//! this build reads: extensions, updates, the page with the settings, a file
//! with settings, commands, and changes while the window is open.
use super::signed_registry::archive;
use super::*;
use crate::{
    installed, policies,
    workbench::{
        gallery::auto,
        managed,
        settings::{Action, Page},
        updates,
    },
};
use gpui::AsyncApp;

const GOOD: &str = "good.one";
const OTHER: &str = "other.tool";

fn package(publisher: &str, name: &str) -> Vec<u8> {
    let manifest = json!({
        "publisher":publisher, "name":name, "version":"1.0.0", "engines":{"vscode":"*"}
    });
    archive(&[("extension/package.json", manifest.to_string().as_bytes())])
}

fn settings_file() -> PathBuf {
    settings::profile().unwrap().join("settings.json")
}

fn policy_file(root: &Path) -> PathBuf {
    root.with_file_name("policy.json")
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for (publisher, name) in [("good", "one"), ("other", "tool")] {
        let file = root.with_file_name(format!("{publisher}.{name}.vsix"));
        fs::write(&file, package(publisher, name)).unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
    }
    let own = "{\n  \"extensions.allowed\": {\"other\": true},\n  \"extensions.autoUpdate\": \"on\",\n  \"update.mode\": \"start\"\n}\n";
    fs::create_dir_all(settings_file().parent().unwrap()).unwrap();
    fs::write(settings_file(), own).unwrap();
    let fixed = json!({"AllowedExtensions": "{\"good\": true}", "UpdateMode": "none",
        "ExtensionsAutoUpdateDelay": "often"});
    fs::write(policy_file(root), fixed.to_string()).unwrap();
    *policies::FILE.lock().unwrap() = Some(policy_file(root));
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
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
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            let done = view.downgrade().update_in(cx, |app, w, cx| run(app, w, cx));
            done.unwrap();
            draw(cx, "");
        };
    let find = |cx: &mut AsyncApp, query: &'static str| {
        update(cx, &|app, w, cx| {
            app.command(&Cmd("settings"), w, cx);
            let filter = page(app).filter.clone();
            filter.update(cx, |input, cx| input.set_value(query, w, cx));
        });
        let keys = |app: &Workbench, _: &App| {
            let rows = page(app).rows.iter();
            rows.map(|row| row.key.clone()).collect::<Vec<_>>()
        };
        view.read_with(cx, keys)
    };
    let told = |app: &Workbench, text: &str| {
        let mut toast = app.toast.iter();
        toast.any(|(_, own)| own.contains(text))
    };
    let updates_on = |app: &Workbench| app.auto_update_hidden(auto::ENABLE);
    let logged = |app: &Workbench, text: &str| app.output.iter().any(|line| line.contains(text));

    // The user allows another publisher and wants updates. That does nothing.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(GOOD));
    view.read_with(cx, |app, cx| {
        assert!(app.is_installed(OTHER) && !app.is_loaded(OTHER));
        assert_eq!(updates::state_name(cx), "disabled");
        assert!(!updates::offers(updates::CHECK, cx));
        assert!(updates_on(app));
        assert!(logged(app, "update.mode is \"none\" for everybody."));
        assert!(logged(
            app,
            "The policy ExtensionsAutoUpdateDelay is ignored."
        ));
    });
    update(cx, &|app, w, cx| {
        app.command(&Cmd(updates::INDICATOR), w, cx)
    });
    draw(cx, "policies-updates");
    update(cx, &|app, _, cx| {
        app.updates.card.open = None;
        cx.notify();
    });

    // The page says who decides, and changes nothing.
    assert_eq!(
        find(cx, managed::FILTER),
        ["extensions.allowed", "update.mode"]
    );
    draw(cx, "policies-page");
    assert!(!find(cx, "@modified").contains(&"update.mode".to_owned()));
    assert_eq!(find(cx, "@id:update.mode"), ["update.mode"]);
    for action in [Action::Edit(0), Action::Reset(0)] {
        update(cx, &|app, w, cx| {
            app.preference_action(action.clone(), w, cx);
            assert!(page(app).draft.is_none());
            assert_eq!(page(app).notice, managed::TIP);
        });
    }
    update(cx, &|app, w, cx| {
        app.preference_action(Action::Managed, w, cx)
    });
    view.read_with(cx, |app, cx| {
        assert_eq!(page(app).filter.read(cx).value(), managed::FILTER);
        assert_eq!(page(app).rows.len(), 2);
    });

    // Nothing else writes such a setting either.
    let before = fs::read_to_string(settings_file()).unwrap();
    let refused = "Unable to write update.mode because it is configured in system policy.";
    update(cx, &|app, _, cx| {
        app.toast = None;
        app.set_preference(false, "update.mode", json!("default"), cx);
        assert!(told(app, refused));
    });
    assert_eq!(fs::read_to_string(settings_file()).unwrap(), before);

    // The file with the settings says what does nothing in it.
    update(cx, &|app, w, cx| {
        app.toast = None;
        app.command(&Cmd("settings.user"), w, cx);
    });
    let hints = |app: &Workbench, cx: &App| {
        let doc = app.tabs[app.active].doc()?;
        let editor = doc.editor.read(cx);
        let text = editor.text().to_string();
        let line = |at: usize| text[..at].matches('\n').count();
        let hints = editor.diagnostics()?.iter();
        Some(hints.map(|hint| line(hint.range.start)).collect::<Vec<_>>())
    };
    wait_for!(|app: &Workbench, cx: &App| hints(app, cx) == Some(vec![1, 3]));
    draw(cx, "policies-file");
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        let text = doc.editor.read(cx).text().clone();
        let at = text.to_string().find("update.mode").unwrap();
        let parts = app.problem_parts(doc, &text, &(at..at));
        let [part] = &parts[..] else {
            panic!("no hint");
        };
        let hovers::Says::Problem(problem) = &part.says else {
            panic!("another hint");
        };
        assert!(problem.message.contains("configured in the system policy"));
    });

    // The diagnostics are a text with a preview.
    update(cx, &|app, w, cx| {
        app.command(&Cmd(managed::DIAGNOSTICS), w, cx);
        let doc = app.tabs[app.active].doc().unwrap();
        assert_eq!(doc.title, "Policy Diagnostics");
        assert!(!app.tabs[app.active].dirty());
        let text = app.tabs[app.active].editor().unwrap().read(cx);
        let text = text.text().to_string();
        for part in ["### Ignored Policy", "policy.json |"] {
            assert!(text.contains(part), "{text}");
        }
    });
    // Linux has no pages.
    if cfg!(any(windows, target_os = "macos")) {
        let pane = |app: &Workbench| {
            let pane = app.tabs[app.active].pane()?;
            (pane.title == "Preview Policy Diagnostics").then(|| pane.id.clone())
        };
        wait_for!(|app: &Workbench, _: &App| pane(app).is_some());
        draw(cx, "policies-diagnostics");
        let id = view.read_with(cx, |app, _| pane(app).unwrap());
        let page = markdown_preview_probe::Page { view, id };
        for row in ["update.mode UpdateMode", "Policy value {\"good\":true}"] {
            let rows = "[...document.querySelectorAll('tr')].map(row => [...row.cells].map(cell => cell.innerText).join(' '))";
            let row = json!(row);
            page.until(cx, &format!("{rows}.some(row => row.startsWith({row}))"))
                .await;
        }
        #[cfg(windows)]
        page.picture(cx, "policies-diagnostics-page").await;
    }

    // Another decision counts while the window is open.
    fs::write(
        policy_file(root),
        r#"{"AllowedExtensions": {"*": true}, "ExtensionsAutoUpdate": "off"}"#,
    )
    .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(GOOD) && app.is_loaded(OTHER));
    view.read_with(cx, |app, cx| {
        assert_ne!(updates::state_name(cx), "disabled");
        assert!(logged(app, "No policy decides about update.mode any more."));
        assert!(!updates_on(app));
    });
    // The command doesn't ask first and fail then.
    update(cx, &|app, w, cx| {
        app.toast = None;
        app.command(&Cmd(auto::ENABLE), w, cx);
        assert!(told(app, "Unable to write extensions.autoUpdate"));
    });
    assert_eq!(
        find(cx, managed::FILTER),
        ["extensions.allowed", "extensions.autoUpdate"]
    );
    draw(cx, "policies-later");

    // Without the file, or with a broken one, the user decides again.
    fs::write(policy_file(root), "{").unwrap();
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(OTHER) && !app.is_loaded(GOOD));
    view.read_with(cx, |app, _| {
        assert!(logged(app, "The policies are ignored."));
        assert!(app.settings.policies.fixed.is_empty() && updates_on(app));
    });
    assert!(find(cx, managed::FILTER).is_empty());
    println!(
        "Verified settings that an administrator fixes: allowed extensions and updates, the page with the settings, a settings file, refused commands, changes while the window is open, and the diagnostics."
    );
}
