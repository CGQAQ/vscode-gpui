//! Open notebooks whose files get another name, other contents or go away,
//! and edits of an extension that change cells, texts and files at once.
use super::*;
use gpui::AsyncApp;

const REDO: &str = if cfg!(target_os = "macos") {
    "cmd-shift-z"
} else {
    "cmd-y"
};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-moves");
    let extension = root.with_file_name("notebook-moves-extension");
    for folder in [&base, &extension] {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(base.join("user.txt"), "word in a text\n").unwrap();
    fs::write(base.join("plan.cells"), "one\ntwo\nthree").unwrap();
    fs::write(base.join("other.cells"), "other").unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"moves","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[{"type":"cells","displayName":"Cells",
            "selector":[{"filenamePattern":"*.cells"}]}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const v = require('vscode');
exports.activate = context => {
  const at = name => v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, name);
  const report = text => v.window.showInformationMessage(text);
  const { insertCells, deleteCells } = v.NotebookEdit;
  const cell = text => new v.NotebookCellData(v.NotebookCellKind.Code, text, 'plaintext');
  const command = (id, change) => v.commands.registerCommand('fixture.' + id, async () => {
    const edit = new v.WorkspaceEdit();
    change(edit);
    report(id + ' ' + await v.workspace.applyEdit(edit));
  });
  const far = v.Uri.parse('mem:/far.cells'), files = new Map([[far.path, Buffer.from('far')]]);
  const file = uri => files.get(uri.path) ?? (() => { throw v.FileSystemError.FileNotFound(uri); })();
  context.subscriptions.push(
    v.workspace.registerFileSystemProvider('mem', {
      onDidChangeFile: () => new v.Disposable(() => {}), watch: () => new v.Disposable(() => {}),
      stat: uri => ({ type: 1, ctime: 0, mtime: 0, size: file(uri).length }), readFile: file,
      writeFile: (uri, bytes) => { files.set(uri.path, bytes); }, readDirectory: () => [], createDirectory() {}, delete() {},
      rename(from, to) { files.set(to.path, file(from)); files.delete(from.path); },
    }),
    v.commands.registerCommand('fixture.far', () => v.commands.executeCommand('vscode.open', far)),
    command('near', edit => edit.renameFile(far, v.Uri.parse('mem:/near.cells'))),
    v.workspace.registerNotebookSerializer('cells', {
      deserializeNotebook: bytes => new v.NotebookData(Buffer.from(bytes).toString().split('\n').map(cell)),
      serializeNotebook: data => Buffer.from(data.cells.map(cell => cell.value).join('\n')),
    }),
    v.commands.registerCommand('fixture.look', () => report('open ' + v.workspace.notebookDocuments
      .map(book => book.uri.path.split('/').pop() + (book.isDirty ? '*' : '')).sort().join(' '))),
    command('mixed', edit => {
      const book = v.workspace.notebookDocuments.find(book => book.uri.path.endsWith('plan.cells'));
      edit.set(book.uri, [insertCells(0, [cell('new')]), deleteCells(new v.NotebookRange(1, 2))]);
      edit.replace(at('user.txt'), new v.Range(0, 0, 0, 4), 'next');
      edit.replace(book.cellAt(2).document.uri, new v.Range(0, 0, 0, 5), 'drei');
      edit.createFile(at('made.txt'), { contents: Buffer.from('made\n') });
      edit.renameFile(book.uri, at('later.cells'));
      edit.set(at('later.cells'), [insertCells(3, [cell('last')])]);
    }),
    command('books', edit => {
      for (const name of ['plan.cells', 'other.cells']) edit.set(at(name), [insertCells(0, [cell('both')])]);
    }),
    command('fill', edit => edit.createFile(at('other.cells'), { overwrite: true, contents: Buffer.from('filled\nagain') })),
    command('delete', edit => edit.deleteFile(at('other.cells'))),
    command('folder', edit => {
      edit.createFile(at('box'), { folder: true });
      edit.set(at('renamed.cells'), [insertCells(0, [cell('boxed')])]);
      edit.renameFile(at('user.txt'), at('box/user.txt'));
    }),
  );
  report('ready');
};
",
    )
    .unwrap();
    let trash = root.with_file_name("notebook-moves-trash");
    workspace::operations::KEEP.set(trash).unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("user.txt").into()],
        extensions: vec![extension],
    }
}

/// The texts of all cells of an open notebook.
fn cells(app: &Workbench, path: &Path) -> Vec<String> {
    match app.notebook_index(path).map(|ix| &app.tabs[ix]) {
        Some(Tab::Notebook(book)) => book.texts().map(|doc| doc.text.to_string()).collect(),
        _ => vec![],
    }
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
    let base = root.with_file_name("notebook-moves");
    let path = |name: &str| base.join(name);
    let names = || {
        let files = fs::read_dir(&base).unwrap();
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    };
    let said = |text: &'static str, times: usize| {
        move |app: &Workbench, _: &App| {
            app.output.iter().filter(|line| *line == text).count() == times
        }
    };
    let has = |name: &str, texts: &[&str]| {
        let (path, texts) = (path(name), texts.iter().map(|text| text.to_string()));
        let texts: Vec<_> = texts.collect();
        move |app: &Workbench, _: &App| cells(app, &path) == texts
    };
    let text = |app: &Workbench| {
        let ix = app.index(&path("user.txt")).unwrap();
        app.tabs[ix].doc().unwrap().text.to_string()
    };
    let run = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| app.execute(&format!("fixture.{id}")));
    };
    let show = |cx: &mut AsyncApp, name: &str| {
        let path = path(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.index(&path).or_else(|| app.notebook_index(&path));
                app.activate(ix.unwrap(), w, cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = path(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
            .unwrap();
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let settle = async |cx: &mut AsyncApp| {
        let timer = cx.background_executor().timer(Duration::from_millis(300));
        timer.await;
        draw(cx, "");
        assert!(cx.update(|cx| answers::done(cx)));
    };
    let rename = |cx: &mut AsyncApp, from: &str, to: &'static str| {
        let from = path(from);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.exercise_rename(from, to, w, cx))
            .unwrap();
    };
    // Nothing may go to the Recycle Bin. Deletions ask instead, and Cancel is
    // the first answer.
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.enableTrash", json!(false), cx)
            .unwrap();
    });
    macro_rules! confirm {
        () => {
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
            draw(cx, "");
            key(cx, "down");
            key(cx, "enter");
        };
    }
    wait_for!(said("ready", 1));
    let before = ["other.cells", "plan.cells", "user.txt"];
    let after = ["later.cells", "made.txt", "other.cells", "user.txt"];

    // Cells, texts and files are one step, although they come one by one.
    open(cx, "plan.cells");
    wait_for!(has("plan.cells", &["one", "two", "three"]));
    run(cx, "mixed");
    wait_for!(said("mixed true", 1));
    let changed = ["new", "one", "drei", "last"];
    wait_for!(has("later.cells", &changed));
    assert_eq!(names(), after);
    view.read_with(cx, |app, _| assert_eq!(text(app), "next in a text\n"));
    show(cx, "later.cells");
    draw(cx, "notebook-moves-mixed");
    let everywhere = "Would you like to undo 'Workspace Edit' across all files?";
    expect(cx, everywhere, "Undo in 3 Files");
    key(cx, "cmd-z");
    wait_for!(has("plan.cells", &["one", "two", "three"]));
    wait_for!(|app: &Workbench, _: &App| names() == before && text(app) == "word in a text\n");
    settle(cx).await;
    // All of it comes again without a question.
    show(cx, "plan.cells");
    key(cx, REDO);
    wait_for!(has("later.cells", &changed));
    wait_for!(|app: &Workbench, _: &App| names() == after && text(app) == "next in a text\n");
    settle(cx).await;
    // The text knows of it too.
    show(cx, "user.txt");
    expect(cx, everywhere, "Undo in 3 Files");
    key(cx, "cmd-z");
    wait_for!(has("plan.cells", &["one", "two", "three"]));
    wait_for!(|app: &Workbench, _: &App| names() == before && text(app) == "word in a text\n");
    settle(cx).await;

    // New cells in two notebooks are one step as well. No text changes, so
    // nobody is asked.
    open(cx, "other.cells");
    wait_for!(has("other.cells", &["other"]));
    run(cx, "books");
    wait_for!(said("books true", 1));
    wait_for!(has("other.cells", &["both", "other"]));
    wait_for!(has("plan.cells", &["both", "one", "two", "three"]));
    show(cx, "plan.cells");
    key(cx, "cmd-z");
    wait_for!(has("other.cells", &["other"]));
    wait_for!(has("plan.cells", &["one", "two", "three"]));
    settle(cx).await;

    // Explorer gives an open notebook another name. What is not saved stays,
    // and so does Undo.
    run(cx, "books");
    wait_for!(said("books true", 2));
    wait_for!(has("plan.cells", &["both", "one", "two", "three"]));
    rename(cx, "plan.cells", "renamed.cells");
    wait_for!(has("renamed.cells", &["both", "one", "two", "three"]));
    wait_for!(|app: &Workbench, _: &App| !app.explorer.busy());
    run(cx, "look");
    wait_for!(said("open other.cells* renamed.cells*", 1));
    show(cx, "renamed.cells");
    draw(cx, "notebook-moves-renamed");
    key(cx, "cmd-s");
    let renamed = path("renamed.cells");
    wait_for!(|_: &Workbench, _: &App| {
        fs::read_to_string(&renamed).unwrap() == "both\none\ntwo\nthree"
    });
    key(cx, "cmd-z");
    wait_for!(has("renamed.cells", &["one", "two", "three"]));
    wait_for!(has("other.cells", &["other"]));
    settle(cx).await;

    // A file that is replaced shows what it has now.
    show(cx, "other.cells");
    // Undo has taken back all that the file doesn't have.
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    run(cx, "fill");
    confirm!();
    wait_for!(said("fill true", 1));
    wait_for!(has("other.cells", &["filled", "again"]));
    draw(cx, "notebook-moves-filled");
    // The tab goes with its file.
    run(cx, "delete");
    confirm!();
    wait_for!(said("delete true", 1));
    let other = path("other.cells");
    wait_for!(|app: &Workbench, _: &App| !other.exists() && app.notebook_index(&other).is_none());
    settle(cx).await;

    // Explorer has the steps of whole folders, and of all files and cells that
    // change along with them.
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.enableTrash", json!(true), cx)
            .unwrap();
    });
    let steps = |undo: &'static [&'static str]| {
        move |app: &Workbench, _: &App| {
            !app.explorer.busy() && app.explorer.steps()[0] == undo.to_vec()
        }
    };
    let made = steps(&[
        "Rename plan.cells to renamed.cells",
        "Create box",
        "Workspace Edit",
        "Move user.txt",
    ]);
    let boxed = path("box/user.txt");
    let plain = ["renamed.cells", "user.txt"];
    run(cx, "folder");
    wait_for!(said("folder true", 1));
    wait_for!(has("renamed.cells", &["boxed", "one", "two", "three"]));
    wait_for!(made);
    assert!(boxed.exists() && names() == ["box", "renamed.cells"]);
    view.downgrade()
        .update_in(cx, |app, w, cx| w.focus(&app.explorer.focus, cx))
        .unwrap();
    draw(cx, "notebook-moves-folder");
    expect(cx, "Would you like to undo “Workspace Edit”?", "Yes");
    key(cx, "cmd-z");
    wait_for!(steps(&["Rename plan.cells to renamed.cells"]));
    assert_eq!(names(), plain);
    wait_for!(has("renamed.cells", &["one", "two", "three"]));
    settle(cx).await;
    key(cx, "cmd-shift-z");
    wait_for!(made);
    assert!(boxed.exists());
    wait_for!(has("renamed.cells", &["boxed", "one", "two", "three"]));
    // The notebook has the same step.
    show(cx, "renamed.cells");
    expect(cx, "Would you like to undo “Workspace Edit”?", "Yes");
    key(cx, "cmd-z");
    wait_for!(steps(&["Rename plan.cells to renamed.cells"]));
    assert_eq!(names(), plain);
    wait_for!(has("renamed.cells", &["one", "two", "three"]));
    settle(cx).await;

    // A notebook in the file system of an extension goes along with its file.
    let provided = |uri: &'static str, title: &'static str, dirty: bool| {
        move |app: &Workbench, _: &App| match &app.tabs[app.active] {
            Tab::Notebook(book) => {
                book.untitled_uri.as_deref() == Some(uri)
                    && book.title == title
                    && book.dirty == dirty
            }
            _ => false,
        }
    };
    run(cx, "far");
    wait_for!(provided("mem:/far.cells", "far.cells", false));
    draw(cx, "");
    run(cx, "near");
    wait_for!(said("near true", 1));
    wait_for!(provided("mem:/near.cells", "near.cells", false));
    draw(cx, "notebook-moves-near");
    view.read_with(cx, |app, _| {
        let wrong = app.output.iter().find(|line| line.contains("Error: "));
        assert!(wrong.is_none(), "{wrong:?}");
    });
    println!(
        "Verified open notebooks whose files are renamed, replaced and deleted, and one undo for cells, texts and files of an edit."
    );
}
