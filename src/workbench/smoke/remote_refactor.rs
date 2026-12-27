//! The preview of refactorings that change files of "another computer", also
//! closed ones: what it shows, and what it makes of them over there.
use super::*;
use crate::{
    remote,
    workbench::{
        distant::Reach,
        refactor::{self, Row},
    },
};
use gpui::AsyncApp;

const MANIFEST: &str = r#"{"publisher":"test","name":"words","version":"1.0.0","engines":{"vscode":"^1.90.0"},
"main":"./main.js","activationEvents":["onStartupFinished"]}"#;

const CODE: &str = r#"const { languages, workspace, CodeAction, CodeActionKind, Position, Range, Uri, WorkspaceEdit } = require('vscode');
exports.activate = context => {
  const file = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
  const change = async (edit, word, next, metadata) => {
    for (const name of ['main.txt', 'lib/other.txt']) {
      const open = workspace.textDocuments.find(doc => doc.uri.path === file(name).path);
      const text = open ? open.getText() : Buffer.from(await workspace.fs.readFile(file(name))).toString();
      text.split('\n').forEach((line, row) => {
        const at = line.indexOf(word);
        if (at >= 0) edit.replace(file(name), new Range(row, at, row, at + word.length), next, metadata);
      });
    }
    return edit;
  };
  const kind = CodeActionKind.RefactorRewrite;
  context.subscriptions.push(
    languages.registerRenameProvider('*', {
      provideRenameEdits: (document, position, name) =>
        change(new WorkspaceEdit(), document.getText(document.getWordRangeAtPosition(position)), name),
    }),
    languages.registerCodeActionsProvider('*', {
      async provideCodeActions() {
        const action = new CodeAction('Tidy files', kind), files = { label: 'Files', needsConfirmation: true };
        action.edit = await change(new WorkspaceEdit(), 'print', 'show', { label: 'Calls', needsConfirmation: false });
        action.edit.createFile(file('new.txt'), { contents: Buffer.from('new\n') }, files);
        action.edit.renameFile(file('old.txt'), file('lib/moved.txt'), {}, files);
        action.edit.insert(file('lib/moved.txt'), new Position(0, 0), 'very ', files);
        action.edit.deleteFile(file('gone.txt'), {}, files);
        return [action];
      },
    }, { providedCodeActionKinds: [kind] }));
};"#;

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    let files = there.join("files");
    fs::create_dir_all(files.join("lib")).unwrap();
    for (name, text) in [
        ("main.txt", "let word = one;\nuse(word);\n"),
        ("lib/other.txt", "print(word);\n"),
        ("old.txt", "old\n"),
        ("gone.txt", "gone\n"),
    ] {
        fs::write(files.join(name), text).unwrap();
    }
    let extension = there.join("server/extensions/test.words-1.0.0");
    fs::create_dir_all(&extension).unwrap();
    fs::write(extension.join("package.json"), MANIFEST).unwrap();
    fs::write(extension.join("main.js"), CODE).unwrap();
    let finder = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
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
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let (folder, there) = &folder();
    let main = folder.join("main.txt");
    let read = |name: &str| fs::read_to_string(there.join("files").join(name)).unwrap_or_default();
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    // The file that the comparison shows, with its text afterwards.
    let compared = |app: &Workbench| {
        let page = app.active_multi_diff()?;
        let (name, _) = page.cursor()?;
        let text = page.after(&name)?.to_owned();
        Some((name, text))
    };
    let is = |name: &str, text: &str| Some((name.to_owned(), text.to_owned()));
    let names = |app: &Workbench| {
        let live = app.refactor.live.as_ref().unwrap();
        let files = live.rows.iter().filter_map(|row| match row {
            Row::File(_, file) => Some(live.model.files[*file].name()),
            _ => None,
        });
        files.collect::<Vec<_>>()
    };

    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here && app.is_settled());
    update(cx, &|app, w, cx| {
        let at = Pos {
            line: 0,
            character: 5,
        };
        app.open_file(&main, Some(at), w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&main));
    update(cx, &|app, w, cx| app.focus_editor(w, cx));
    wait_for!(|app: &Workbench, _: &App| {
        let [.., (_, kinds)] = app.code_actions.context();
        kinds.contains("refactor.rewrite")
    });

    // A new name for a word, which is also in a closed file.
    key(cx, "f2");
    wait_for!(|app: &Workbench, _: &App| {
        let input = app.picker.as_ref().and_then(Picker::input);
        input.is_some_and(|input| input.options.preview && input.options.prompt.is_some())
    });
    for letter in ["t", "e", "r", "m"] {
        key(cx, letter);
    }
    key(cx, "shift-enter");
    wait_for!(|app: &Workbench, _: &App| app.refactoring());
    view.read_with(cx, |app, _| {
        let mut names = names(app);
        names.sort();
        assert_eq!(names, ["main.txt", "other.txt"]);
        assert_eq!(app.refactor.live.as_ref().unwrap().rows.len(), 5);
    });
    let closed = |app: &Workbench, _: &App| compared(app) == is("other.txt", "print(term);\n");
    key(cx, "down");
    key(cx, "down");
    wait_for!(closed);
    draw(cx, "remote-refactor-compare");
    view.read_with(cx, |app, _| {
        let page = app.active_multi_diff().unwrap();
        let folders = page.list.files.iter();
        let folders = folders.map(|file| app.change_label(file.entry.uri()).1);
        assert_eq!(folders.collect::<Vec<_>>(), ["", "lib"]);
    });
    key(cx, "secondary-enter");
    wait_for!(|app: &Workbench, _: &App| !app.refactoring());
    wait_for!(|_: &Workbench, _: &App| read("lib/other.txt") == "print(term);\n");
    let both = "let term = one;\nuse(term);\n";
    wait_for!(|_: &Workbench, _: &App| read("main.txt") == both);
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 1 && !app.tabs[0].dirty());

    // New, moved and deleted files wait for a check.
    update(cx, &|app, w, cx| {
        app.focus_editor(w, cx);
        app.command(&Cmd(code_actions::REFACTOR), w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.action_list.titles().len() == 1);
    key(cx, "secondary-enter");
    wait_for!(|app: &Workbench, _: &App| app.refactoring());
    for name in ["new.txt", "old.txt"] {
        let row = view.read_with(cx, |app, _| {
            let live = app.refactor.live.as_ref().unwrap();
            let is_it = |row: &Row| matches!(row, Row::File(_, file) if live.model.files[*file].name() == name);
            live.rows.iter().position(is_it).unwrap()
        });
        key(cx, "home");
        for _ in 0..row {
            key(cx, "down");
        }
        let at = view.read_with(cx, |app, _| app.refactor.live.as_ref().unwrap().at());
        assert_eq!(at, Some(row));
        key(cx, "space");
        draw(cx, "");
    }
    wait_for!(|app: &Workbench, _: &App| compared(app) == is("old.txt", "very old\n"));
    draw(cx, "remote-refactor-files");
    update(cx, &|app, w, cx| app.command(&Cmd(refactor::APPLY), w, cx));
    wait_for!(|app: &Workbench, _: &App| !app.refactoring());
    wait_for!(|_: &Workbench, _: &App| read("lib/moved.txt") == "very old\n");
    wait_for!(|_: &Workbench, _: &App| read("lib/other.txt") == "show(term);\n");
    assert_eq!((&*read("new.txt"), &*read("gone.txt")), ("new\n", "gone\n"));
    assert!(!there.join("files/old.txt").exists());
    println!(
        "Verified refactorings of files on another computer: a preview with closed files, a new name in all of them, and new and moved files."
    );
}
