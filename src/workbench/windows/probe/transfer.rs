//! Extensions in an exported profile, and an import that looks them up. The
//! registry is a function in this process.
use super::{
    extension_sets::{ALPHA, BETA, archived, installed},
    files::{choose, submit},
    *,
};
use crate::{
    installed,
    workbench::{
        profiles::Ask,
        smoke::signed_registry::{Release, answer},
    },
};
use std::sync::atomic::{AtomicUsize, Ordering};

const EXPORT: &str = "workbench.profiles.actions.exportProfile";
const IMPORT: &str = "workbench.profiles.actions.importProfile";
static REQUESTS: AtomicUsize = AtomicUsize::new(0);

fn press(cx: &mut AsyncApp, item: &Item, key: &'static str) {
    let key = gpui::Keystroke::parse(key).unwrap();
    item.0
        .update(cx, |_, w, cx| w.dispatch_keystroke(key, cx))
        .unwrap();
    draw(cx, item, "");
}

fn titles(app: &Workbench) -> Vec<&str> {
    app.choices.iter().map(|row| row.title.as_str()).collect()
}

/// Choose the file, and then some of what it offers.
async fn transfer(
    cx: &mut AsyncApp,
    item: &Item,
    (id, file): (&'static str, &Path),
    offered: &[&str],
    wanted: &[&str],
) {
    command(cx, item, id);
    settled(cx, "the places", |cx| {
        titles(item.1.read(cx)) == ["Local File"]
    })
    .await;
    submit(cx, item, "");
    choose(cx, item, file).await;
    settled(cx, "the preferences", |cx| {
        let all = titles(item.1.read(cx)).into_iter();
        let all: Vec<_> = all
            .filter(|title| title.starts_with("Extension "))
            .collect();
        all == offered
    })
    .await;
    draw(
        cx,
        item,
        if id == EXPORT {
            "profile-transfer-export"
        } else {
            "profile-transfer-import"
        },
    );
    for title in wanted {
        with(cx, item, |app, w, cx| {
            let title = (*title).to_owned();
            app.query
                .update(cx, |query, cx| query.set_value(title, w, cx));
            app.query_changed(w, cx);
        });
        settled(cx, "one extension", |cx| {
            titles(item.1.read(cx)) == [*title]
        })
        .await;
        press(cx, item, "space");
    }
    press(cx, item, "enter");
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    cx.update(answers::install_all);
    crate::registry::mock_requests(|url| {
        REQUESTS.fetch_add(1, Ordering::Relaxed);
        let package = |_: &str, name: &str, version: &str| archived(name, version, json!({}));
        answer(url, |_, _| vec![Release::old("2.0.0")], package)
    });
    let base = workspace::canonicalize(tmp).unwrap();
    let folder = |name: &str| {
        let folder = base.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (one, two) = (folder("one"), folder("two"));
    let own = installed::for_workspace(&one).unwrap();
    for name in ["alpha", "beta", "gamma"] {
        let file = base.join(format!("{name}.vsix"));
        fs::write(&file, archived(name, "1.0.0", json!({}))).unwrap();
        installed::stage(&file, &own).unwrap().install().unwrap();
    }
    configure(cx, json!({"files.simpleDialog.enable": true}));
    let project = workspace::Project::open(vec![one]).unwrap();
    let launch = Launch {
        project,
        ..Launch::empty(false)
    };
    cx.update(|cx| start(launch, Ask::Usual, true, None, cx));
    let window = count(cx, 1, "the window").await.remove(0);
    let loaded = |cx: &App, ids: &[&str]| {
        let app = window.1.read(cx);
        let idle = app.gallery.installing.is_none();
        idle && [ALPHA, BETA, "local.gamma"]
            .iter()
            .all(|id| app.is_loaded(id) == ids.contains(id))
    };
    settled(cx, "the extensions of the folder", |cx| {
        loaded(cx, &[ALPHA, BETA, "local.gamma"])
    })
    .await;
    expect(cx, &[("Disable local.beta for this workspace?", "Disable")]);
    with(cx, &window, |app, w, cx| {
        app.request_enablement(BETA, w, cx)
    });
    settled(cx, "the disabled extension", |cx| {
        loaded(cx, &[ALPHA, "local.gamma"])
    })
    .await;

    // The file names those that the user chooses.
    let file = base.join("saved.code-profile");
    let mut path = file.to_string_lossy().into_owned();
    if cfg!(windows) {
        path[..1].make_ascii_lowercase();
    }
    let place = json!(path);
    expect(cx, &[(&format!("Export to {place}?"), "Export")]);
    let [alpha, beta, gamma] = [
        "Extension local.alpha",
        "Extension local.beta",
        "Extension local.gamma",
    ];
    let to = (EXPORT, &*file);
    transfer(cx, &window, to, &[alpha, beta, gamma], &[alpha, beta]).await;
    settled(cx, "the file", |_| file.is_file()).await;
    let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let list: Value = serde_json::from_str(saved["extensions"].as_str().unwrap()).unwrap();
    assert_eq!(
        list,
        json!([
            {"identifier":{"id":ALPHA}, "displayName":"The alpha", "applicationScoped":false},
            {"identifier":{"id":BETA}, "displayName":"The beta", "disabled":true,
             "applicationScoped":false},
        ])
    );

    // Another folder has none of them. Nothing is sent before the question.
    let project = workspace::Project::open(vec![two.clone()]);
    with(cx, &window, |app, w, cx| {
        app.open_project(project, Place::Same, w, cx)
    });
    let in_folder = |cx: &App| {
        let mut all = items(cx).into_iter();
        all.find(|item| item.1.read(cx).workspace.root == two)
    };
    settled(cx, "the other folder", |cx| {
        in_folder(cx).is_some_and(|item| {
            let app = item.1.read(cx);
            app.installed.is_empty() && app.session.is_some()
        })
    })
    .await;
    drop(window);
    let window = cx.update(|cx| in_folder(cx)).unwrap();
    let from = (IMPORT, &*file);
    let apply = format!("Apply these preferences from {place}?");
    let look = "Look up the extensions of this profile?";
    expect(cx, &[(&apply, "Import"), (look, "Cancel")]);
    transfer(cx, &window, from, &[alpha], &[alpha]).await;
    settled(cx, "both questions", asked).await;
    settled(cx, "the end of the import", |cx| {
        window.1.read(cx).gallery.installing.is_none()
    })
    .await;
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 0);
    expect(
        cx,
        &[
            (&apply, "Import"),
            (look, "Check and Download for Review"),
            (
                "Trust and install local.alpha 2.0.0?",
                "Install for Workspace",
            ),
        ],
    );
    transfer(cx, &window, from, &[alpha], &[alpha]).await;
    settled(cx, "the imported extension", |cx| {
        let app = window.1.read(cx);
        app.gallery.installing.is_none() && app.is_loaded(ALPHA) && installed(app) == [ALPHA]
    })
    .await;
    assert!(REQUESTS.load(Ordering::Relaxed) > 0);

    command(cx, &window, QUIT);
    drop(window);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified an exported profile with the chosen extensions, and an import that asks before it looks anything up and before it installs."
    );
}
