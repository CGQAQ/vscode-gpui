//! One change in several files, taken back and made again in all of them, in
//! one of them, or not at all.
use super::*;
use gpui::AsyncApp;

const MANY: usize = 45;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("one-undo");
    let extension = root.with_file_name("one-undo-extension");
    for folder in [&base, &extension] {
        fs::create_dir_all(folder).unwrap();
    }
    for name in ["one.txt", "two.txt", "three.txt"] {
        fs::write(base.join(name), text_of(name, "word")).unwrap();
    }
    // More than Replace All changes at a time.
    for name in 0..MANY {
        fs::write(base.join(format!("many-{name}.md")), "batch\n").unwrap();
    }
    fs::write(
        extension.join("package.json"),
        r#"{"name":"one-undo","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const v = require('vscode');
exports.activate = context => context.subscriptions.push(
  v.languages.registerRenameProvider('*', {
    async provideRenameEdits(document, position, name) {
      const word = document.getText(document.getWordRangeAtPosition(position));
      const edit = new v.WorkspaceEdit();
      for (const file of ['one.txt', 'two.txt', 'three.txt']) {
        const uri = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, file);
        const open = v.workspace.textDocuments.find(d => d.uri.path === uri.path);
        const text = open ? open.getText() : Buffer.from(await v.workspace.fs.readFile(uri)).toString();
        const at = text.split('\n')[0].indexOf(word);
        if (at >= 0) edit.replace(uri, new v.Range(0, at, 0, at + word.length), name);
      }
      return edit;
    },
  }));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("two.txt").into(), base.join("one.txt").into()],
        extensions: vec![extension],
    }
}

fn text_of(name: &str, word: &str) -> String {
    format!("{word} in {name}\nlast\n")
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
    let base = root.with_file_name("one-undo");
    let names = ["one.txt", "two.txt", "three.txt"];
    let path = |name: &str| base.join(name);
    let on_disk = |word: &str| {
        let mut files = names.iter();
        files.all(|name| fs::read_to_string(path(name)).unwrap() == text_of(name, word))
    };
    // The first words of the open files, and whether they have changes.
    let open = |app: &Workbench| {
        let words = names.map(|name| {
            let doc = app.tabs[app.index(&path(name))?].doc()?;
            let word = doc.text.split(' ').next()?.to_owned();
            Some((word, doc.dirty()))
        });
        words.map(|word| word.unwrap_or(("closed".into(), false)))
    };
    let is = |app: &Workbench, words: [(&str, bool); 3]| {
        open(app) == words.map(|(word, dirty)| (word.to_owned(), dirty))
    };
    let show = |cx: &mut AsyncApp, name: &str| {
        let path = path(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let at = Pos {
                    line: 0,
                    character: 1,
                };
                assert!(app.open_file(&path, Some(at), w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let expect = |cx: &mut AsyncApp, title: &str, button: &str| {
        let question = format!("Would you like to undo '{title}' across all files?");
        cx.update(|cx| answers::expect(cx, &question, button));
    };
    let settle = async |cx: &mut AsyncApp| {
        let timer = cx.background_executor().timer(Duration::from_millis(300));
        timer.await;
        draw(cx, "");
        assert!(cx.update(|cx| answers::done(cx)));
    };
    macro_rules! rename {
        ($letters:expr, $word:expr) => {
            show(cx, "one.txt");
            key(cx, "f2");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
            for letter in $letters {
                key(cx, letter);
            }
            key(cx, "enter");
            wait_for!(|_: &Workbench, _: &App| on_disk($word));
            wait_for!(|app: &Workbench, _: &App| app.tabs.iter().all(|tab| !tab.dirty()));
        };
    }

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.one-undo"));
    let timer = cx.background_executor().timer(Duration::from_millis(500));
    timer.await;
    rename!(["n", "e", "x", "t"], "next");
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 2);

    // Cancel changes nothing. The first button changes every file, also the
    // one that is closed, which then has a tab.
    let title = "Renaming word to next";
    expect(cx, title, "Cancel");
    key(cx, "cmd-z");
    settle(cx).await;
    view.read_with(cx, |app, _| {
        assert!(is(
            app,
            [("next", false), ("next", false), ("closed", false)]
        ));
    });
    expect(cx, title, "Undo in 3 Files");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| is(app, [("word", true), ("word", true), ("word", true)]));
    settle(cx).await;
    draw(cx, "undone-in-all-files");
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(&*path("one.txt")));
        assert_eq!(app.tabs.len(), 3);
        for name in names {
            let ix = app.index(&path(name)).unwrap();
            assert_eq!(*app.tabs[ix].doc().unwrap().text, *text_of(name, "word"));
        }
    });
    assert!(on_disk("next"));

    // Redo does not ask. It is the same step from another of the files.
    show(cx, "two.txt");
    key(cx, "cmd-shift-z");
    wait_for!(|app: &Workbench, _: &App| {
        is(app, [("next", false), ("next", false), ("next", false)])
    });
    settle(cx).await;

    // This file alone, and from then on each file for itself.
    expect(cx, title, "Undo this File");
    key(cx, "cmd-z");
    let alone = [("next", false), ("word", true), ("next", false)];
    wait_for!(|app: &Workbench, _: &App| is(app, alone));
    settle(cx).await;
    key(cx, "cmd-shift-z");
    wait_for!(|app: &Workbench, _: &App| !is(app, alone));
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| is(app, alone));
    key(cx, "cmd-shift-z");
    settle(cx).await;

    // A later change in another file is in the way, and nothing is asked.
    rename!(["l", "a", "s", "t"], "last");
    show(cx, "two.txt");
    key(cx, "x");
    show(cx, "one.txt");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| open(app)[0].0 == "next");
    settle(cx).await;
    let warning = |app: &Workbench| app.toast.clone().unwrap_or_default().1;
    view.read_with(cx, |app, _| {
        assert_eq!(open(app)[2].0, "last");
        let file = path("two.txt").display().to_string();
        assert_eq!(
            warning(app),
            format!(
                "Could not undo 'Renaming next to last' across all files because changes were \
                 made to {file}"
            )
        );
    });
    draw(cx, "undone-in-one-file");

    // Taking that change back first makes it one step again.
    key(cx, "cmd-shift-z");
    show(cx, "two.txt");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| open(app)[1].0 == "last");
    rename!(["m", "o", "r", "e"], "more");
    show(cx, "two.txt");
    key(cx, "x");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| is(
        app,
        [("more", false), ("more", false), ("more", false)]
    ));
    let title = "Renaming last to more";
    expect(cx, title, "Undo in 3 Files");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| is(app, [("last", true), ("last", true), ("last", true)]));
    settle(cx).await;
    key(cx, "cmd-shift-z");
    wait_for!(|app: &Workbench, _: &App| is(
        app,
        [("more", false), ("more", false), ("more", false)]
    ));
    settle(cx).await;

    // A closed file that something else changed stays as it is.
    let third = path("three.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.index(&third).unwrap();
            app.active = app.discard_tab(ix, w, cx);
            app.sync_tabs();
        })
        .unwrap();
    fs::write(&third, "changed\n").unwrap();
    show(cx, "one.txt");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| {
        is(app, [("last", true), ("more", false), ("closed", false)])
    });
    settle(cx).await;
    view.read_with(cx, |app, _| {
        assert_eq!(
            warning(app),
            format!(
                "Could not undo '{title}' across all files. The following files have been closed \
                 and modified on disk: {}.",
                third.display()
            )
        );
    });
    assert_eq!(fs::read_to_string(&third).unwrap(), "changed\n");
    // Replace All in many files is one step too, also for a file that two
    // groups show.
    let many = |word: &str| {
        (0..MANY).all(|name| {
            let path = base.join(format!("many-{name}.md"));
            fs::read_to_string(path).unwrap() == format!("{word}\n")
        })
    };
    show(cx, "many-7.md");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("split"), w, cx))
        .unwrap();
    draw(cx, "");
    key(cx, "cmd-shift-h");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            for (input, value) in [
                (&app.search.query, "batch"),
                (&app.search.replacement, "group"),
                (&app.search.include, "*.md"),
            ] {
                input.update(cx, |input, cx| input.set_value(value, w, cx));
            }
            app.run_search(cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !app.search.searching && app.search.matches.len() == MANY);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.apply_replacements(app.search.matches.clone(), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !app.search.applying && many("group"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(cx, "");
    expect(cx, "Workspace Edit", &format!("Undo in {MANY} Files"));
    key(cx, "cmd-z");
    let undone = |app: &Workbench, _: &App| {
        let docs = app.tabs.iter().filter_map(Tab::doc);
        docs.filter(|doc| doc.dirty() && *doc.text == *"batch\n")
            .count()
            == MANY
    };
    wait_for!(undone);
    settle(cx).await;
    draw(cx, "undone-in-many-files");
    key(cx, "cmd-shift-z");
    wait_for!(|app: &Workbench, _: &App| app.tabs.iter().filter(|tab| tab.dirty()).count() <= 2);
    settle(cx).await;
    println!(
        "Verified one undo and redo for a change in several files, in open, hidden and closed files, with each answer and with files that changed since."
    );
}
