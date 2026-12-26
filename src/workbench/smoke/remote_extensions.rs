//! An extension that is installed on "another computer" runs there, as soon
//! as the user trusts the folder. The same code would say so if it ran here.
use super::*;
use crate::{remote, workbench::distant::Reach};
use gpui::AsyncApp;

const MANIFEST: &str = r#"{"publisher":"test","name":"NAME","version":"1.0.0","engines":{"vscode":"^1.90.0"},
"main":"./main.js","activationEvents":["onStartupFinished"],"contributes":{"commands":[
{"command":"test.NAME.where","title":"Where Am I"},{"command":"test.NAME.move","title":"Move Notes"},
{"command":"test.NAME.show","title":"Show Plan"}]}}"#;

const CODE: &str = r#"const { commands, env, window, workspace, Range, Uri, StatusBarAlignment } = require('vscode');
exports.activate = context => {
  const id = context.extension.id, side = process.env.CODE_GPUI_SIDE ?? 'here';
  const root = workspace.workspaceFolders[0].uri, at = name => Uri.joinPath(root, name);
  context.subscriptions.push(
    commands.registerCommand(id + '.where', () => { window.showInformationMessage(`It runs ${side}, ${env.remoteName}, ${context.extension.extensionKind}.`); }),
    commands.registerCommand(id + '.show', async () => {
      const editor = await window.showTextDocument(at('plan.txt'), { selection: new Range(1, 0, 1, 3) });
      window.showInformationMessage(`${editor.document.getText(editor.selection)}, ${editor.document.lineCount} lines.`);
    }),
    commands.registerCommand(id + '.move', () => workspace.fs.rename(at('notes.txt'), at('moved.txt'))));
  const item = window.createStatusBarItem(StatusBarAlignment.Left);
  item.text = 'Far side: ' + side;
  item.show();
};"#;

fn install(dir: &Path, name: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("package.json"), MANIFEST.replace("NAME", name)).unwrap();
    fs::write(dir.join("main.js"), CODE).unwrap();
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
    let (folder, there) = folder();
    fs::create_dir_all(there.join("files")).unwrap();
    fs::write(there.join("files/notes.txt"), "over there\n").unwrap();
    fs::write(there.join("files/plan.txt"), "one\ntwo\n").unwrap();
    install(&there.join("server/extensions/test.far-1.0.0"), "far");
    install(&root.join("near"), "near");
    let finder = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![finder, root.join("near")],
        disable_extensions: false,
    }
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
    let (folder, there) = &folder();
    let trust = |cx: &mut AsyncApp, trusted: bool| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.set_trust(trusted, w, cx))
            .unwrap();
    };
    let is_off = |app: &Workbench, id: &str, why: &str| {
        !app.is_loaded(id) && app.disabled_reason(id).as_deref() == Some(why)
    };
    let title = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.map(|doc| doc.title.clone())
    };

    // Without trust the window knows it, but it doesn't run.
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    let waits = |app: &Workbench, _: &App| is_off(app, "test.far", "Off in Restricted Mode");
    wait_for!(waits);
    view.read_with(cx, |app, _| {
        assert!(is_off(
            app,
            "test.near",
            "Not installed where the folder is"
        ));
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&folder.join("notes.txt"), None, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("notes.txt"));

    trust(cx, true);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("test.far"));
    view.read_with(cx, |app, _| {
        assert!(!app.is_loaded("test.near"));
        app.execute("test.far.where");
    });
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.raw == "It runs there, test, 2.")
    });
    draw(cx, "");
    draw(cx, "remote-extensions-there");

    // It can show a file that isn't open yet.
    view.read_with(cx, |app, _| app.execute("test.far.show"));
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = app.notices.list.items().iter();
        title(app).as_deref() == Some("plan.txt")
            && all.any(|notice| notice.text.raw == "two, 3 lines.")
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&folder.join("notes.txt"), None, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("notes.txt"));

    // The editor goes along with a file that the extension moves.
    view.read_with(cx, |app, _| app.execute("test.far.move"));
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("moved.txt"));
    assert!(there.join("files/moved.txt").is_file());

    trust(cx, false);
    wait_for!(waits);
    // Its end can cut the connection. The next one knows the new name.
    let row = |app: &Workbench, name: &str| app.workspace.position(&folder.join(name)).is_some();
    wait_for!(|app: &Workbench, _: &App| {
        app.distant.reach() == Reach::Here && row(app, "moved.txt") && !row(app, "notes.txt")
    });
    draw(cx, "remote-extensions-restricted");
    println!(
        "Verified an extension on another computer that waits for trust, runs there with commands and a status bar item, shows and moves files, and ends when trust ends."
    );
}
