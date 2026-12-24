//! Extensions that install, remove and show other extensions. The user
//! decides each time. The registry is a function in this process.
use super::signed_registry::{Release, archive};
use super::*;
use crate::{
    installed,
    workbench::details::{Section, features::Features},
};
use gpui::AsyncApp;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const TOOL: &str = "remote.tool";
const WISHES: &str = "An extension wants to install another one";
static REQUESTS: AtomicUsize = AtomicUsize::new(0);
/// Whether anybody fetched the package without a signature.
static DOWNLOADED: AtomicBool = AtomicBool::new(false);
/// Runs what the file `ask.json` says, and writes how it ended.
const CALLER: &str = "const v = require('vscode'), fs = require('node:fs'), path = require('node:path');
exports.activate = context => context.subscriptions.push(v.commands.registerCommand('caller.ask', async () => {
  const file = name => path.join(v.workspace.workspaceFolders[0].uri.fsPath, name);
  const [id, ...args] = JSON.parse(fs.readFileSync(file('ask.json')));
  if (args[0]?.vsix) args[0] = v.Uri.file(args[0].vsix);
  const told = await v.commands.executeCommand(id, ...args).then(() => 'done', error => error.message);
  fs.writeFileSync(file('told.txt'), told);
}));";

fn package(publisher: &str, name: &str, version: &str) -> Vec<u8> {
    let mut manifest = json!({
        "publisher":publisher, "name":name, "displayName":format!("The {name}"),
        "version":version, "engines":{"vscode":"*"},
        "contributes":{"commands":[{"command":format!("{name}.ask"), "title":"Ask"}]}
    });
    let mut files = vec![];
    if name == "caller" {
        manifest["main"] = json!("main.js");
        files.push(("extension/main.js", CALLER.as_bytes()));
    }
    let manifest = serde_json::to_vec(&manifest).unwrap();
    files.push(("extension/package.json", &manifest));
    archive(&files)
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    let file = root.with_file_name("caller.vsix");
    fs::write(&file, package("local", "caller", "1.0.0")).unwrap();
    installed::stage(&file, &dir).unwrap().install().unwrap();
    fs::write(&file, package("local", "file", "1.0.0")).unwrap();
    crate::registry::mock_requests(|url| {
        REQUESTS.fetch_add(1, Ordering::Relaxed);
        if url.path().ends_with("/bare/2.0.0/vsix") {
            DOWNLOADED.store(true, Ordering::Relaxed);
        }
        let releases = |_: &str, name: &str| {
            let release = |version| Release {
                signed: name != "bare",
                ..Release::old(version)
            };
            vec![release("2.0.0"), release("1.0.0")]
        };
        signed_registry::answer(url, releases, package)
    });
}

pub(super) async fn exercise(
    root: &Path,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let told = root.join("told.txt");
    let ask = |cx: &mut AsyncApp, request: Value| {
        let _ = fs::remove_file(&told);
        fs::write(root.join("ask.json"), request.to_string()).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.invoke_binding("caller.ask", None, None, w, cx)
            })
            .unwrap();
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let says = |text: &str| fs::read_to_string(&told).is_ok_and(|own| own == text);
    let version = |app: &Workbench, id: &str| app.local_info(id).map(|ext| ext.version.clone());
    let still = |app: &Workbench| {
        app.is_loaded("local.caller")
            && app.gallery.installing.is_none()
            && app.gallery.pending_install.is_none()
    };
    let install = "workbench.extensions.installExtension";
    let uninstall = "workbench.extensions.uninstallExtension";
    let find = "Check and Download for Review";

    // Without the user's word, nothing goes to the registry.
    wait_for!(|app: &Workbench, _: &App| still(app));
    expect(cx, WISHES, "Cancel");
    ask(cx, json!([install, TOOL, {"justification":"It is nice"}]));
    wait_for!(|_: &Workbench, _: &App| says("Canceled"));
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 0);

    // A certain version stays until the user changes it.
    expect(cx, WISHES, find);
    let trust = "Trust and install remote.tool 1.0.0?";
    expect(cx, trust, "Install for Workspace");
    ask(cx, json!([install, format!("{TOOL}@1.0.0")]));
    wait_for!(|app: &Workbench, _: &App| {
        still(app) && version(app, TOOL).as_deref() == Some("1.0.0")
    });
    assert!(view.read_with(cx, |app, _| app.gallery.channels.pinned(TOOL)));
    let requests = REQUESTS.load(Ordering::Relaxed);
    ask(cx, json!([install, TOOL]));
    wait_for!(|_: &Workbench, _: &App| says("done"));
    assert_eq!(REQUESTS.load(Ordering::Relaxed), requests);
    expect(cx, WISHES, find);
    ask(cx, json!([install, format!("{TOOL}@3.0.0")]));
    wait_for!(|_: &Workbench, _: &App| {
        says("Open VSX has no remote.tool 3.0.0 for this editor")
    });

    // One that is there and disabled can only be turned on.
    let on = "Enable remote.tool for this workspace?";
    expect(cx, "Disable remote.tool for this workspace?", "Disable");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.request_enablement(TOOL, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| still(app) && !app.is_loaded(TOOL));
    expect(cx, on, "Enable");
    ask(cx, json!([install, TOOL, {"enable":true}]));
    wait_for!(|app: &Workbench, _: &App| still(app) && app.is_loaded(TOOL));

    // The page shows the table that the extension names.
    ask(
        cx,
        json!(["extension.open", TOOL, "features", false, "commands"]),
    );
    wait_for!(|app: &Workbench, _: &App| says("done")
        && matches!(&app.tabs[app.active], Tab::Extension(page)
            if page.section == Section::Features
                && matches!(page.features, Features::Ready { .. })
                && app.shown_feature(page) == Some("Commands")));
    draw(cx, "extension-requests-page");
    ask(cx, json!(["_extensions.manage", "other.gone"]));
    wait_for!(|_: &Workbench, _: &App| says("Extension 'other.gone' not found."));

    // A package on this computer needs no registry.
    let file = root.with_file_name("caller.vsix");
    expect(
        cx,
        "Trust and install local.file 1.0.0?",
        "Install for Workspace",
    );
    ask(cx, json!([install, {"vsix":file}]));
    wait_for!(|app: &Workbench, _: &App| still(app) && app.is_loaded("local.file"));

    let gone = "Uninstall remote.tool.vsix from this workspace?";
    expect(cx, gone, "Cancel");
    ask(cx, json!([uninstall, TOOL]));
    wait_for!(|_: &Workbench, _: &App| says("Canceled"));
    expect(cx, gone, "Uninstall");
    ask(cx, json!([uninstall, "Remote.Tool"]));
    wait_for!(|app: &Workbench, _: &App| still(app) && !app.is_installed(TOOL));
    ask(cx, json!([uninstall, TOOL]));
    wait_for!(|_: &Workbench, _: &App| fs::read_to_string(&told)
        .is_ok_and(|text| text.starts_with("Extension 'remote.tool' is not installed.")));

    // Commands of VS Code about recommended extensions: the search, the page
    // and then the question.
    let command = |name: &str| format!("workbench.extensions.action.{name}");
    let shown = |app: &Workbench, id: &str| {
        matches!(&app.tabs[app.active], Tab::Extension(page)
            if page.listing.id == id && matches!(page.state, details::PageState::Ready { .. }))
    };
    ask(cx, json!([command("showRecommendedExtension"), TOOL]));
    wait_for!(|app: &Workbench, cx: &App| says("done")
        && app.gallery.term(cx) == "@id:remote.tool"
        && shown(app, TOOL));
    let look_up = "Look up the recommended extension?";
    expect(cx, look_up, find);
    let trust = "Install remote.tool 2.0.0?";
    expect(cx, trust, "Install for Workspace");
    ask(cx, json!([command("installRecommendedExtension"), TOOL]));
    wait_for!(|app: &Workbench, _: &App| {
        still(app) && version(app, TOOL).as_deref() == Some("2.0.0")
    });

    // An extension without a signature: ask before it is downloaded.
    let unsigned =
        "'remote.bare' is an extension from an unknown source. Are you sure you want to install?";
    let install_unsigned = command("installUnsigned");
    // Nothing is sent before the first answer.
    let look_up = "Look up the extension?";
    // The list may still look for what was just installed.
    let mut asked = REQUESTS.load(Ordering::Relaxed);
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(400))
            .await;
        let now = REQUESTS.load(Ordering::Relaxed);
        if std::mem::replace(&mut asked, now) == now {
            break;
        }
    }
    expect(cx, look_up, "Cancel");
    ask(cx, json!([install_unsigned, "remote.bare"]));
    wait_for!(|app: &Workbench, cx: &App| still(app) && says("done") && answers::done(cx));
    assert_eq!(REQUESTS.load(Ordering::Relaxed), asked);
    expect(cx, look_up, "Look Up");
    expect(cx, unsigned, "Cancel");
    ask(cx, json!([install_unsigned, "remote.bare"]));
    wait_for!(|app: &Workbench, _: &App| still(app) && says("done"));
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    assert!(cx.update(|cx| answers::done(cx)) && !DOWNLOADED.load(Ordering::Relaxed));
    let trust = "Trust and install remote.bare 2.0.0?";
    expect(cx, look_up, "Look Up");
    expect(cx, unsigned, "Install Anyway");
    expect(cx, trust, "Install for Workspace");
    ask(cx, json!([install_unsigned, "remote.bare"]));
    wait_for!(|app: &Workbench, _: &App| still(app) && app.is_loaded("remote.bare"));
    assert!(DOWNLOADED.load(Ordering::Relaxed));
    // A signed one has no other question than usual.
    expect(cx, look_up, "Look Up");
    expect(cx, "Install remote.other 2.0.0?", "Cancel");
    ask(cx, json!([install_unsigned, "remote.other"]));
    wait_for!(|app: &Workbench, _: &App| still(app) && says("done"));
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));

    // For VS Code, which synchronizes the same settings.
    let ignored = |app: &Workbench| app.settings.user["settingsSync.ignoredExtensions"].clone();
    let sync = command("toggleIgnoreExtension");
    ask(cx, json!([sync, TOOL]));
    wait_for!(|app: &Workbench, _: &App| ignored(app) == json!([TOOL]));
    ask(cx, json!([sync, TOOL]));
    wait_for!(|app: &Workbench, _: &App| ignored(app).is_null());
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified extensions that install, enable, show and uninstall other extensions after a question."
    );
}
