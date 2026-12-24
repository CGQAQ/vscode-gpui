//! Extensions that update themselves, pre-releases, certain versions and
//! downloaded packages. The registry is a function in this process that
//! signs what it sends.
use super::signed_registry::{Release, archive};
use super::*;
use crate::{
    installed,
    workbench::gallery::{auto, manage, releases, updates},
};
use gpui::AsyncApp;
use std::sync::Mutex;

const STEADY: &str = "local.steady";
const FRESH: &str = "local.fresh";
const GROWING: &str = "local.growing";
const MOVING: &str = "local.moving";
static REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn package(name: &str, version: &str) -> Vec<u8> {
    let mut manifest = json!({
        "publisher":"local", "name":name, "displayName":format!("Local {name}"),
        "description":format!("The {name} one"), "version":version, "engines":{"vscode":"*"}
    });
    let mut files = vec![];
    if name == "growing" && version != "1.0.0" {
        manifest["main"] = json!("main.js");
        files.push(("extension/main.js", &b"exports.activate = () => {}"[..]));
    }
    let manifest = serde_json::to_vec(&manifest).unwrap();
    files.push(("extension/package.json", &manifest));
    archive(&files)
}

/// What the registry has.
fn releases(name: &str) -> Vec<Release> {
    match name {
        "moving" => vec![
            Release {
                preview: true,
                ..Release::old("1.2.0")
            },
            Release::old("1.0.0"),
            Release::old("0.9.0"),
        ],
        "fresh" => vec![Release {
            date: jiff::Timestamp::now().to_string(),
            ..Release::old("1.1.0")
        }],
        _ => vec![Release::old("1.1.0")],
    }
}

fn answer(url: &url::Url) -> Vec<u8> {
    REQUESTS.lock().unwrap().push(url.path().to_owned());
    let releases = |_: &str, name: &str| releases(name);
    signed_registry::answer(url, releases, |_, name, version| package(name, version))
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for name in ["steady", "fresh", "growing", "moving"] {
        let file = root.with_file_name(format!("{name}.vsix"));
        fs::write(&file, package(name, "1.0.0")).unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
        fs::remove_file(file).unwrap();
    }
    crate::registry::mock_requests(answer);
}

/// The packages that somebody downloaded since the last call.
fn downloads() -> Vec<String> {
    let requests = std::mem::take(&mut *REQUESTS.lock().unwrap());
    let packages = requests.iter().filter(|path| path.ends_with("/vsix"));
    packages
        .map(|path| {
            path.trim_start_matches("/api/file/local/")
                .replace("/vsix", "")
        })
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let act = |cx: &mut AsyncApp, id: &'static str, extension: &str| {
        let done = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.release_command(id, extension, w, cx));
        assert!(done.unwrap(), "{id}");
        draw(cx, "");
    };
    let version = |cx: &AsyncApp, id: &str| {
        view.read_with(cx, |app, _| {
            app.local_info(id).map(|ext| ext.version.clone()).unwrap()
        })
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };

    // A check downloads nothing while nobody asked for more.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(MOVING));
    run(cx, updates::CHECK);
    wait_for!(|app: &Workbench, _: &App| app.outdated_count() == 3);
    view.read_with(cx, |app, _| {
        assert!(app.settings.user[auto::AUTO_UPDATE].is_null());
        assert!(!app.updates_itself(STEADY) && !app.gallery.auto.is_ready());
    });
    assert!(downloads().is_empty());
    draw(cx, "extension-updates-found");

    // One extension updates itself, up to the restart that the user decides.
    act(cx, auto::TOGGLE, STEADY);
    wait_for!(|app: &Workbench, _: &App| app.ready_version(STEADY) == Some("1.1.0"));
    assert_eq!(downloads(), ["steady/1.1.0"]);
    assert_eq!(version(cx, STEADY), "1.0.0");
    view.update(cx, |app, cx| {
        app.toast = None;
        let text = app.ready_notice().unwrap();
        assert!(text.contains("local.steady 1.1.0"), "{text}");
        cx.notify();
    });
    draw(cx, "extension-updates-ready");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.search_for_extensions("@restartRequired ", w, cx)
        })
        .unwrap();
    draw(cx, "extension-updates-waiting");

    // For all, some still need the user: one that is new and one that has
    // code only now.
    expect(
        cx,
        "Do you want to enable auto update for extensions?",
        "Cancel",
    );
    run(cx, auto::ENABLE);
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    expect(
        cx,
        "Do you want to enable auto update for extensions?",
        "Enable",
    );
    run(cx, auto::ENABLE);
    wait_for!(|app: &Workbench, _: &App| {
        let mut lines = app.output.iter();
        lines.any(|line| line.contains("local.growing did not update itself. It has code now"))
    });
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.user[auto::AUTO_UPDATE], "on");
        assert!([STEADY, FRESH, GROWING].map(|id| app.updates_itself(id)) == [true; 3]);
        assert!(app.ready_version(GROWING).is_none() && app.ready_version(FRESH).is_none());
        let text = app.update_time(FRESH).unwrap();
        assert!(text.contains("in 12 hours"), "{text}");
    });
    assert!(!downloads().iter().any(|name| name.starts_with("fresh")));
    run(cx, manage::RESTART);
    wait_for!(|app: &Workbench, _: &App| {
        app.local_info(STEADY)
            .is_some_and(|ext| ext.version == "1.1.0")
            && app.gallery.pending_install.is_none()
    });
    view.read_with(cx, |app, _| {
        assert!(!app.gallery.auto.is_ready() && app.outdated_count() == 2);
    });

    // Pre-releases, and back to the releases, which are older.
    assert!(view.read_with(cx, |app, _| {
        app.release_available(releases::TO_PREVIEW, MOVING)
            && !app.release_available(releases::TO_RELEASE, MOVING)
    }));
    expect(
        cx,
        "Update local.moving from 1.0.0 to 1.2.0?",
        "Update for Workspace",
    );
    act(cx, releases::TO_PREVIEW, MOVING);
    wait_for!(|app: &Workbench, _: &App| {
        app.local_info(MOVING)
            .is_some_and(|ext| ext.version == "1.2.0")
            && app.gallery.channels.previews(MOVING)
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.preview_local(MOVING, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.gallery.installing.is_none());
    draw(cx, "extension-updates-preview");
    expect(
        cx,
        "Downgrade local.moving from 1.2.0 to 1.0.0?",
        "Downgrade for Workspace",
    );
    // Without a name, a command is about the open page.
    run(cx, releases::SWITCH);
    wait_for!(|app: &Workbench, _: &App| {
        app.local_info(MOVING)
            .is_some_and(|ext| ext.version == "1.0.0")
            && !app.gallery.channels.previews(MOVING)
    });

    // A version that the user chose stays.
    wait_for!(|app: &Workbench, _: &App| app.gallery.installing.is_none());
    act(cx, releases::ANOTHER, MOVING);
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2);
    view.read_with(cx, |app, _| {
        assert_eq!(app.choices[1].title, "0.9.0");
        assert!(app.updates_itself(MOVING));
    });
    draw(cx, "extension-updates-versions");
    expect(
        cx,
        "Downgrade local.moving from 1.0.0 to 0.9.0?",
        "Downgrade for Workspace",
    );
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.local_info(MOVING)
            .is_some_and(|ext| ext.version == "0.9.0")
            && app.gallery.channels.pinned(MOVING)
    });
    assert!(!view.read_with(cx, |app, _| app.updates_itself(MOVING)));
    downloads();
    act(cx, auto::TOGGLE, MOVING);
    assert!(view.read_with(cx, |app, _| {
        app.updates_itself(MOVING) && !app.gallery.channels.pinned(MOVING)
    }));

    // Packages as files, in a folder that the user names.
    view.update(cx, |app, _| {
        app.settings.user["files.simpleDialog.enable"] = json!(true)
    });
    let folder = root.parent().unwrap().to_owned();
    act(cx, releases::DOWNLOAD_PREVIEW, MOVING);
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Path(_))));
    draw(cx, "extension-updates-folder");
    key(cx, "enter");
    let file = folder.join("local.moving-1.2.0.vsix");
    wait_for!(|_: &Workbench, _: &App| file.exists());
    assert_eq!(fs::read(&file).unwrap(), package("moving", "1.2.0"));
    wait_for!(
        |app: &Workbench, _: &App| app.toast.as_ref().is_some_and(|(_, text)| {
            text.starts_with("Downloaded ") && text.ends_with("local.moving-1.2.0.vsix")
        })
    );
    act(cx, releases::DOWNLOAD_OTHER, MOVING);
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 3);
    draw(cx, "extension-updates-save");
    for _ in 0..2 {
        key(cx, "down");
    }
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Path(_))));
    key(cx, "enter");
    let file = folder.join("local.moving-0.9.0.vsix");
    wait_for!(|_: &Workbench, _: &App| file.exists());
    // What is there already stays.
    act(cx, releases::DOWNLOAD_PREVIEW, MOVING);
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Path(_))));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let mut toast = app.toast.iter();
        toast.any(|(level, text)| level == "error" && text.contains("already exists"))
    });
    assert_eq!(version(cx, MOVING), "0.9.0");

    expect(
        cx,
        "Do you want to disable auto update for extensions?",
        "Disable",
    );
    run(cx, auto::DISABLE);
    wait_for!(|app: &Workbench, _: &App| app.settings.user[auto::AUTO_UPDATE] == "off");
    view.read_with(cx, |app, cx| {
        assert!(!app.updates_itself(STEADY) && answers::done(cx));
    });
    println!(
        "Verified extensions that update themselves after a check, with a delay and a restart that the user decides, pre-releases, certain versions and downloaded packages."
    );
}
