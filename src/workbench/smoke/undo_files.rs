//! One step for a change that also creates, renames and deletes files, or
//! that reaches cells, texts of extensions and another window.
use super::*;
use gpui::AsyncApp;

const MEMO: &str = "memo:/notes.txt";
const REDO: &str = if cfg!(target_os = "macos") {
    "cmd-shift-z"
} else {
    "cmd-y"
};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("file-undo");
    let extension = root.with_file_name("file-undo-extension");
    for folder in [&base, &extension] {
        fs::create_dir_all(folder).unwrap();
    }
    for name in ["old.txt", "user.txt", "gone.txt", "third.txt"] {
        fs::write(base.join(name), format!("word in {name}\n")).unwrap();
    }
    fs::write(base.join("book.cells"), "word one\nword two\nword three").unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"file-undo","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[{"type":"cells","displayName":"Cells",
            "selector":[{"filenamePattern":"*.cells"}]}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const v = require('vscode');
const files = new Map([['/notes.txt', Buffer.from('word in notes\n')]]);
const changed = new v.EventEmitter();
const memo = {
  onDidChangeFile: changed.event,
  watch: () => new v.Disposable(() => {}),
  stat(uri) {
    const data = files.get(uri.path);
    if (!data) throw v.FileSystemError.FileNotFound(uri);
    return { type: v.FileType.File, ctime: 0, mtime: 0, size: data.length };
  },
  readDirectory: () => [],
  readFile: uri => files.get(uri.path),
  writeFile: (uri, data) => { files.set(uri.path, Buffer.from(data)); },
  createDirectory() {}, delete() {}, rename() {},
};
exports.activate = context => {
  const at = name => v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, name);
  const word = new v.Range(0, 0, 0, 4);
  const report = text => v.window.showInformationMessage(text);
  const names = uris => uris.map(uri => uri.path.split('/').pop()).sort().join(',');
  const command = (id, run) => v.commands.registerCommand('fixture.' + id, run);
  const apply = async (id, edit) => report(id + ' ' + await v.workspace.applyEdit(edit));
  let follows = false;
  context.subscriptions.push(
    v.workspace.registerFileSystemProvider('memo', memo),
    v.workspace.registerNotebookSerializer('cells', {
      deserializeNotebook: bytes => new v.NotebookData(Buffer.from(bytes).toString().split('\n').map(text =>
        new v.NotebookCellData(v.NotebookCellKind.Code, text, 'plaintext'))),
      serializeNotebook: data => Buffer.from(data.cells.map(cell => cell.value).join('\n')),
    }),
    v.workspace.onDidCreateFiles(e => report('created ' + names(e.files))),
    v.workspace.onDidDeleteFiles(e => report('deleted ' + names(e.files))),
    v.workspace.onDidRenameFiles(e => report('renamed ' + names(e.files.map(file => file.newUri)))),
    v.workspace.onWillRenameFiles(e => {
      if (!follows) return;
      report('asked');
      const edit = new v.WorkspaceEdit();
      edit.replace(at('user.txt'), word, 'link');
      e.waitUntil(Promise.resolve(edit));
    }),
    command('follow', () => { follows = true; report('follows'); }),
    command('memo', () => v.window.showTextDocument(v.Uri.parse('memo:/notes.txt'), { preview: false })),
    command('files', () => {
      const edit = new v.WorkspaceEdit();
      edit.renameFile(at('old.txt'), at('new.txt'));
      edit.replace(at('user.txt'), word, 'next');
      edit.createFile(at('made.txt'), { contents: Buffer.from('made\n') });
      edit.deleteFile(at('gone.txt'));
      return apply('files', edit);
    }),
    command('texts', () => {
      const edit = new v.WorkspaceEdit();
      const book = v.workspace.notebookDocuments[0];
      for (const uri of [at('user.txt'), at('third.txt'), v.Uri.parse('memo:/notes.txt'),
        book.cellAt(0).document.uri, book.cellAt(2).document.uri]) edit.replace(uri, word, 'text');
      return apply('texts', edit);
    }),
  );
  report('ready');
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("user.txt").into()],
        extensions: vec![extension],
    }
}

/// The first word of every cell.
fn cells(app: &Workbench) -> Vec<&str> {
    let mut books = app.tabs.iter().filter_map(|tab| match tab {
        Tab::Notebook(book) => Some(book),
        _ => None,
    });
    let texts = books.next().into_iter().flat_map(|book| book.texts());
    texts
        .map(|doc| doc.text.split(' ').next().unwrap())
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    cx.update(answers::install);
    let base = root.with_file_name("file-undo");
    let path = |name: &str| base.join(name);
    let names = || {
        let files = fs::read_dir(&base).unwrap();
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.filter(|name| name.ends_with(".txt")).collect();
        names.sort();
        names
    };
    let before = ["gone.txt", "old.txt", "third.txt", "user.txt"];
    let after = ["made.txt", "new.txt", "third.txt", "user.txt"];
    let said = |text: &'static str, times: usize| {
        move |app: &Workbench, _: &App| {
            app.output.iter().filter(|line| *line == text).count() == times
        }
    };
    let word = |app: &Workbench, name: &str| {
        let doc = app.index(&path(name)).and_then(|ix| app.tabs[ix].doc());
        let word = doc.and_then(|doc| doc.text.split(' ').next());
        word.unwrap_or("closed").to_owned()
    };
    let memo = |app: &Workbench| {
        let doc = app.virtual_editor(MEMO).unwrap();
        doc.text.split(' ').next().unwrap().to_owned()
    };
    let run = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| app.execute(&format!("fixture.{id}")));
    };
    let show = |cx: &mut AsyncApp, name: &str| {
        let path = path(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.turn_home(w, cx);
                assert!(app.open_file(&path, None, w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let everywhere = "Would you like to undo 'Workspace Edit' across all files?";
    let settle = async |cx: &mut AsyncApp| {
        let timer = cx.background_executor().timer(Duration::from_millis(300));
        timer.await;
        draw(cx, "");
        assert!(cx.update(|cx| answers::done(cx)));
    };
    let warned = |text: String| {
        move |app: &Workbench, _: &App| app.toast.as_ref().is_some_and(|toast| toast.1 == text)
    };
    // The deletion has a question of its own. Cancel is its first answer.
    macro_rules! change_files {
        ($times:expr) => {
            run(cx, "files");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
            draw(cx, "");
            key(cx, "down");
            key(cx, "enter");
            wait_for!(said("files true", $times));
            draw(cx, "");
        };
    }
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.enableTrash", json!(false), cx)
            .unwrap();
    });
    wait_for!(said("ready", 1));

    // Texts, new, renamed and deleted files are one step.
    show(cx, "user.txt");
    change_files!(1);
    assert_eq!(names(), after);
    view.read_with(cx, |app, _| assert_eq!(word(app, "user.txt"), "next"));
    expect(cx, everywhere, "Undo in 4 Files");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| names() == before && word(app, "user.txt") == "word");
    settle(cx).await;
    let gone = fs::read_to_string(path("gone.txt")).unwrap();
    assert_eq!(gone, "word in gone.txt\n");
    view.read_with(cx, |app, _| assert!(!app.tabs[app.active].dirty()));
    // Extensions hear of it like of any other change.
    wait_for!(said("renamed old.txt", 1));
    wait_for!(said("created gone.txt", 1));
    wait_for!(said("deleted made.txt", 1));

    // Redo does all of it again without a question.
    key(cx, "cmd-shift-z");
    wait_for!(|app: &Workbench, _: &App| names() == after && word(app, "user.txt") == "next");
    settle(cx).await;
    assert_eq!(fs::read_to_string(path("made.txt")).unwrap(), "made\n");

    // Something else was written into the new file, which stays.
    fs::write(path("made.txt"), "mine\n").unwrap();
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| word(app, "user.txt") == "word");
    let made = path("made.txt");
    wait_for!(warned(format!(
        "Could not undo 'Workspace Edit' across all files because changes were made to {}",
        made.display()
    )));
    settle(cx).await;
    assert_eq!(names(), after);

    // This file alone leaves the others.
    fs::remove_file(path("made.txt")).unwrap();
    fs::rename(path("new.txt"), path("old.txt")).unwrap();
    fs::write(path("gone.txt"), "word in gone.txt\n").unwrap();
    change_files!(2);
    expect(cx, everywhere, "Undo this File");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| word(app, "user.txt") == "word");
    settle(cx).await;
    assert_eq!(names(), after);

    // A new name that is taken again.
    fs::remove_file(path("made.txt")).unwrap();
    fs::rename(path("new.txt"), path("old.txt")).unwrap();
    fs::write(path("gone.txt"), "word in gone.txt\n").unwrap();
    change_files!(3);
    fs::write(path("old.txt"), "").unwrap();
    // Of many messages at once, the last ones are in the list only.
    let quiet = cx.background_executor().timer(Duration::from_secs(1));
    quiet.await;
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| word(app, "user.txt") == "word");
    wait_for!(warned(
        "Could not undo 'Workspace Edit' across all files. “old.txt” already exists.".into()
    ));
    settle(cx).await;
    view.read_with(cx, |app, _| {
        let mut toasts = app.notices.list.toasts();
        assert!(toasts.any(|notice| notice.text.raw.starts_with("Could not undo")));
    });
    draw(cx, "undo-files-taken");
    fs::remove_file(path("made.txt")).unwrap();
    fs::rename(path("new.txt"), path("old.txt")).unwrap();
    fs::write(path("gone.txt"), "word in gone.txt\n").unwrap();

    // Two cells, the text of an extension, an open and a closed file, and a
    // file in its own window.
    let book = path("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&book, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| cells(app) == ["word"; 3]);
    run(cx, "memo");
    wait_for!(|app: &Workbench, _: &App| app.virtual_editor(MEMO).is_some());
    draw(cx, "");
    show(cx, "user.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(auxiliary::MOVE), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    let redraw = |cx: &mut AsyncApp| {
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        draw(cx, "");
    };
    redraw(cx);
    run(cx, "texts");
    wait_for!(said("texts true", 1));
    // The words of all texts, to see which one is wrong.
    let words = |app: &Workbench| {
        let mut words: Vec<_> = cells(app).into_iter().map(str::to_owned).collect();
        words.extend([memo(app), word(app, "user.txt"), word(app, "third.txt")]);
        words
    };
    macro_rules! wait_for_all {
        ($word:expr) => {
            let all = [$word, "word", $word, $word, $word, $word];
            for _ in 0..100 {
                if view.read_with(cx, |app, _| words(app) == all) {
                    break;
                }
                let timer = cx.background_executor().timer(Duration::from_millis(50));
                timer.await;
            }
            view.read_with(cx, |app, _| {
                assert_eq!(words(app), all, "{:?}", app.output.back())
            });
        };
    }
    wait_for_all!("text");
    redraw(cx);
    let in_window = |cx: &mut AsyncApp, text: &str| {
        redraw(cx);
        let shown = input.read_with(cx, |state, _| state.value().to_string());
        assert_eq!(shown, format!("{text} in user.txt\n"));
    };
    in_window(cx, "text");
    show(cx, "third.txt");
    expect(cx, everywhere, "Undo in 4 Files");
    key(cx, "cmd-z");
    wait_for_all!("word");
    settle(cx).await;
    in_window(cx, "word");
    // The same step from the list of cells, and then from the text of one.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.notebook_index(&book).unwrap();
            app.activate(ix, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    draw(cx, "");
    key(cx, REDO);
    wait_for_all!("text");
    settle(cx).await;
    in_window(cx, "text");
    draw(cx, "undo-files-cells");
    expect(cx, everywhere, "Undo in 4 Files");
    key(cx, "enter");
    key(cx, "cmd-z");
    wait_for_all!("word");
    settle(cx).await;
    // The other window asks as well, and there it is about the file in it.
    run(cx, "texts");
    wait_for!(said("texts true", 2));
    wait_for_all!("text");
    in_window(cx, "text");
    expect(cx, everywhere, "Undo this File");
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(keystroke("cmd-z", cx), cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| word(app, "user.txt") == "word");
    settle(cx).await;
    in_window(cx, "word");
    view.read_with(cx, |app, _| {
        assert_eq!(words(app), ["text", "word", "text", "text", "word", "text"]);
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());

    // What an extension changes when a file gets a new name goes back with it.
    run(cx, "follow");
    wait_for!(said("follows", 1));
    let old = path("old.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.exercise_rename(old, "other.txt", w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| word(app, "user.txt") == "link" && !app.explorer.busy());
    show(cx, "user.txt");
    let question = "Would you like to undo “Rename old.txt to other.txt”?";
    let renamed = ["gone.txt", "other.txt", "third.txt", "user.txt"];
    expect(cx, question, "No");
    key(cx, "cmd-z");
    settle(cx).await;
    assert_eq!(names(), renamed);
    expect(cx, question, "Yes");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| names() == before && word(app, "user.txt") == "word");
    settle(cx).await;
    // Explorer does it again, also in the text, and nobody is asked.
    view.downgrade()
        .update_in(cx, |app, w, cx| w.focus(&app.explorer.focus, cx))
        .unwrap();
    key(cx, "cmd-shift-z");
    wait_for!(|app: &Workbench, _: &App| names() == renamed && word(app, "user.txt") == "link");
    settle(cx).await;
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| names() == before && word(app, "user.txt") == "word");
    settle(cx).await;
    view.read_with(cx, |app, cx| assert!(said("asked", 1)(app, cx)));
    println!(
        "Verified one undo and redo for created, renamed and deleted files with their texts, for cells, texts of extensions and other windows, and for edits that go with a rename in Explorer."
    );
}
