//! Newer versions of extensions on another computer, which can come by
//! themselves, and extensions there that are off for one folder. The registry
//! is a function in this process, and "another computer" is a server here.
use super::signed_registry::{Release, archive};
use super::*;
use crate::{
    installed, remote,
    workbench::{
        distant::Reach,
        gallery::{auto, manage, releases, updates},
        installs,
    },
};
use gpui::AsyncApp;
use std::sync::atomic::{AtomicU64, Ordering};

/// Runs over there.
const TOOL: &str = "remote.tool";
/// A theme on this computer.
const LOOK: &str = "remote.look";
const PLACE: &str = "Test: box";
/// The newest version that the registry has.
static NEWEST: AtomicU64 = AtomicU64::new(1);

const CODE: &[u8] = b"const { commands, window } = require('vscode');
exports.activate = context => context.subscriptions.push(commands.registerCommand('tool.where', () =>
  window.showInformationMessage(`${context.extension.packageJSON.version} runs ${process.env.CODE_GPUI_SIDE ?? 'here'}.`)));";

fn package(publisher: &str, name: &str, version: &str) -> Vec<u8> {
    let mut manifest = json!({
        "publisher":publisher, "name":name, "displayName":format!("The {name}"),
        "version":version, "description":format!("The {name} one"), "engines":{"vscode":"^1.80.0"}
    });
    let mut files: Vec<(&str, &[u8])> = vec![];
    if name == "look" {
        manifest["contributes"] =
            json!({"themes":[{"label":"Look", "uiTheme":"vs-dark", "path":"./look.json"}]});
        files.push(("extension/look.json", b"{}"));
    } else {
        manifest["main"] = json!("main.js");
        manifest["contributes"] = json!({"commands":[{"command":"tool.where", "title":"Where"}]});
        files.push(("extension/main.js", CODE));
    }
    let manifest = serde_json::to_vec(&manifest).unwrap();
    files.push(("extension/package.json", &manifest));
    archive(&files)
}

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, _) = folder();
    let project = workspace::Project::single(folder);
    let dir = project.profile().unwrap();
    fs::create_dir_all(&dir).unwrap();
    let file = root.with_file_name("look.vsix");
    fs::write(&file, package("remote", "look", "1.0.0")).unwrap();
    installed::stage(&file, &dir).unwrap().install().unwrap();
    fs::remove_file(file).unwrap();
    crate::registry::mock_requests(|url| {
        let releases = |_: &str, _: &str| {
            let newest = NEWEST.load(Ordering::Relaxed);
            let all = [(3, "3.0.0"), (2, "2.0.0"), (1, "1.0.0")].into_iter();
            let all = all.filter(|(number, _)| *number <= newest);
            all.map(|(_, version)| Release::old(version)).collect()
        };
        signed_registry::answer(url, releases, package)
    });
    let finder = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project,
        files: vec![],
        extensions: vec![finder],
        disable_extensions: false,
    }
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
    macro_rules! act {
        ($run:expr) => {
            view.downgrade().update_in(cx, $run).unwrap()
        };
    }
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let still = |app: &Workbench, cx: &App| {
        answers::done(cx)
            && app.is_settled()
            && app.gallery.installing.is_none()
            && app.gallery.pending_install.is_none()
    };
    let there = |app: &Workbench, version: &str| app.far_version(TOOL) == Some(version);
    let here = |app: &Workbench, version: &str| {
        (app.local_info(LOOK)).is_some_and(|own| own.version == version)
    };
    let says = |app: &Workbench, text: &str| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.raw == text)
    };
    let side = folder().1;

    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && !app.trust.prompting && here(app, "1.0.0")
    });
    let update = &*format!("Update on {PLACE}");
    expect(
        cx,
        "Look up the recommended extensions?",
        "Check and Download for Review",
    );
    expect(
        cx,
        "Trust and install remote.tool 1.0.0?",
        &format!("Install on {PLACE}"),
    );
    act!(|app, w, cx| app.install_ids(vec![TOOL.into()], 1, w, cx));
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && there(app, "1.0.0") && app.is_loaded(TOOL)
    });
    view.read_with(cx, |app, _| app.execute("tool.where"));
    wait_for!(|app: &Workbench, _: &App| says(app, "1.0.0 runs there."));

    // One check for both computers. It downloads nothing.
    act!(|app, w, cx| app.command(&Cmd(updates::CHECK), w, cx));
    wait_for!(|app: &Workbench, _: &App| {
        let updates = &app.gallery.updates;
        updates.checked && !updates.checking && app.outdated_count() == 0
    });
    NEWEST.store(2, Ordering::Relaxed);
    act!(|app, w, cx| app.command(&Cmd(updates::CHECK), w, cx));
    wait_for!(|app: &Workbench, _: &App| app.outdated_count() == 2);
    view.read_with(cx, |app, _| {
        assert_eq!(app.newer_version(TOOL).as_deref(), Some("2.0.0"));
        assert_eq!(app.newer_version(LOOK).as_deref(), Some("2.0.0"));
        assert!(!app.updates_itself(TOOL) && !app.gallery.auto.is_ready());
    });
    act!(|app, w, cx| app.show_side(Sidebar::Extensions, w, cx));
    draw(cx, "");
    draw(cx, "remote-updates-found");

    // The user turns updates on for all. Both wait for one restart.
    let enable = "Do you want to enable auto update for extensions?";
    expect(cx, enable, "Enable");
    act!(|app, w, cx| app.command(&Cmd(auto::ENABLE), w, cx));
    wait_for!(|app: &Workbench, _: &App| {
        [TOOL, LOOK].map(|id| app.ready_version(id)) == [Some("2.0.0"); 2]
    });
    view.read_with(cx, |app, _| {
        assert!(there(app, "1.0.0") && here(app, "1.0.0"));
        let text = app.ready_notice().unwrap();
        assert!(text.contains("remote.tool 2.0.0"), "{text}");
        assert!(text.contains("remote.look 2.0.0"), "{text}");
    });
    draw(cx, "");
    draw(cx, "remote-updates-ready");
    act!(|app, w, cx| app.command(&Cmd(manage::RESTART), w, cx));
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && there(app, "2.0.0") && here(app, "2.0.0") && app.is_loaded(TOOL)
    });
    view.read_with(cx, |app, _| {
        assert!(!app.gallery.auto.is_ready() && app.outdated_count() == 0);
        app.execute("tool.where");
    });
    wait_for!(|app: &Workbench, _: &App| says(app, "2.0.0 runs there."));

    // It is off for this folder, and stays on the other computer.
    expect(cx, "Disable remote.tool for this workspace?", "Disable");
    act!(|app, w, cx| app.request_enablement(TOOL, w, cx));
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && app.explicitly_disabled(TOOL) && !app.is_loaded(TOOL)
    });
    view.read_with(cx, |app, _| assert!(there(app, "2.0.0")));
    let kept = side.join("server/extensions/remote.tool-2.0.0/main.js");
    assert!(kept.is_file());
    act!(|app, w, cx| app.preview_local(TOOL, w, cx));
    wait_for!(|app: &Workbench, cx: &App| still(app, cx)
        && matches!(app.front_tab(), Some(Tab::Extension(_))));
    draw(cx, "");
    draw(cx, "remote-updates-off");
    expect(cx, "Enable remote.tool for this workspace?", "Enable");
    act!(|app, w, cx| app.request_enablement(TOOL, w, cx));
    wait_for!(|app: &Workbench, cx: &App| still(app, cx) && app.is_loaded(TOOL));
    draw(cx, "");
    draw(cx, "remote-updates-on");

    // An older version that the user chose stays.
    act!(|app, w, cx| {
        assert!(app.release_command(releases::ANOTHER, TOOL, w, cx));
    });
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() == 1);
    view.read_with(cx, |app, _| assert_eq!(app.choices[0].title, "1.0.0"));
    draw(cx, "remote-updates-versions");
    expect(
        cx,
        "Downgrade remote.tool from 2.0.0 to 1.0.0?",
        &format!("Downgrade on {PLACE}"),
    );
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && there(app, "1.0.0") && app.is_loaded(TOOL)
    });
    act!(|app, w, cx| app.command(&Cmd(updates::CHECK), w, cx));
    wait_for!(|app: &Workbench, _: &App| app.newer_version(TOOL).is_some());
    view.read_with(cx, |app, _| {
        assert!(app.gallery.channels.pinned(TOOL) && !app.updates_itself(TOOL));
        assert!(app.updates_itself(LOOK) && !app.gallery.auto.is_ready());
    });

    // One question for all updates, when they don't come by themselves.
    let disable = "Do you want to disable auto update for extensions?";
    expect(cx, disable, "Disable");
    act!(|app, w, cx| app.command(&Cmd(auto::DISABLE), w, cx));
    wait_for!(|app: &Workbench, cx: &App| {
        answers::done(cx) && app.settings.user[auto::AUTO_UPDATE] == "off"
    });
    NEWEST.store(3, Ordering::Relaxed);
    let check = "Check for extension updates?";
    expect(cx, check, "Check and Download for Review");
    expect(cx, "Update remote.tool from 1.0.0 to 3.0.0?", update);
    act!(|app, w, cx| app.command(&Cmd(installs::UPDATE_ALL), w, cx));
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && there(app, "3.0.0") && here(app, "3.0.0") && app.is_loaded(TOOL)
    });
    view.read_with(cx, |app, _| app.execute("tool.where"));
    wait_for!(|app: &Workbench, _: &App| says(app, "3.0.0 runs there."));
    draw(cx, "");
    draw(cx, "remote-updates-all");

    // Nothing went wrong on the way.
    view.read_with(cx, |app, _| {
        let mut all = app.notices.list.items().iter();
        assert!(!all.any(|notice| notice.text.raw.starts_with("Could not")));
    });
    println!(
        "Verified newer versions of extensions on another computer: a check for both computers, updates that come by themselves after one restart, one that is off for a folder and on again, an older version that stays, and all updates after one question."
    );
}
