//! Which extensions may be installed and run: a list of the user, the check
//! of signatures, updates that restart the extensions, and the lists that
//! searches and reports have. The registry is a function in this process.
use super::signed_registry::{Release, archive};
use super::*;
use crate::{
    installed,
    workbench::{
        gallery::{shelves::Shelf, updates},
        quick_access::Mode,
    },
};
use gpui::AsyncApp;
use std::sync::Mutex;

const ONE: &str = "good.one";
const TWO: &str = "good.two";
const FORGED: &str = "good.forged";
const TOOL: &str = "bad.tool";
const OUTDATED: &str = "workbench.views.extensions.searchOutdated.focus";
static REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn package(publisher: &str, name: &str, version: &str) -> Vec<u8> {
    let manifest = json!({
        "publisher":publisher, "name":name, "displayName":format!("The {name} One"),
        "version":version, "engines":{"vscode":"*"}
    });
    archive(&[("extension/package.json", manifest.to_string().as_bytes())])
}

fn answer(url: &url::Url) -> Vec<u8> {
    REQUESTS.lock().unwrap().push(url.path().to_owned());
    let releases = |_: &str, name: &str| match name {
        "one" => ["2.0.0", "1.1.0", "1.0.0"].map(Release::old).into(),
        "two" => vec![
            Release {
                preview: true,
                ..Release::old("2.0.0")
            },
            Release::old("1.0.0"),
        ],
        _ => vec![Release::old("1.0.0")],
    };
    // The signature of this one is for something else.
    let other = url.path().contains("/forged/") && url.path().ends_with("/signature");
    signed_registry::answer(url, releases, |publisher, name, version| {
        let version = if other { "9.9.9" } else { version };
        package(publisher, name, version)
    })
}

fn settings_file() -> PathBuf {
    settings::profile().unwrap().join("settings.json")
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for (publisher, name) in [("good", "one"), ("good", "two"), ("bad", "tool")] {
        let file = root.with_file_name(format!("{publisher}.{name}.vsix"));
        fs::write(&file, package(publisher, name, "1.0.0")).unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
    }
    fs::write(
        root.with_file_name("other.vsix"),
        package("bad", "other", "1.0.0"),
    )
    .unwrap();
    let list = json!({"extensions.allowed": {"good": true, "bad.fine": true}});
    fs::create_dir_all(settings_file().parent().unwrap()).unwrap();
    fs::write(settings_file(), list.to_string()).unwrap();
    // What the folder would like doesn't count.
    let wish = json!({"extensions.allowed": {"*": true}, "extensions.verifySignature": false,
        "extensions.requestTimeout": 1});
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(root.join(".vscode/settings.json"), wish.to_string()).unwrap();
    crate::registry::mock_requests(answer);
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
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            let done = view.downgrade().update_in(cx, |app, w, cx| run(app, w, cx));
            done.unwrap();
            draw(cx, "");
        };
    let choose = |cx: &mut AsyncApp, text: &str| {
        fs::write(settings_file(), text).unwrap();
        view.update(cx, |app, cx| {
            app.toast = None;
            app.reload_settings(cx);
        });
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let told = |app: &Workbench, text: &str| {
        let mut toast = app.toast.iter();
        toast.any(|(_, own)| own.contains(text))
    };
    let version = |app: &Workbench, id: &str| {
        let info = app.local_info(id).map(|ext| ext.version.clone());
        info.unwrap_or_default()
    };
    let still = |app: &Workbench| {
        app.gallery.installing.is_none()
            && app.gallery.pending_install.is_none()
            && app.is_loaded(ONE)
    };
    let find = |cx: &mut AsyncApp, ids: &[&str]| {
        let ids: Vec<_> = ids.iter().map(|id| id.to_string()).collect();
        update(cx, &|app, w, cx| {
            app.toast = None;
            app.install_ids(ids.clone(), 1, w, cx);
        });
    };
    let title = "Look up the recommended extensions?";
    let look = "Check and Download for Review";

    // From the first start on, only those in the list run. The folder can't
    // add any.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(ONE) && app.is_loaded(TWO));
    let reason = "it is not in the allowed list";
    view.read_with(cx, |app, _| {
        assert!(app.is_installed(TOOL) && !app.is_loaded(TOOL));
        let text = format!("This extension is disabled because {reason}.");
        assert_eq!(app.disabled_reason(TOOL), Some(text));
        assert_eq!(app.disabled_reason(ONE), None);
    });
    update(cx, &|app, w, cx| app.show_side(Sidebar::Extensions, w, cx));
    draw(cx, "allowed-extensions-list");
    update(cx, &|app, w, cx| {
        app.open_shelf_row(Shelf::Installed, TOOL, w, cx)
    });
    draw(cx, "allowed-extensions-page");

    // Others can't come in, neither from the registry nor from a file.
    find(cx, &["bad.other"]);
    let refused = format!("bad.other cannot be installed because {reason}.");
    assert!(view.read_with(cx, |app, _| still(app) && told(app, &refused)));
    let file = root.with_file_name("other.vsix");
    update(cx, &|app, w, cx| {
        app.toast = None;
        app.install_files(vec![file.clone()], w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| still(app) && told(app, &refused));
    draw(cx, "allowed-extensions-refused");
    // Nobody asks the registry for them.
    let requests = REQUESTS.lock().unwrap().clone();
    assert!(!requests.iter().any(|path| path.contains("/other")));

    // Versions count, too.
    let versions = json!({"extensions.allowed": {ONE: ["1.0.0", "1.1.0"], TWO: "stable"}});
    choose(cx, &versions.to_string());
    update(cx, &|app, w, cx| app.command(&Cmd(updates::CHECK), w, cx));
    wait_for!(|app: &Workbench, _: &App| app.outdated_count() == 1);
    assert!(view.read_with(cx, |app, _| {
        app.newer_version(ONE).as_deref() == Some("1.1.0") && app.is_loaded(TWO)
    }));
    expect(
        cx,
        "Update good.one from 1.0.0 to 1.1.0?",
        "Update for Workspace",
    );
    update(cx, &|app, w, cx| app.update_extension(ONE, w, cx));
    wait_for!(|app: &Workbench, _: &App| still(app) && version(app, ONE) == "1.1.0");

    // A version that runs and is no longer in the list stops.
    choose(
        cx,
        r#"{"extensions.allowed": {"good.one": true, "good.two": ["3.0.0"]}}"#,
    );
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(ONE) && !app.is_loaded(TWO));
    let two = view
        .read_with(cx, |app, _| app.disabled_reason(TWO))
        .unwrap();
    assert!(two.contains("the version 1.0.0 of this extension"), "{two}");
    // A mistake in the file changes nothing.
    choose(cx, r#"{"extensions.allowed": {"#);
    wait_for!(|app: &Workbench, _: &App| told(app, "Some settings don't apply"));
    update(cx, &|app, w, cx| assert!(app.start_host(w, cx)));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(ONE));
    assert!(view.read_with(cx, |app, _| !app.is_loaded(TWO) && !app.is_loaded(TOOL)));

    // Without a list everything is allowed, but signatures have to be right
    // until the user says something else.
    choose(cx, "{}");
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(TWO) && app.is_loaded(TOOL));
    expect(cx, title, look);
    find(cx, &[FORGED]);
    wait_for!(|app: &Workbench, _: &App| still(app) && told(app, "signature"));
    assert!(!view.read_with(cx, |app, _| app.is_installed(FORGED)));
    choose(cx, r#"{"extensions.verifySignature": false}"#);
    expect(cx, title, look);
    find(cx, &[FORGED]);
    let trust = "Trust and install good.forged 1.0.0?";
    expect(cx, trust, "Install for Workspace");
    wait_for!(|app: &Workbench, _: &App| still(app) && app.is_loaded(FORGED));

    // Updates that are ready start while the user looks elsewhere, if the
    // user wants that.
    let wish = |restart: bool| {
        let wish = json!({"extensions.autoUpdate": "on", "extensions.autoUpdateDelay": 0,
            "extensions.autoRestart": restart});
        wish.to_string()
    };
    choose(cx, &wish(false));
    update(cx, &|app, w, cx| app.command(&Cmd(updates::CHECK), w, cx));
    wait_for!(|app: &Workbench, _: &App| app.ready_version(ONE) == Some("2.0.0"));
    update(cx, &|app, w, cx| {
        assert!(app.ready_notice().is_some());
        app.restart_unseen(false, w, cx);
        assert!(app.gallery.pending_install.is_none());
    });
    choose(cx, &wish(true));
    update(cx, &|app, w, cx| {
        app.restart_unseen(true, w, cx);
        app.testing.running = true;
        app.restart_unseen(false, w, cx);
        app.testing.running = false;
        assert!(app.ready_version(ONE) == Some("2.0.0") && app.gallery.pending_install.is_none());
        app.restart_unseen(false, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| still(app) && version(app, ONE) == "2.0.0");

    // The views of a search have commands while they are there.
    choose(cx, "{}");
    update(cx, &|app, w, cx| app.search_for_extensions("", w, cx));
    assert!(view.read_with(cx, |app, _| app.shelf_missing(OUTDATED)));
    update(cx, &|app, w, cx| {
        app.search_for_extensions("@outdated ", w, cx)
    });
    wait_for!(|app: &Workbench, _: &App| !app.shelf_missing(OUTDATED));
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Explorer, w, cx);
        app.command(&Cmd(OUTDATED), w, cx);
    });
    update(cx, &|app, w, _| {
        assert_eq!(app.sidebar, Sidebar::Extensions);
        assert_eq!(app.focused_shelf(w), Some(Shelf::Outdated));
    });

    // What a report is about.
    update(cx, &|app, w, cx| app.show_quick("issue ", w, cx));
    let titles = |app: &Workbench| {
        let rows = app.choices.iter();
        rows.map(|row| row.title.to_string()).collect::<Vec<_>>()
    };
    let all = [
        "Code GPUI",
        "The forged One",
        "The one One",
        "The tool One",
        "The two One",
    ];
    assert_eq!(view.read_with(cx, |app, _| titles(app)), all);
    draw(cx, "allowed-extensions-issue");
    update(cx, &|app, w, cx| {
        let query = app.query.clone();
        query.update(cx, |query, cx| query.replace_all("issue two", w, cx));
    });
    wait_for!(|app: &Workbench, _: &App| titles(app) == ["The two One"]);
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none() && app.developer.report.is_some());
    draw(cx, "allowed-extensions-report");
    view.read_with(cx, |app, _| {
        let form = app.developer.report.as_ref().unwrap();
        assert_eq!(form.subject(), "The two One");
    });
    choose(cx, r#"{"extensions.experimental.issueQuickAccess": false}"#);
    update(cx, &|app, w, cx| app.show_quick("issue ", w, cx));
    assert_eq!(
        view.read_with(cx, |app, _| app.quick_mode()),
        Some(Mode::Files)
    );
    key(cx, "escape");
    println!(
        "Verified a list of allowed extensions that no folder can change, for installed ones, files, versions and updates, packages without a check of their signature, a restart for updates while nobody looks, views of searches, and what a report is about."
    );
}
