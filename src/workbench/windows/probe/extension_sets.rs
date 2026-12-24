//! Profiles with extensions of their own, in several windows and folders.
//! The packages are files, and nobody asks the registry.
use super::*;
use crate::{
    installed,
    workbench::{
        profiles::{
            Ask, Part, SAVE_AS,
            page::{Act, Page, Source},
        },
        smoke::signed_registry::archive,
    },
};

pub(super) const ALPHA: &str = "local.alpha";
pub(super) const BETA: &str = "local.beta";

/// A package with more in its manifest.
pub(super) fn archived(name: &str, version: &str, extra: Value) -> Vec<u8> {
    let mut manifest = json!({"name":name, "publisher":"local", "version":version,
        "displayName":"%name%", "main":"./main.js", "engines":{"vscode":"*"}});
    for (key, value) in extra.as_object().unwrap() {
        manifest[key] = value.clone();
    }
    let texts = json!({"name": format!("The {name}")});
    archive(&[
        ("extension/package.json", manifest.to_string().as_bytes()),
        ("extension/package.nls.json", texts.to_string().as_bytes()),
        ("extension/main.js", b"exports.activate = () => {};"),
    ])
}

pub(super) fn page(app: &Workbench) -> &Page {
    let mut pages = app.tabs.iter().filter_map(|tab| match tab {
        Tab::Profiles(page) => Some(&**page),
        _ => None,
    });
    pages.next().expect("no page for profiles")
}

pub(super) fn act(cx: &mut AsyncApp, item: &Item, act: Act) {
    with(cx, item, |app, w, cx| app.profile_action(act, w, cx));
    draw(cx, item, "");
}

/// The IDs of the packages of a window, with a minus if they are off.
pub(super) fn installed(app: &Workbench) -> Vec<String> {
    let ids = app.installed.iter().map(|path| {
        let id = path.file_stem().unwrap().to_str().unwrap();
        let off = app.explicitly_disabled(id);
        format!("{}{id}", if off { "-" } else { "" })
    });
    ids.collect()
}

/// Those that the page of a profile names.
pub(super) fn named(app: &Workbench) -> Vec<&str> {
    let rows = page(app).extensions.list.iter();
    rows.map(|row| row.name.as_str()).collect()
}

fn runs(app: &Workbench, ids: &[&str]) -> bool {
    let ready = app.gallery.installing.is_none();
    ready
        && [ALPHA, BETA]
            .iter()
            .all(|id| app.is_loaded(id) == ids.contains(id))
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let folder = |name: &str| {
        let folder = base.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (one, two) = (folder("one"), folder("two"));
    let file = |name: &str| {
        let file = base.join(format!("{name}.vsix"));
        fs::write(&file, archived(name, "1.0.0", json!({}))).unwrap();
        file
    };
    let own = installed::for_workspace(&one).unwrap();
    let staged = installed::stage(&file("alpha"), &own).unwrap();
    staged.install().unwrap();
    let data = settings::profile().unwrap();
    let state = |cx: &mut AsyncApp, item: &Item, change: fn(&mut Workbench) -> Vec<String>| {
        with(cx, item, |app, _, _| change(app))
    };

    // Default has the extensions of the folder.
    let project = workspace::Project::open(vec![one.clone()]).unwrap();
    let launch = Launch {
        project,
        ..Launch::empty(false)
    };
    cx.update(|cx| start(launch, Ask::Usual, true, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "the extension of the folder", |cx| {
        runs(first.1.read(cx), &[ALPHA])
    })
    .await;
    with(cx, &first, |app, w, cx| app.show_profiles(None, w, cx));
    settled(cx, "the extensions of Default", |cx| {
        named(first.1.read(cx)) == ["The alpha"]
    })
    .await;
    draw(cx, &first, "profile-extensions-default");

    // A copy of it starts with the same ones, and has a folder for them.
    command(cx, &first, SAVE_AS);
    with(cx, &first, |app, w, cx| {
        let input = page(app).name.clone();
        input.update(cx, |input, cx| input.replace_all("Work", w, cx));
    });
    draw(cx, &first, "profile-extensions-draft");
    act(cx, &first, Act::Create);
    settled(cx, "the copy", |cx| {
        let app = first.1.read(cx);
        page(app).draft.is_none() && named(app) == ["The alpha"]
    })
    .await;
    let work = with(cx, &first, |app, _, _| page(app).chosen.clone().unwrap());
    let set = data.join("profiles").join(&work).join("extensions");
    assert!(set.join("local.alpha.vsix").is_file(), "{}", set.display());
    act(cx, &first, Act::Use);
    with(cx, &first, |app, _, _| {
        assert_eq!(app.gallery.profile.scope(), "profile “Work”");
        assert!(app.installed[0].starts_with(&set));
    });
    settled(cx, "the copied extension", |cx| {
        runs(first.1.read(cx), &[ALPHA])
    })
    .await;

    // What it installs belongs to the profile, not to the folder.
    let question = "Install local.beta 1.0.0?";
    let trust = format!("Trust and {}", question.to_lowercase());
    expect(cx, &[(&trust, "Install for Profile")]);
    let beta = file("beta");
    with(cx, &first, |app, w, cx| {
        app.install_files(vec![beta], w, cx)
    });
    settled(cx, "the second extension", |cx| {
        runs(first.1.read(cx), &[ALPHA, BETA])
    })
    .await;
    assert!(set.join("local.beta.vsix").is_file());
    assert_eq!(installed::list(&own).unwrap().len(), 1);
    draw(cx, &first, "profile-extensions-view");
    with(cx, &first, |app, w, cx| {
        app.show_profiles(Some(work.clone()), w, cx)
    });
    settled(cx, "the page with both", |cx| {
        named(first.1.read(cx)) == ["The alpha", "The beta"]
    })
    .await;
    draw(cx, &first, "profile-extensions-page");

    // Another folder with this profile has the same ones.
    act(cx, &first, Act::Window);
    let second = count(cx, 2, "a window with the profile").await.remove(1);
    let project = workspace::Project::open(vec![two.clone()]);
    with(cx, &second, |app, w, cx| {
        app.open_project(project, Place::Same, w, cx)
    });
    let in_folder = |cx: &App| {
        let mut all = items(cx).into_iter();
        all.find(|item| item.1.read(cx).workspace.root == two)
    };
    settled(cx, "both in the other folder", |cx| {
        in_folder(cx).is_some_and(|item| runs(item.1.read(cx), &[ALPHA, BETA]))
    })
    .await;
    drop(second);
    let second = cx.update(|cx| in_folder(cx)).unwrap();
    assert!(
        !installed::for_workspace(&two)
            .unwrap()
            .join("local.alpha.vsix")
            .exists()
    );

    // One window disables an extension. The other one says so and follows.
    expect(
        cx,
        &[("Disable local.alpha for profile “Work”?", "Disable")],
    );
    with(cx, &second, |app, w, cx| {
        app.request_enablement(ALPHA, w, cx)
    });
    settled(cx, "the disabled extension", |cx| {
        runs(second.1.read(cx), &[BETA])
    })
    .await;
    let notice = |app: &Workbench| {
        let mut all = app.notices.list.items().iter();
        let found = all.find(|notice| notice.text.shown.starts_with("Another window changed"));
        found.map(|notice| notice.id)
    };
    settled(cx, "the message in the first window", |cx| {
        notice(first.1.read(cx)).is_some()
    })
    .await;
    draw(cx, &first, "profile-extensions-changed");
    assert_eq!(
        state(cx, &first, |app| installed(app)),
        ["-local.alpha", BETA]
    );
    with(cx, &first, |app, w, cx| {
        assert!(app.is_loaded(ALPHA) && notice(app).is_some());
        let id = notice(app).unwrap();
        app.press_notice(id, 0, w, cx);
    });
    settled(cx, "the restart", |cx| {
        let app = first.1.read(cx);
        runs(app, &[BETA]) && notice(app).is_none()
    })
    .await;
    with(cx, &second, |app, _, _| assert!(notice(app).is_none()));

    // A profile without anything has no extensions in this folder either.
    act(cx, &first, Act::New);
    act(cx, &first, Act::Create);
    let bare = with(cx, &first, |app, _, _| page(app).chosen.clone().unwrap());
    act(cx, &first, Act::Use);
    settled(cx, "no extensions", |cx| runs(first.1.read(cx), &[])).await;
    assert!(state(cx, &first, |app| installed(app)).is_empty());
    draw(cx, &first, "profile-extensions-none");
    // It shares those of the folder when the user says so.
    act(cx, &first, Act::Show(Some(bare.clone())));
    act(cx, &first, Act::Take(Part::Extensions, Source::Default));
    settled(cx, "those of the folder", |cx| {
        let app = first.1.read(cx);
        runs(app, &[ALPHA]) && named(app) == ["The alpha"]
    })
    .await;
    draw(cx, &first, "profile-extensions-shared");

    // A new name reaches the window with the profile.
    act(cx, &first, Act::Show(Some(work.clone())));
    with(cx, &first, |app, w, cx| {
        let input = page(app).name.clone();
        input.update(cx, |input, cx| input.replace_all("Job", w, cx));
    });
    settled(cx, "the new name", |cx| {
        second.1.read(cx).gallery.profile.scope() == "profile “Job”"
    })
    .await;

    // The packages go away together with the profile.
    expect(
        cx,
        &[(
            "Are you sure you want to delete the profile 'Job'?",
            "Delete",
        )],
    );
    act(cx, &first, Act::Delete);
    settled(cx, "the deleted profile", |cx| {
        let app = second.1.read(cx);
        !set.exists() && app.installed.is_empty() && runs(app, &[])
    })
    .await;
    assert_eq!(state(cx, &first, |app| installed(app)), [ALPHA]);

    command(cx, &first, QUIT);
    drop((first, second));
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified profiles with their own extensions in several folders, a copy of those of a folder, a change in another window, a profile without any, and one that shares them."
    );
}
