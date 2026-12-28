//! Extensions for all profiles, in windows with other folders and profiles.
//! The packages are files, and nobody asks the registry.
use super::{
    extension_sets::{ALPHA, BETA, act, archived, installed, named, page},
    *,
};
use crate::{
    installed,
    workbench::{
        gallery::everywhere::TOGGLE,
        profiles::{Ask, page::Act},
    },
};

const GAMMA: &str = "local.gamma";

fn version(app: &Workbench, id: &str) -> Option<String> {
    app.local_info(id).map(|ext| ext.version.clone())
}

/// The folder that an extension runs from.
fn home(app: &Workbench, id: &str) -> PathBuf {
    let start = format!("{id}-{}-", version(app, id).unwrap());
    let is_own = |root: &&PathBuf| {
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&start)
    };
    let roots = &app.host.as_ref().unwrap().extension_roots;
    let root = roots.iter().find(is_own).unwrap().clone();
    assert_eq!(root.parent().unwrap().file_name().unwrap(), "unpacked");
    root
}

/// What a window has and runs, sorted by name.
fn has(app: &Workbench, ids: &[&str]) -> bool {
    app.gallery.installing.is_none()
        && installed(app) == ids
        && [ALPHA, BETA, GAMMA]
            .iter()
            .all(|id| app.is_loaded(id) == ids.contains(id))
}

fn toggle(cx: &mut AsyncApp, item: &Item, id: &str) {
    with(cx, item, |app, w, cx| {
        assert!(app.named_request(TOGGLE, id, w, cx));
    });
}

/// Wait for the message about another window, and restart the extensions.
async fn follow(cx: &mut AsyncApp, item: &Item) {
    let notice = |app: &Workbench| {
        let mut all = app.notices.list.items().iter();
        let found = all.find(|notice| notice.text.shown.starts_with("Another window changed"));
        found.map(|notice| notice.id)
    };
    settled(cx, "the message about another window", |cx| {
        notice(item.1.read(cx)).is_some()
    })
    .await;
    with(cx, item, |app, w, cx| {
        let id = notice(app).unwrap();
        app.press_notice(id, 0, w, cx);
    });
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let folder = |name: &str| {
        let folder = base.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (one, two) = (folder("one"), folder("two"));
    let file = |name: &str, version: &str, extra: Value| {
        let file = base.join(format!("{name}-{version}.vsix"));
        fs::write(&file, archived(name, version, extra)).unwrap();
        file
    };
    let own = installed::for_workspace(&one).unwrap();
    let pack = json!({"extensionPack": [BETA]});
    for file in [
        file("alpha", "1.0.0", pack.clone()),
        file("beta", "1.0.0", json!({})),
        file("gamma", "1.0.0", json!({})),
    ] {
        installed::stage(&file, &own).unwrap().install().unwrap();
    }
    let at = |folder: &Path| {
        let project = workspace::Project::open(vec![folder.to_owned()]).unwrap();
        Launch {
            project,
            ..Launch::empty(false)
        }
    };
    cx.update(|cx| start(at(&one), Ask::Usual, true, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "the extensions of the folder", |cx| {
        has(first.1.read(cx), &[ALPHA, BETA, GAMMA])
    })
    .await;
    let kept = first.1.read_with(cx, |app, _| home(app, BETA));
    let seen = kept.join("seen.txt");
    fs::write(&seen, "Beta was here").unwrap();
    with(cx, &first, |app, w, cx| {
        let project = workspace::Project::open(vec![two.clone()]);
        app.open_project(project, Place::New, w, cx)
    });
    count(cx, 2, "the second window").await;
    let second = cx.update(|cx| {
        let mut all = items(cx).into_iter();
        all.find(|item| item.0 != first.0).unwrap()
    });
    settled(cx, "another folder without extensions", |cx| {
        let app = second.1.read(cx);
        app.session.is_some() && app.workspace.root == two && has(app, &[])
    })
    .await;

    // Nothing happens before the user agrees. The pack brings its member.
    let question = "Apply The alpha to all profiles?";
    expect(cx, &[(question, "Cancel")]);
    toggle(cx, &first, ALPHA);
    settled(cx, "the question", asked).await;
    let shared = |cx: &App, item: &Item| {
        let all = item.1.read(cx).gallery.everywhere.iter();
        all.cloned().collect::<Vec<_>>()
    };
    assert!(cx.update(|cx| shared(cx, &first)).is_empty());
    expect(cx, &[(question, "Apply to all Profiles")]);
    toggle(cx, &first, ALPHA);
    settled(cx, "extensions for all", |cx| {
        shared(cx, &first) == [ALPHA, BETA]
    })
    .await;
    with(cx, &first, |app, _, _| {
        assert_eq!(app.extension_scope(ALPHA), "all profiles");
        assert_eq!(app.extension_scope(GAMMA), "this workspace");
    });

    // The other folder gets both, and runs them when the user says so.
    follow(cx, &second).await;
    settled(cx, "both in the other folder", |cx| {
        has(second.1.read(cx), &[ALPHA, BETA])
    })
    .await;

    // An extension finds what it left in its folder, whoever starts it.
    assert_eq!(second.1.read_with(cx, |app, _| home(app, BETA)), kept);
    assert!(seen.exists());

    // So does a profile that starts without any.
    with(cx, &first, |app, w, cx| app.show_profiles(None, w, cx));
    act(cx, &first, Act::New);
    act(cx, &first, Act::Create);
    let bare = with(cx, &first, |app, _, _| page(app).chosen.clone().unwrap());
    settled(cx, "the page of a new profile", |cx| {
        let app = first.1.read(cx);
        let marked = page(app).extensions.list.iter().all(|row| row.everywhere);
        named(app) == ["The alpha", "The beta"] && marked
    })
    .await;
    draw(cx, &first, "extension-everywhere-page");
    act(cx, &first, Act::Use);
    settled(cx, "both in the new profile", |cx| {
        has(first.1.read(cx), &[ALPHA, BETA])
    })
    .await;
    draw(cx, &first, "extension-everywhere-profile");

    // An update in this profile reaches the other window.
    let new = file("alpha", "2.0.0", pack);
    let update = "Update local.alpha from 1.0.0 to 2.0.0?";
    expect(cx, &[(update, "Update for Profile")]);
    with(cx, &first, |app, w, cx| app.install_files(vec![new], w, cx));
    settled(cx, "the update", |cx| {
        let app = first.1.read(cx);
        has(app, &[ALPHA, BETA]) && version(app, ALPHA).as_deref() == Some("2.0.0")
    })
    .await;
    follow(cx, &second).await;
    settled(cx, "the update in the other folder", |cx| {
        let app = second.1.read(cx);
        has(app, &[ALPHA, BETA]) && version(app, ALPHA).as_deref() == Some("2.0.0")
    })
    .await;

    first.1.read_with(cx, |app, _| {
        assert_ne!(home(app, ALPHA), kept);
        assert_eq!(home(app, BETA), kept);
    });
    assert!(seen.exists());

    // The folder where the user ends it keeps both. The profile only had
    // them because all have them.
    toggle(cx, &second, ALPHA);
    settled(cx, "the end for all", |cx| shared(cx, &second).is_empty()).await;
    follow(cx, &first).await;
    settled(cx, "a profile without extensions", |cx| {
        has(first.1.read(cx), &[])
    })
    .await;
    with(cx, &second, |app, _, _| {
        assert!(has(app, &[ALPHA, BETA]));
        assert_eq!(app.extension_scope(ALPHA), "this workspace");
    });

    // Removing it for all leaves it where the user installed it.
    expect(
        cx,
        &[("Apply The beta to all profiles?", "Apply to all Profiles")],
    );
    toggle(cx, &second, BETA);
    follow(cx, &first).await;
    settled(cx, "one for the profile", |cx| {
        has(first.1.read(cx), &[BETA])
    })
    .await;
    expect(
        cx,
        &[("Uninstall local.beta.vsix from all profiles?", "Uninstall")],
    );
    with(cx, &first, |app, w, cx| {
        let path = app.installed_package(BETA).cloned().unwrap();
        app.uninstall_vsix(path, w, cx);
    });
    settled(cx, "the removal", |cx| {
        let app = first.1.read(cx);
        has(app, &[]) && app.gallery.everywhere.is_empty()
    })
    .await;
    settled(cx, "the other folder keeps its own", |cx| {
        shared(cx, &second).is_empty() && has(second.1.read(cx), &[ALPHA, BETA])
    })
    .await;
    let set = settings::profile().unwrap().join("profiles").join(&bare);
    assert!(installed::list(&set.join("extensions")).unwrap().is_empty());
    assert_eq!(installed::list(&own).unwrap().len(), 3);

    command(cx, &first, QUIT);
    drop((first, second));
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified an extension and its pack for all profiles after a question, in another folder and in a new profile, an update for all, how both end, and that an extension keeps its unpacked folder."
    );
}
