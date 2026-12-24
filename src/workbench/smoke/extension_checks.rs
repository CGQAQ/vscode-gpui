//! Settings of the Extensions view: a check for updates that nobody has to
//! start, and pages that close with the view. The registry is a function in
//! this process.
use super::*;
use crate::{installed, workbench::gallery::updates::AUTO};
use gpui::AsyncApp;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

const CLOSE: &str = "extensions.closeExtensionDetailsOnViewChange";
static REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static BROKEN: AtomicBool = AtomicBool::new(false);

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    for name in ["helper", "steady"] {
        let manifest = json!({
            "publisher":"local", "name":name, "displayName":format!("Local {name}"),
            "version":"1.0.0", "engines":{"vscode":"*"}
        });
        let file = root.with_file_name(format!("{name}.vsix"));
        let mut zip = ZipWriter::new(fs::File::create(&file).unwrap());
        zip.start_file("extension/package.json", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&serde_json::to_vec(&manifest).unwrap())
            .unwrap();
        zip.finish().unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
    }
    crate::registry::mock_requests(|url| {
        // Only lookups of versions may arrive here, never a download.
        assert_eq!(url.path(), "/api/v2/-/query", "{url}");
        let params = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        let id = params["extensionId"].to_string();
        let found = id == "local.helper" && params["targetPlatform"] == "universal";
        REQUESTS.lock().unwrap().push(id);
        if BROKEN.load(Ordering::Relaxed) {
            return b"offline".to_vec();
        }
        let list = if found {
            vec![json!({
                "namespace":"local", "name":"helper", "version":"2.0.0",
                "engines":{"vscode":"*"}, "targetPlatform":"universal",
                "files":{
                    "download":"https://open-vsx.org/api/helper.vsix",
                    "sha256":"https://open-vsx.org/api/helper.sha256"
                }
            })]
        } else {
            vec![]
        };
        let answer = json!({"offset":0, "totalSize":list.len(), "extensions":list});
        serde_json::to_vec(&answer).unwrap()
    });
}

fn requests() -> std::collections::BTreeSet<String> {
    std::mem::take(&mut *REQUESTS.lock().unwrap())
        .into_iter()
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    macro_rules! rest {
        () => {
            cx.background_executor()
                .timer(Duration::from_millis(2500))
                .await
        };
    }
    let show = |cx: &mut AsyncApp, side: Sidebar| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_side(side, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.preview_local("local.helper", w, cx))
            .unwrap();
        draw(cx, "");
    };
    let pages = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let tabs = app.tabs.iter();
            let count = tabs.filter(|tab| matches!(tab, Tab::Extension(_))).count();
            (count, app.tabs.len())
        })
    };

    // Nothing is sent unless the user's own settings ask for it.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("local.helper"));
    view.update(cx, |app, _| {
        assert!(app.settings.user[AUTO].is_null());
        app.settings.workspace[AUTO] = json!(true);
    });
    rest!();
    assert!(requests().is_empty());

    // The check marks an extension, and disturbs nobody.
    show(cx, Sidebar::Explorer);
    view.update(cx, |app, cx| {
        app.toast = None;
        app.settings.user[AUTO] = json!(true);
        app.simulate_metered(true, cx);
    });
    rest!();
    assert!(requests().is_empty(), "A metered connection has to wait");
    view.update(cx, |app, cx| app.simulate_metered(false, cx));
    wait_for!(|app: &Workbench, _: &App| app.outdated_count() == 1);
    assert_eq!(
        requests().into_iter().collect::<Vec<_>>(),
        [
            "code-gpui.workbench-extension",
            "local.helper",
            "local.steady"
        ]
    );
    draw(cx, "extension-checks-checked");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.newer_version("local.helper").as_deref(), Some("2.0.0"));
        assert!(app.toast.is_none() && app.gallery.term(cx).is_empty());
        assert_eq!(app.sidebar, Sidebar::Explorer);
    });
    rest!();
    assert!(requests().is_empty(), "One check is enough for 12 hours");

    // Without a connection the mark stays, and only Output has the reason.
    BROKEN.store(true, Ordering::Relaxed);
    view.update(cx, |app, _| app.settings.user[AUTO] = json!(false));
    rest!();
    assert!(requests().is_empty());
    view.update(cx, |app, _| app.settings.user[AUTO] = json!(true));
    wait_for!(|app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|line| line.contains("Could not check for updates of local.helper")));
    view.read_with(cx, |app, _| {
        assert_eq!(app.outdated_count(), 1);
        assert!(app.toast.is_none());
    });

    // Pages stay by default.
    show(cx, Sidebar::Extensions);
    open(cx);
    let (count, all) = pages(cx);
    assert_eq!(count, 1);
    show(cx, Sidebar::Search);
    assert_eq!(pages(cx), (1, all));
    show(cx, Sidebar::Extensions);
    view.update(cx, |app, _| app.settings.user[CLOSE] = json!(true));
    // The view that is there already doesn't count as a change.
    show(cx, Sidebar::Extensions);
    assert_eq!(pages(cx), (1, all));
    draw(cx, "extension-checks-page");
    show(cx, Sidebar::Search);
    assert_eq!(pages(cx), (0, all - 1));
    view.read_with(cx, |app, _| assert_eq!(app.sidebar, Sidebar::Search));
    draw(cx, "extension-checks-closed");
    println!(
        "Verified a quiet check for extension updates that only the user can turn on, and extension pages that close with their view."
    );
}
