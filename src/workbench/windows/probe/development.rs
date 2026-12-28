//! Windows for an extension that somebody works on: their title, what they
//! remember, what another program can tell them, and how tests end them.
use super::*;
use crate::workbench::{development, profiles::Ask};
use std::{ffi::OsString, process::Command};

const CODE: &str = "const v = require('vscode');
exports.activate = context => {
    const { extension, extensionMode } = context;
    v.window.setStatusBarMessage(`${extension.packageJSON.version} in mode ${extensionMode}`);
};
";
const TESTS: &str = "const v = require('vscode');
exports.run = async () => {
    const text = await v.workspace.openTextDocument({ content: 'a bird' });
    const editor = await v.window.showTextDocument(text);
    await editor.edit(edit => edit.insert(new v.Position(0, 0), 'not '));
    console.log('%s sings in %d characters', v.workspace.name, text.getText().length);
    if (v.workspace.name === 'cage') throw new Error('no bird sings here');
};
";

fn write(folder: &Path, version: &str) {
    let about = json!({
        "name": "bird", "publisher": "local", "version": version, "main": "./index.cjs",
        "engines": {"vscode": "^1.100.0"}, "activationEvents": ["onStartupFinished"],
        "capabilities": {"untrustedWorkspaces": {"supported": true}},
    });
    fs::write(folder.join("package.json"), about.to_string()).unwrap();
}

fn title(cx: &mut AsyncApp, item: &Item) -> String {
    with(cx, item, |app, w, cx| app.window_title(app.active, w, cx))
}

async fn window(cx: &mut AsyncApp, says: &str) -> Item {
    let item = count(cx, 1, "a window").await.remove(0);
    drop(item);
    settled(cx, says, |cx| {
        items(cx).iter().any(|item| {
            let mut status = item.1.read(cx).status.iter();
            status.any(|item| item.entry.text == says)
        })
    })
    .await;
    count(cx, 1, "the window").await.remove(0)
}

/// Run the tests in a window of another process.
async fn tests(cx: &mut AsyncApp, bird: &Path, folder: &Path) -> (String, Option<i32>) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    let named = |name: &str, path: PathBuf| format!("--{name}={}", path.display());
    command
        .arg(named("extensionDevelopmentPath", bird.into()))
        .arg(named("extensionTestsPath", bird.join("tests")))
        .arg(folder)
        .env("CODE_GPUI_DATA_DIR", bird.with_file_name("tests-state"))
        .env("CODE_GPUI_NO_INTERNET", "1")
        .env_remove("CODE_GPUI_DEVELOPMENT_WINDOW_PROBE");
    let done = cx.background_spawn(async move { command.output() });
    let done = done.await.unwrap();
    let text = String::from_utf8(done.stdout).unwrap();
    (text.replace("\r\n", "\n"), done.status.code())
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let [bird, tree, cage] = ["bird", "tree", "cage"].map(|name| base.join(name));
    for folder in [&bird, &tree, &cage] {
        fs::create_dir_all(folder).unwrap();
    }
    write(&bird, "1.0.0");
    fs::write(bird.join("index.cjs"), CODE).unwrap();
    fs::write(bird.join("tests.js"), TESTS).unwrap();
    let data = settings::profile().unwrap();

    let mut path = OsString::from("--extensionDevelopmentPath=");
    path.push(&bird);
    let args = [path.clone(), "--debugId=1".into(), tree.clone().into()];
    let launch = crate::cli::pretend(&args).unwrap();
    cx.update(|cx| start(launch, Ask::Usual, false, None, cx));
    let item = window(cx, "1.0.0 in mode 2").await;
    let name = title(cx, &item);
    assert!(
        name.starts_with("[Extension Development Host] tree"),
        "{name}"
    );
    let label = with(cx, &item, |app, w, cx| app.center_label(w, cx));
    assert_eq!(label, "[Extension Development Host] tree");
    draw(cx, &item, "development-window");

    // The program that has started the window has built the extension again.
    write(&bird, "1.1.0");
    drop(item);
    cx.update(|cx| development::obey("reload", cx));
    let item = window(cx, "1.1.0 in mode 2").await;
    with(cx, &item, |app, _, _| {
        assert!(app.develops() && app.workspace.project.folders[0].name == "tree");
    });
    drop(item);
    cx.update(|cx| development::obey("nonsense", cx));
    cx.update(|cx| development::obey("close", cx));

    // The next one has the same folder, and other windows never hear of it.
    restart(cx, true, crate::cli::pretend(&args[..1]).unwrap()).await;
    let item = window(cx, "1.1.0 in mode 2").await;
    let name = title(cx, &item);
    assert!(name.contains("tree"), "{name}");
    assert!(data.join("development").is_dir() && !data.join("windows").exists());
    let recent = fs::read_to_string(data.join("recent.json")).unwrap_or_default();
    assert!(!recent.contains("tree"), "{recent}");
    command(cx, &item, QUIT);
    drop(item);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;

    // Tests say how they went, and leave a text behind that nobody has saved.
    let (text, code) = tests(cx, &bird, &tree).await;
    assert_eq!((&*text, code), ("tree sings in 10 characters\n", Some(0)));
    let (text, code) = tests(cx, &bird, &cage).await;
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.starts_with("cage sings in 10 characters\nError: no bird sings here\n"),
        "{text}"
    );
    println!(
        "Verified the window of an extension that somebody works on: its title, a new start after a change, its own list of folders, and tests that end it with their result."
    );
}
