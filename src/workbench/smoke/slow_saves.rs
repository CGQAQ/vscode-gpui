//! Extensions that take long before a file is saved or renamed: what tells so,
//! and how to go on without them.
use super::*;
use gpui::AsyncApp;

const BAR: &str = "Saving 'a.txt'";
const FORMATTER: &str = "Running 'Slow Tools' Formatter (configure).";
const FAR: &str = "far:/far.txt";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("slow-saves");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let settings = r#"{"editor.formatOnSave": true}"#;
    fs::write(base.join(".vscode/settings.json"), settings).unwrap();
    fs::write(base.join("a.txt"), "first\n").unwrap();
    fs::write(base.join("far.txt"), "far\n").unwrap();
    let extension = root.with_file_name("slow-saves-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"slow","displayName":"Slow Tools","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    // What a formatter does depends on the text.
    let provider = r"
const vscode = require('vscode');
const { languages, workspace, TextEdit, Position, Uri } = vscode;
const near = uri => Uri.file(workspace.workspaceFolders[0].uri.fsPath + uri.path);
exports.activate = context => context.subscriptions.push(
  vscode.commands.registerCommand('slow.far', () => vscode.window.showTextDocument(Uri.parse('far:/far.txt'))),
  workspace.registerFileSystemProvider('far', {
    onDidChangeFile: new vscode.EventEmitter().event, watch: () => ({ dispose() {} }),
    stat: uri => workspace.fs.stat(near(uri)), readFile: uri => workspace.fs.readFile(near(uri)),
    writeFile: (uri, bytes) => workspace.fs.writeFile(near(uri), bytes),
    readDirectory: () => [], createDirectory() {}, delete() {}, rename() {},
  }),
  languages.registerDocumentFormattingEditProvider([{ scheme: 'file' }, { scheme: 'far' }], {
    provideDocumentFormattingEdits(doc) {
      const text = doc.getText();
      if (text.startsWith('slow')) return new Promise(() => {});
      if (text.startsWith('broken')) throw new Error('No idea how to format this');
      if (text.startsWith('refused')) throw new vscode.CancellationError();
      return [TextEdit.insert(new Position(0, 0), '# ')];
    },
  }),
  workspace.onWillRenameFiles(event => event.waitUntil(new Promise(() => {}))),
  console.log('Slow Tools are ready'));
";
    fs::write(extension.join("extension.cjs"), provider).unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("a.txt").into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("slow-saves")).unwrap();
    let (file, far) = (base.join("a.txt"), base.join("far.txt"));
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let on_disk = |path: &Path| fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let told = |app: &Workbench| {
        let items = app.notices.list.items().iter();
        items.map(|n| n.text.shown.clone()).collect::<Vec<_>>()
    };
    // The entry in the status bar that can cancel something.
    let bar = |app: &Workbench, title: &str| {
        let mut all = app.progress.values();
        all.find(|p| p.title == title).map(|p| p.id)
    };
    let press = |cx: &mut AsyncApp, text: &str, label: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let mut all = app.notices.list.items().iter();
                let notice = all.find(|n| n.text.shown == text).unwrap();
                let buttons: Vec<_> = notice.buttons.iter().map(|b| &*b.label).collect();
                assert_eq!(buttons, [label]);
                app.press_notice(notice.id, 0, w, cx);
            })
            .unwrap();
    };
    let is_dirty = |app: &Workbench| app.tabs[app.active].dirty();
    let is_ready = |line: &String| line.contains("Slow Tools are ready");
    wait_for!(|app: &Workbench, _: &App| app.output.iter().any(is_ready));

    // The status bar tells first. Then a message can end the wait.
    write(cx, "slow one\n");
    run(cx, "save");
    view.read_with(cx, |app, _| assert!(bar(app, BAR).is_none()));
    wait_for!(|app: &Workbench, _: &App| bar(app, BAR).is_some());
    draw(cx, "slow-saves-bar");
    view.read_with(cx, |app, _| assert!(is_dirty(app)));
    wait_for!(|app: &Workbench, _: &App| told(app).contains(&FORMATTER.into()));
    draw(cx, "slow-saves-message");
    press(cx, FORMATTER, "Skip");
    wait_for!(|app: &Workbench, _: &App| !is_dirty(app));
    assert_eq!(on_disk(&file), "slow one\n");
    let quiet = |app: &Workbench| app.progress.is_empty() && told(app).is_empty();
    view.read_with(cx, |app, _| assert!(quiet(app)));

    // Nothing is written after Cancel.
    write(cx, "slow two\n");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| bar(app, BAR).is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.stop_progress(bar(app, BAR).unwrap(), w, cx);
            assert!(!app.changing_files() && is_dirty(app) && quiet(app));
        })
        .unwrap();
    assert_eq!(on_disk(&file), "slow one\n");

    // Who goes on typing saves that as well.
    run(cx, "save");
    write(cx, "slow three\n");
    wait_for!(|app: &Workbench, _: &App| !is_dirty(app));
    assert_eq!(on_disk(&file), "slow three\n");

    // A formatter that fails is left out. It can also prevent the save.
    for (text, saved) in [
        ("broken\n", "broken\n"),
        ("refused\n", "broken\n"),
        ("quick\n", "# quick\n"),
    ] {
        write(cx, text);
        run(cx, "save");
        wait_for!(|app: &Workbench, _: &App| !app.changing_files());
        assert_eq!(on_disk(&file), saved);
        view.read_with(cx, |app, _| {
            assert_eq!(is_dirty(app), text == "refused\n");
            assert!(quiet(app), "{:?}", told(app));
        });
    }

    // Files of an extension are formatted, too.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"slow.far","args":[]}));
    });
    let is_far =
        |app: &Workbench| matches!(&app.tabs[app.active], Tab::Virtual(doc) if doc.uri == FAR);
    wait_for!(|app: &Workbench, _: &App| is_far(app));
    write(cx, "quick\n");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !is_dirty(app));
    assert_eq!(on_disk(&far), "# quick\n");
    write(cx, "slow\n");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| told(app).contains(&FORMATTER.into()));
    draw(cx, "slow-saves-provider");
    press(cx, FORMATTER, "Skip");
    wait_for!(|app: &Workbench, _: &App| !is_dirty(app));
    assert_eq!(on_disk(&far), "slow\n");
    write(cx, "slow two\n");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| bar(app, "Saving 'far.txt'").is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.stop_progress(bar(app, "Saving 'far.txt'").unwrap(), w, cx);
            assert!(is_dirty(app) && quiet(app));
        })
        .unwrap();
    assert_eq!(on_disk(&far), "slow\n");
    write(cx, "quick two\n");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !is_dirty(app));
    assert_eq!(on_disk(&far), "# quick two\n");
    // Without any text it has changed as well.
    write(cx, "");
    view.read_with(cx, |app, _| assert!(is_dirty(app)));
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !is_dirty(app));
    assert_eq!(on_disk(&far), "# ");

    // A new name does not wait for all extensions either.
    let renames = "Running 'File Rename' participants...";
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.exercise_rename(file.clone(), "b.txt", w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| told(app).contains(&renames.into()));
    draw(cx, "slow-saves-rename");
    assert!(file.exists());
    press(cx, renames, "Cancel");
    wait_for!(|app: &Workbench, _: &App| base.join("b.txt").exists() && quiet(app));
    assert!(!file.exists());
    println!(
        "Verified slow extensions before a file is saved or renamed: the status bar, the message with Skip, Cancel, typing meanwhile, mistakes, and files of an extension."
    );
}
