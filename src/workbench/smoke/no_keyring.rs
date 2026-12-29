//! An extension with a secret on a computer without a keyring, as Linux can
//! be. The secret is only in memory until the user wants it in a file. The
//! keyring here is a made-up one, and no real one hears of this.
use super::*;
use crate::host::secrets::{
    self,
    keeper::{Lack, StandIn},
};
use gpui::{AnyWindowHandle, AsyncApp};
use std::sync::Arc;

const MAIN: &str = "const { commands, window } = require('vscode');
exports.activate = context => {
  const status = window.createStatusBarItem();
  status.show();
  const show = async what => status.text = `${what}: ${await context.secrets.get('token')}`;
  context.subscriptions.push(status, context.secrets.onDidChange(({ key }) => show(`${key} changed`)),
    commands.registerCommand('safe.store', () => context.secrets.store('token', 'made-up word')),
    commands.registerCommand('safe.read', () => show('read')),
    commands.registerCommand('safe.delete', () => context.secrets.delete('token')));
  void show('start');
};
";

fn dir(root: &Path) -> PathBuf {
    root.with_file_name("kept-secrets")
}

pub(super) fn launch(root: &Path) -> Launch {
    let ring = Arc::new(StandIn::default());
    *ring.lack.lock().unwrap() = Some(Lack::Missing);
    secrets::stand_in(ring, dir(root));
    let safe = root.with_file_name("safe");
    let folder = root.with_file_name("desk");
    for dir in [&safe, &folder] {
        fs::create_dir_all(dir).unwrap();
    }
    let package = json!({"name":"safe", "displayName":"Safe", "publisher":"fixture", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./extension.cjs", "activationEvents":["*"]});
    fs::write(safe.join("package.json"), package.to_string()).unwrap();
    fs::write(safe.join("extension.cjs"), MAIN).unwrap();
    Launch {
        project: workspace::Project::open(vec![folder]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![safe],
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let says = |text: &'static str| {
        move |app: &Workbench, _: &App| app.status.iter().any(|one| one.entry.text == text)
    };
    let note = |app: &Workbench, text: &str| {
        let mut notes = app.notices.list.items().iter();
        let found = notes.find(|notice| notice.text.shown.contains(text));
        found.map(|notice| notice.id)
    };
    // The files that have a secret.
    let files = || {
        let entries = fs::read_dir(dir(root)).into_iter().flatten().flatten();
        let paths = entries.map(|entry| entry.path());
        let files = paths.filter(|path| path.extension().is_some_and(|ending| ending == "json"));
        files.collect::<Vec<_>>()
    };
    let missing = "found no keyring";
    // A message for the whole app comes in the latest window.
    let entered = handle.update(cx, |_, w, cx| windows::enter(view, w, cx));
    entered.unwrap();
    let choices = settings::profile().unwrap().join("argv.json");

    // Reading alone is no reason for a message.
    wait_for!(says("start: undefined"));
    assert_eq!(view.read_with(cx, |app, _| note(app, missing)), None);

    // The secret works, but only until the end.
    run(cx, "safe.store");
    wait_for!(says("token changed: made-up word"));
    wait_for!(|app: &Workbench, _: &App| note(app, missing).is_some());
    draw(cx, "no-keyring");
    assert!(files().is_empty() && !choices.exists());

    // The user wants it in a file, and the choice stays for the next start.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let asked = note(app, missing).unwrap();
            app.press_notice(asked, 0, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| note(app, "in a file now").is_some());
    assert_eq!(view.read_with(cx, |app, _| note(app, missing)), None);
    let [file] = &files()[..] else {
        panic!("{:?}", files())
    };
    let kept = fs::read_to_string(file).unwrap();
    assert_eq!(kept, json!({"token":"made-up word"}).to_string());
    let text = fs::read_to_string(choices).unwrap();
    assert!(text.contains(r#""password-store": "basic""#), "{text}");
    run(cx, "safe.read");
    wait_for!(says("read: made-up word"));
    run(cx, "safe.delete");
    wait_for!(says("token changed: undefined"));
    assert!(files().is_empty());
    println!(
        "Verified a secret of an extension without a keyring: in memory, a message, and then in a file."
    );
}
