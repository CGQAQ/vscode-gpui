//! Extensions go where they run, or where the user wants them. The registry
//! is a function in this process, and "another computer" is a server here.
use super::signed_registry::{Release, archive};
use super::*;
use crate::{
    installed, remote,
    workbench::{
        distant::Reach,
        gallery::{recommend, shelves::Shelf},
        installs::{sides, there::Aim},
    },
};
use gpui::AsyncApp;
use std::sync::atomic::{AtomicBool, Ordering};

const TOOL: &str = "remote.tool";
const LOOK: &str = "remote.look";
const BASE: &str = "remote.base";
/// Installed on this computer from a file. The registry doesn't know it.
const NEAR: &str = "local.near";
const LIST: &str = "workbench.extensions.action.addExtensionToWorkspaceRecommendations";
const UNLIST: &str = "workbench.extensions.action.removeExtensionFromWorkspaceRecommendations";
const PLACE: &str = "Test: box";
static NEWER: AtomicBool = AtomicBool::new(false);

const CODE: &[u8] = b"const { commands, extensions, window } = require('vscode');
exports.activate = context => context.subscriptions.push(commands.registerCommand('tool.where', () => {
  const { packageJSON: { version } } = context.extension, side = process.env.CODE_GPUI_SIDE ?? 'here';
  window.showInformationMessage(`${version} runs ${side}, and base is ${extensions.getExtension('remote.base') ? 'too' : 'gone'}.`);
}));";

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
        files.push(("extension/main.js", b"exports.activate = () => {};"));
    }
    if name == "tool" {
        files[0].1 = CODE;
        files.push((
            "extension/README.md",
            b"# A tool\n\nIt runs where the folder is.",
        ));
        manifest["extensionDependencies"] = json!([BASE]);
        manifest["contributes"] = json!({"commands":[{"command":"tool.where", "title":"Where"}]});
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
    answers::expect(cx, question, "Restricted Mode");
    let (folder, _) = folder();
    let project = workspace::Project::single(folder);
    let dir = project.profile().unwrap();
    fs::create_dir_all(&dir).unwrap();
    let file = root.with_file_name("near.vsix");
    fs::write(&file, package("local", "near", "1.0.0")).unwrap();
    installed::stage(&file, &dir).unwrap().install().unwrap();
    fs::remove_file(file).unwrap();
    // The user wants this one everywhere. The other isn't installed here.
    let settings = json!({"remote.defaultExtensionsIfInstalledLocally": [NEAR, TOOL]});
    let profile = root.with_file_name("remote-installs-profile");
    fs::create_dir_all(&profile).unwrap();
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    let kept = &crate::workbench::terminals::profiles::probe::PROFILE;
    kept.set(profile).unwrap();
    crate::registry::mock_requests(|url| {
        let releases = |publisher: &str, name: &str| {
            let mut all = vec![];
            if publisher == "remote" {
                all.push(Release::old("1.0.0"));
            }
            if name == "tool" && NEWER.load(Ordering::Relaxed) {
                all.insert(0, Release::old("2.0.0"));
            }
            all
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
    let there = |app: &Workbench, id: &str, version: &str| app.far_version(id) == Some(version);
    let says = |app: &Workbench, text: &str| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.raw == text)
    };
    let find = "Check and Download for Review";
    let install = &*format!("Install on {PLACE}");
    let (_, side) = &folder();

    // One that runs over there and a theme, in one step and without trust.
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| still(app, cx) && !app.trust.prompting);
    wait_for!(|app: &Workbench, _: &App| {
        app.disabled_reason(NEAR).as_deref() == Some("Not installed where the folder is")
            && app.other_side(NEAR).is_some()
    });
    let required = "Download required extensions from Open VSX?";
    expect(cx, "Look up the recommended extensions?", find);
    expect(cx, required, "Download for Review");
    expect(cx, "Trust and install remote.tool 1.0.0?", install);
    act!(|app, w, cx| app.install_ids(vec![TOOL.into(), LOOK.into()], 2, w, cx));
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && there(app, TOOL, "1.0.0") && there(app, BASE, "1.0.0")
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded(LOOK)
            && app.disabled_reason(TOOL).as_deref() == Some("Off in Restricted Mode")
    });
    view.read_with(cx, |app, _| {
        assert!(app.is_installed(LOOK) && app.far_version(LOOK).is_none());
        assert!(!app.is_installed(TOOL) && !app.is_installed(BASE));
        assert_eq!(app.shelf_ids(Shelf::There), [BASE, TOOL]);
        assert_eq!(app.shelf_ids(Shelf::Installed), [LOOK, NEAR]);
    });
    assert!(
        side.join("server/extensions/remote.tool-1.0.0/main.js")
            .is_file()
    );

    act!(|app, w, cx| app.set_trust(true, w, cx));
    wait_for!(|app: &Workbench, _: &App| app.is_settled() && app.is_loaded(TOOL));
    view.read_with(cx, |app, _| app.execute("tool.where"));
    wait_for!(|app: &Workbench, _: &App| says(app, "1.0.0 runs there, and base is too."));
    act!(|app, w, cx| app.show_side(Sidebar::Extensions, w, cx));
    draw(cx, "");
    draw(cx, "remote-installs-lists");

    // The page finds the newer version.
    NEWER.store(true, Ordering::Relaxed);
    act!(|app, w, cx| app.preview_local(TOOL, w, cx));
    draw(cx, "");
    act!(|app, w, cx| app.check_update(TOOL.into(), "1.0.0".into(), w, cx));
    wait_for!(|app: &Workbench, cx: &App| still(app, cx)
        && matches!(&app.tabs[app.active],
        Tab::Extension(page) if !page.local && app.can_update(&page.listing)));
    draw(cx, "remote-installs-page");
    expect(
        cx,
        "Update remote.tool from 1.0.0 to 2.0.0?",
        &format!("Update on {PLACE}"),
    );
    act!(|app, w, cx| {
        let Tab::Extension(page) = &app.tabs[app.active] else {
            panic!("no page")
        };
        app.install_listing(page.listing.clone(), w, cx);
    });
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && there(app, TOOL, "2.0.0") && app.is_loaded(TOOL)
    });
    view.read_with(cx, |app, _| app.execute("tool.where"));
    wait_for!(|app: &Workbench, _: &App| says(app, "2.0.0 runs there, and base is too."));

    // The file of one that is here goes over there, too. The window has
    // offered that, because the user wants it everywhere.
    let other = view.read_with(cx, |app, _| app.other_side(NEAR));
    assert_eq!(other, Some((format!("Install in {PLACE}"), Aim::There)));
    let missing = &*format!(
        "Your settings name extensions for other computers. {PLACE} doesn't have: The near."
    );
    expect(cx, "Look up these extensions?", find);
    expect(cx, "Trust and install local.near 1.0.0?", install);
    act!(|app, w, cx| {
        let mut all = app.notices.list.items().iter();
        let id = all.find(|notice| notice.text.raw == missing).unwrap().id;
        app.press_notice(id, 0, w, cx);
    });
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && there(app, NEAR, "1.0.0") && app.is_loaded(NEAR)
    });
    view.read_with(cx, |app, _| {
        assert!(app.is_installed(NEAR) && app.other_side(NEAR).is_none());
    });

    // Several at once. This computer gets one of the two that it doesn't have.
    let rows = |app: &Workbench| {
        let shown = app.choices.iter();
        let shown = shown.map(|row| format!("{} {}", row.title, row.detail));
        shown.collect::<Vec<_>>()
    };
    act!(|app, w, cx| app.command(&Cmd(sides::HERE), w, cx));
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app), ["The base 1.0.0", "The tool 2.0.0"]);
    });
    act!(|app, w, cx| assert!(app.toggle_choice(0, w, cx)));
    draw(cx, "remote-installs-here");
    expect(cx, "Look up these extensions?", find);
    expect(cx, "Install remote.base 1.0.0?", "Install for Workspace");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| still(app, cx) && app.is_installed(BASE));
    act!(|app, w, cx| app.command(&Cmd(sides::HERE), w, cx));
    draw(cx, "");
    view.read_with(cx, |app, _| assert_eq!(rows(app), ["The tool 2.0.0"]));
    key(cx, "escape");
    act!(|app, w, cx| app.command(&Cmd(sides::THERE), w, cx));
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_none() && says(app, "There are no extensions to install."));
    });

    // What needs it goes as well.
    let gone = format!("Uninstall The base and another extension from {PLACE}?");
    expect(cx, &gone, "Uninstall All");
    act!(|app, w, cx| app.uninstall_there(BASE, None, w, cx));
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && [BASE, TOOL].iter().all(|id| app.far_version(id).is_none())
    });
    wait_for!(|app: &Workbench, _: &App| !app.is_loaded(TOOL) && app.is_loaded(NEAR));
    draw(cx, "");
    draw(cx, "remote-installs-removed");

    // The other computer gets back what is still here.
    let title = format!("Remote: Install Local Extensions in '{PLACE}'...");
    view.read_with(cx, |app, _| {
        assert_eq!(app.title_there(sides::THERE, ""), Some(&*title));
    });
    act!(|app, w, cx| app.command(&Cmd(sides::THERE), w, cx));
    draw(cx, "");
    view.read_with(cx, |app, _| assert_eq!(rows(app), ["The base 1.0.0"]));
    act!(|app, w, cx| app.check_all(w, cx));
    draw(cx, "remote-installs-there");
    expect(cx, "Look up these extensions?", find);
    expect(cx, "Install remote.base 1.0.0?", install);
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| still(app, cx) && there(app, BASE, "1.0.0"));

    // The folder over there recommends some of them. One is here already.
    let list = side.join("files/.vscode/extensions.json");
    let wanted = "{\n\t// For all\n\t\"recommendations\": [\n\t\t\"Remote.tool\",\n\t\t\"remote.look\"\n\t]\n}\n";
    fs::create_dir_all(list.parent().unwrap()).unwrap();
    fs::write(&list, wanted).unwrap();
    let recommends = |all: &'static [&str]| {
        move |app: &Workbench, _: &App| app.recommended_extensions("") == all
    };
    wait_for!(recommends(&[TOOL]));
    view.read_with(cx, |app, _| {
        let question = app.recommendation_notice().unwrap();
        assert!(question.contains("the recommended extension remote.tool for"));
    });
    draw(cx, "");
    draw(cx, "remote-installs-recommended");
    let ask = |cx: &mut AsyncApp, id: &'static str| {
        let run = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
            assert!(app.native_command(id, &json!(TOOL), w, cx));
        };
        view.downgrade().update_in(cx, run).unwrap();
    };
    ask(cx, UNLIST);
    wait_for!(recommends(&[]));
    let text = fs::read_to_string(&list).unwrap();
    assert!(
        text.contains("// For all") && !text.contains("tool"),
        "{text}"
    );
    ask(cx, LIST);
    wait_for!(recommends(&[TOOL]));
    act!(|app, w, cx| app.command(&Cmd(recommend::CONFIGURE_FOLDER), w, cx));
    let (folder, _) = folder();
    let file = folder.join(".vscode").join("extensions.json");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&file));
    draw(cx, "remote-installs-list");
    expect(cx, "Look up the recommended extensions?", find);
    expect(cx, "Install remote.tool 2.0.0?", install);
    act!(|app, w, cx| app.command(&Cmd(recommend::INSTALL), w, cx));
    wait_for!(|app: &Workbench, cx: &App| still(app, cx) && there(app, TOOL, "2.0.0"));
    wait_for!(recommends(&[]));

    // One that somebody writes over there is used from its folder.
    let own = side.join("files/own");
    fs::create_dir_all(&own).unwrap();
    let manifest = json!({
        "publisher":"remote", "name":"own", "displayName":"The own", "version":"0.1.0",
        "engines":{"vscode":"^1.80.0"}, "main":"main.js",
        "contributes":{"commands":[{"command":"own.where", "title":"Where"}]}
    });
    fs::write(own.join("package.json"), manifest.to_string()).unwrap();
    let code = String::from_utf8_lossy(CODE).replace("tool.where", "own.where");
    fs::write(own.join("main.js"), code).unwrap();
    act!(|app, w, cx| app.command(&Cmd("load"), w, cx));
    wait_for!(|app: &Workbench, _: &App| match &app.picker {
        Some(Picker::Path(dialog)) => dialog.busy.is_none() && !dialog.rows.is_empty(),
        _ => false,
    });
    let typed = remote::label(&folder) + "/own";
    act!(|app, w, cx| {
        let query = app.query.clone();
        query.update(cx, |query, cx| query.replace_all(typed, w, cx));
    });
    draw(cx, "remote-installs-folder");
    let trust = format!("Trust and load own on {PLACE}?");
    expect(cx, &trust, "Load Extension");
    // Enter goes into the folder, and then takes it.
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| match &app.picker {
        Some(Picker::Path(dialog)) =>
            dialog.busy.is_none() && app.query.read(cx).value().ends_with("/own/"),
        _ => false,
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && there(app, "remote.own", "0.1.0") && app.is_loaded("remote.own")
    });
    view.read_with(cx, |app, _| app.execute("own.where"));
    wait_for!(|app: &Workbench, _: &App| says(app, "0.1.0 runs there, and base is too."));
    draw(cx, "remote-installs-own");
    expect(cx, &format!("Uninstall The own from {PLACE}?"), "Uninstall");
    act!(|app, w, cx| app.uninstall_there("remote.own", None, w, cx));
    wait_for!(|app: &Workbench, cx: &App| {
        still(app, cx) && app.far_version("remote.own").is_none()
    });
    assert!(own.join("main.js").is_file());

    // The window has cut the connection a few times, which is no problem.
    view.read_with(cx, |app, _| {
        let mut all = app.notices.list.items().iter();
        assert!(!all.any(|notice| notice.text.raw.starts_with("Could not")));
    });
    println!(
        "Verified extensions that are installed where they run, on both computers and from a file, their two lists, an update on their page, removing one that another needs, several at once in both directions, what the folder there recommends, and one that runs from its own folder there."
    );
}
