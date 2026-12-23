//! Commands for all installed extensions, for several VSIX files at once and
//! for a row of the Extensions view. The registry is a function here.
use super::*;
use crate::{
    installed::{self, enablement},
    workbench::gallery::manage,
};
use gpui::AsyncApp;

const INSPECTOR: &str = "code-gpui.workbench-extension";
const HELPER: &str = "local.helper";

fn package(file: &Path, name: &str, version: &str) {
    let manifest = json!({
        "publisher":"local", "name":name, "displayName":format!("Local {name}"),
        "version":version, "description":"Counts stripes", "engines":{"vscode":"*"}
    });
    let mut zip = ZipWriter::new(fs::File::create(file).unwrap());
    zip.start_file("extension/package.json", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.finish().unwrap();
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    let file = root.with_file_name("helper.vsix");
    package(&file, "helper", "1.0.0");
    installed::stage(&file, &dir).unwrap().install().unwrap();
    enablement::change(&dir, &Default::default(), HELPER, false).unwrap();
    package(&root.join("one.vsix"), "one", "1.0.0");
    package(&root.join("helper.vsix"), "helper", "1.1.0");
    crate::registry::mock_requests(|url| {
        assert_eq!(url.path(), "/api/v2/-/query", "{url}");
        let params = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(params["extensionId"], HELPER);
        let list = if params["targetPlatform"] == "universal" {
            json!([{
                "namespace":"local", "name":"helper", "version":"1.2.0",
                "engines":{"vscode":"*"}, "targetPlatform":"universal",
                "files":{
                    "download":"https://open-vsx.org/api/helper.vsix",
                    "sha256":"https://open-vsx.org/api/helper.sha256"
                }
            }])
        } else {
            json!([])
        };
        let count = list.as_array().unwrap().len();
        serde_json::to_vec(&json!({"offset":0, "totalSize":count, "extensions":list})).unwrap()
    });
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
    let answer = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let ask = |cx: &mut AsyncApp, id: &'static str, arg: Value| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.native_command(id, &arg, w, cx))
            .unwrap()
    };
    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded(INSPECTOR) && app.explicitly_disabled(HELPER)
    );

    // One question for all of them. Cancel changes nothing.
    run(cx, "extensions");
    let question = format!("Disable {INSPECTOR} for this workspace?");
    answer(cx, &question, "Cancel");
    run(cx, manage::DISABLE_ALL);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(INSPECTOR));
    answer(cx, &question, "Disable");
    run(cx, manage::DISABLE_HERE);
    wait_for!(
        |app: &Workbench, _: &App| app.explicitly_disabled(INSPECTOR)
            && app.gallery.inactive.len() == 2
    );
    draw(cx, "extensions-all-disabled");
    run(cx, manage::DISABLE_ALL);
    wait_for!(|app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|line| line.contains("All installed extensions are already disabled.")));
    answer(cx, "Enable 2 extensions for this workspace?", "Enable");
    run(cx, manage::ENABLE_ALL);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(INSPECTOR) && app.is_loaded(HELPER));

    // The files that are selected in Explorer share one review.
    let files = ["one.vsix", "helper.vsix"].map(|name| root.join(name));
    view.update(cx, |app, _| {
        for (path, toggle) in files.iter().zip([false, true]) {
            app.explorer
                .selection
                .pick(&app.workspace, path, toggle, false);
        }
    });
    answer(
        cx,
        "Trust and install 2 extensions?",
        "Install All for Workspace",
    );
    run(cx, manage::FILES);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("local.one")
        && (app.local_info(HELPER)).is_some_and(|ext| ext.version == "1.1.0")
        && app.gallery.installing.is_none());
    draw(cx, "extensions-installed-together");
    // An extension can name a file, but not one from the web.
    answer(
        cx,
        "Uninstall local.one.vsix from this workspace?",
        "Uninstall",
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let path = app.installed_package("local.one").unwrap().clone();
            app.uninstall_vsix(path, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !app.is_installed("local.one") && app.is_loaded(HELPER));
    let uri = |scheme: &str| json!({"scheme":scheme, "fsPath":files[0]});
    assert!(!ask(cx, manage::FILES, uri("https")));
    answer(cx, "Trust and install local.one 1.0.0?", "Cancel");
    assert!(ask(cx, manage::FILES, json!([uri("file")])));
    wait_for!(|app: &Workbench, _: &App| app.gallery.installing.is_none());
    assert!(!view.read_with(cx, |app, _| app.is_installed("local.one")));

    // Choose an extension, then one of its versions.
    run(cx, manage::VERSION);
    view.read_with(cx, |app, _| {
        let names: Vec<_> = app.choices.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(names, ["GPUI Document Inspector", "Local helper"]);
    });
    draw(cx, "extensions-choose-installed");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.previewing(HELPER, true)
        && app.choices.iter().any(|choice| choice.title == "1.2.0"));
    draw(cx, "extensions-choose-version");
    key(cx, "escape");

    let copied = |cx: &mut AsyncApp| {
        cx.update(|cx| clipboard::get(cx).and_then(|item| item.text()).unwrap())
    };
    let copy = "workbench.extensions.action.copyExtension";
    assert!(ask(cx, copy, json!(HELPER)));
    assert_eq!(
        copied(cx),
        "Name: Local helper\nId: local.helper\nDescription: Counts stripes\nVersion: 1.1.0\nPublisher: local"
    );
    assert!(ask(
        cx,
        "workbench.extensions.action.copyExtensionId",
        json!(HELPER)
    ));
    assert_eq!(copied(cx), HELPER);
    let link = "workbench.extensions.action.copyLink";
    assert!(!ask(cx, link, json!(HELPER)) && !ask(cx, link, json!("../x")));

    run(cx, manage::FOLDER);
    view.read_with(cx, |app, _| {
        let shown = app.explorer.shown.last().unwrap();
        assert!(app.installed.contains(shown), "{shown:?}");
    });
    // A new host loads the same extensions.
    let started = |app: &Workbench| {
        let lines = app.output.iter();
        lines
            .filter(|line| line.starts_with("Extension host started"))
            .count()
    };
    let before = view.read_with(cx, |app, _| started(app));
    run(cx, manage::RESTART);
    wait_for!(|app: &Workbench, _: &App| started(app) == before + 1
        && app.is_loaded(INSPECTOR)
        && app.is_loaded(HELPER));
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified commands that change all extensions, install several VSIX files, choose a version, copy details and restart the extension host."
    );
}
