//! Extensions that need each other, publishers that the user trusts, and
//! links that extensions open.
use super::signed_registry::{Release, archive};
use super::*;
use crate::{
    installed,
    workbench::gallery::{needs, trust},
};
use gpui::AsyncApp;

const BASE: &str = "local.base";
const TOOL: &str = "local.tool";
const PACK: &str = "local.pack";
const MEMBER: &str = "local.member";
const SCRIPT: &[u8] = b"const v = require('vscode');
exports.activate = context => {
  const show = uri => v.window.showInformationMessage('Got ' + uri.path + '?' + uri.query);
  context.subscriptions.push(v.window.registerUriHandler({ handleUri: show }));
};";
const CALLER: &[u8] = b"const v = require('vscode');
exports.activate = context => context.subscriptions.push(
  v.commands.registerCommand('caller.open', async () => {
    const done = await v.env.openExternal(v.Uri.parse('code-gpui://local.linked/hello?from=caller'));
    console.log('Opened: ' + done);
    if (!done) v.window.showWarningMessage('Not opened');
  }));";

fn package(publisher: &str, name: &str) -> Vec<u8> {
    let mut manifest = json!({
        "publisher":publisher, "name":name, "displayName":format!("The {name}"),
        "version":"1.0.0", "description":format!("The {name} one"), "engines":{"vscode":"*"}
    });
    let mut files = vec![];
    match name {
        "tool" => manifest["extensionDependencies"] = json!([BASE, "other.gone"]),
        "pack" => manifest["extensionPack"] = json!([MEMBER]),
        "linked" => {
            manifest["main"] = json!("main.js");
            manifest["activationEvents"] = json!(["onUri"]);
            files.push(("extension/main.js", SCRIPT));
        }
        "caller" => {
            manifest["main"] = json!("main.js");
            manifest["contributes"] =
                json!({"commands":[{"command":"caller.open", "title":"Open a Link"}]});
            files.push(("extension/main.js", CALLER));
        }
        _ => {}
    }
    let manifest = serde_json::to_vec(&manifest).unwrap();
    files.push(("extension/package.json", &manifest));
    archive(&files)
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for name in ["base", "tool", "pack", "member", "linked", "caller"] {
        let file = root.with_file_name(format!("{name}.vsix"));
        fs::write(&file, package("local", name)).unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
        fs::remove_file(file).unwrap();
    }
    crate::registry::mock_requests(|url| {
        let releases = |publisher: &str, _: &str| {
            assert_eq!(publisher, "other", "Only missing extensions are looked up");
            vec![Release::old("1.0.0")]
        };
        signed_registry::answer(url, releases, |publisher, name, _| package(publisher, name))
    });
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let uninstall = |cx: &mut AsyncApp, id: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let path = app.installed_package(id).unwrap().clone();
                app.uninstall_vsix(path, w, cx);
            })
            .unwrap();
    };
    let says = |app: &Workbench, text: &str| app.toast.iter().any(|(_, own)| own.contains(text));

    // What an extension needs is looked up only when somebody asks for it.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(BASE) && app.is_loaded(MEMBER));
    view.read_with(cx, |app, _| {
        assert_eq!(app.missing_dependencies(), ["other.gone"]);
        assert_eq!(app.dependents_of(BASE), [TOOL]);
        assert_eq!(app.members_of(PACK), [MEMBER]);
    });
    let find = "Look up the missing extensions?";
    expect(cx, find, "Check and Download for Review");
    expect(
        cx,
        "Trust and install other.gone 1.0.0?",
        "Install for Workspace",
    );
    run(cx, needs::INSTALL);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("other.gone")
        && app.gallery.installing.is_none()
        && app.gallery.pending_install.is_none());
    run(cx, needs::INSTALL);
    wait_for!(|app: &Workbench, _: &App| says(app, "no missing dependencies"));

    // The next one of this publisher needs no trust, but still an answer.
    let recommended = "Look up the recommended extensions?";
    for (question, button) in [
        ("Install other.second 1.0.0?", "Install for Workspace"),
        ("Trust and install other.third 1.0.0?", "Cancel"),
    ] {
        expect(cx, recommended, "Check and Download for Review");
        expect(cx, question, button);
        let id = question.split(' ').rev().nth(1).unwrap().to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.install_ids(vec![id], 1, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, cx: &App| answers::done(cx)
            && app.gallery.installing.is_none()
            && app.gallery.pending_install.is_none());
        if button == "Cancel" {
            break;
        }
        wait_for!(|app: &Workbench, _: &App| app.is_loaded("other.second"));
        run(cx, trust::PUBLISHERS);
        wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1);
        draw(cx, "extension-needs-publishers");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| says(app, "other is no longer a trusted publisher"));
    }
    assert!(!view.read_with(cx, |app, _| app.is_installed("other.third")));

    // A link starts its extension only after the user agrees.
    let allow = "Allow 'The linked' extension to open this URI?";
    let open = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.toast = None;
                app.invoke_binding("caller.open", None, None, w, cx);
            })
            .unwrap();
    };
    expect(cx, allow, "Cancel");
    open(cx);
    wait_for!(|app: &Workbench, _: &App| says(app, "Not opened"));
    expect(cx, allow, "Open and Don't Ask Again");
    open(cx);
    wait_for!(|app: &Workbench, _: &App| says(app, "Got /hello?from=caller"));
    open(cx);
    wait_for!(|app: &Workbench, _: &App| says(app, "Got /hello?from=caller"));
    run(cx, trust::LINKS);
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1);
    draw(cx, "extension-needs-links");
    key(cx, "enter");
    expect(cx, allow, "Open");
    open(cx);
    wait_for!(|app: &Workbench, _: &App| says(app, "Got /hello?from=caller"));
    view.update(cx, |app, _| {
        app.settings.user[trust::CONFIRMED] = json!(["Local.Linked"]);
    });
    open(cx);
    wait_for!(|app: &Workbench, _: &App| says(app, "Got /hello?from=caller"));

    // Others go along with an extension, after a question that names them.
    let both = "Uninstall local.base and another extension from this workspace?";
    expect(cx, both, "Cancel");
    uninstall(cx, BASE);
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert!(view.read_with(cx, |app, _| app.is_installed(BASE)
        && app.is_installed(TOOL)));
    expect(cx, both, "Uninstall All");
    uninstall(cx, BASE);
    wait_for!(|app: &Workbench, _: &App| !app.is_installed(BASE) && !app.is_installed(TOOL));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(PACK));
    expect(
        cx,
        "Uninstall local.pack and another extension from this workspace?",
        "Uninstall Only the Pack",
    );
    uninstall(cx, PACK);
    wait_for!(|app: &Workbench, _: &App| !app.is_installed(PACK) && app.is_loaded(MEMBER));
    assert!(view.read_with(cx, |app, _| app.missing_dependencies().is_empty()));
    println!(
        "Verified missing dependencies, trusted publishers, links that extensions open after a question, and extensions that go together."
    );
}
