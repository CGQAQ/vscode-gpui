//! The changes of several files in one tab: what is read, the headers, the
//! way through the changes, edits from elsewhere, and lists of extensions.
use super::*;
use crate::workbench::diff::many::{
    Entry, Opening, Page, VARIANT, commands as ids,
    probe::{Sight, Spot},
};
use gpui::{
    AsyncApp, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent,
    point,
};

const MANY: usize = 3000;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("multi-diff")
}

fn code(changes: &[usize]) -> String {
    let line = |n: usize| {
        let value = if changes.contains(&n) { n * 100 } else { n };
        format!("    let value{n} = input.get({value});\n")
    };
    (0..80).map(line).collect()
}

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("multi-diff-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"changes","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "enabledApiProposals":["scmMultiDiffEditor"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, EventEmitter, scm, TabInputTextMultiDiff, Uri, window, workspace } = require('vscode');
const [before, after] = ['was', 'mem'].map(scheme => name => Uri.parse(scheme + ':/src/' + name));
const provide = scheme => workspace.registerTextDocumentContentProvider(scheme, { provideTextDocumentContent({ path }) {
  if (path.includes('broken')) throw new Error('The server is asleep.');
  return scheme === 'was' ? 'one\ntwo\n' : 'one\ntwo and a half\nthree\n';
} });
const changed = new EventEmitter();
let edition = 'one\n';
const live = Uri.parse('live:/src/live.ts');
const root = workspace.workspaceFolders[0].uri;
const control = scm.createSourceControl('fixture', 'Fixture', root);
const group = control.createResourceGroup('pending', 'Pending', { multiDiffEditorEnableViewChanges: true });
const state = (name, original, modified) => ({ resourceUri: Uri.joinPath(root, name),
  multiDiffEditorOriginalUri: original, multiFileDiffEditorModifiedUri: modified,
  command: { command: 'vscode.open', title: 'Open', arguments: [Uri.joinPath(root, name)] } });
const states = [state('api.ts', before('api.ts'), after('api.ts')), state('live.ts', before('live.ts'), live)];
group.resourceStates = states;
const lists = () => window.tabGroups.all.flatMap(group => group.tabs)
  .filter(tab => tab.isActive && tab.input instanceof TabInputTextMultiDiff)
  .map(tab => tab.input.textDiffs.map(({ original, modified }) => original + ' ' + modified).join(', '));
exports.activate = context => context.subscriptions.push(provide('was'), provide('mem'), control,
  workspace.registerTextDocumentContentProvider('live', { onDidChange: changed.event, provideTextDocumentContent: () => edition }),
  commands.registerCommand('changes.edit', () => { edition = 'zero\none\n2\n'; changed.fire(live); }),
  commands.registerCommand('changes.fewer', () => { group.resourceStates = states.slice(1); }),
  commands.registerCommand('changes.tab', () => window.showInformationMessage('The tab has ' + lists())),
  commands.registerCommand('changes.show', () => commands.executeCommand('vscode.changes', 'From an Extension', [
    [after('api.ts'), before('api.ts'), after('api.ts')],
    [after('added.ts'), undefined, after('added.ts')],
    [after('broken.ts'), before('broken.ts'), after('broken.ts')],
  ])),
  commands.registerCommand('changes.reveal', () => commands.executeCommand('_workbench.openMultiDiffEditor', {
    title: 'At a Line', multiDiffSourceUri: Uri.parse('mem-list:/one'),
    resources: ['first', 'second'].map(name => ({ originalUri: before(name), modifiedUri: after(name) })),
    reveal: { modifiedUri: after('second'), range: { startLineNumber: 3, startColumn: 1, endLineNumber: 3, endColumn: 1 } },
  })));
",
    )
    .unwrap();
    let base = folder(root);
    let write = |name: &str, text: &str| {
        let path = base.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    // The numbers are the order in the tab.
    write("1/old/first.rs", &code(&[]));
    write("1/new/first.rs", &code(&[4, 5, 60]));
    write("2/old/docs/notes.md", "# Notes\n\nOne\n");
    write("2/new/docs/notes.md", "# Notes\n\nTwo\n\nThree\n");
    write("3/new/added.txt", "A new file\n");
    write("4/old/gone.txt", "Not needed\nany more\n");
    write("5/old/before.txt", "The same\n");
    write("5/new/after.txt", "The same\n");
    write("6/old/spaces.txt", "one\ntwo\n");
    write("6/new/spaces.txt", "one\n  two\n");
    write("7/old/data.bin", "\x01\0\x02");
    write("7/new/data.bin", "\x01\0\x03");
    for index in 0..MANY {
        write(&format!("many/{index:04}.txt"), &format!("{index}\n"));
    }
    let mut launch = Launch::from_args([base.into_os_string()]).unwrap();
    launch.extensions = vec![extension];
    launch
}

fn page(app: &Workbench) -> &Page {
    app.active_multi_diff().expect("a list of changes")
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |at: usize, old: &str, new: &str| {
        let side = |folder: &str, name: &str| {
            (!name.is_empty()).then(|| uri(&format!("{at}/{folder}/{name}")))
        };
        Entry {
            original: side("old", old),
            modified: side("new", new),
            open: None,
        }
    };
    let files = vec![
        entry(1, "first.rs", "first.rs"),
        entry(2, "docs/notes.md", "docs/notes.md"),
        entry(3, "", "added.txt"),
        entry(4, "gone.txt", ""),
        entry(5, "before.txt", "after.txt"),
        entry(6, "spaces.txt", "spaces.txt"),
        entry(7, "data.bin", "data.bin"),
    ];
    // Each frame can bring other files into sight, which are read then.
    macro_rules! settle {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            view.read_with(cx, |app, cx| {
                let sight = app.active_multi_diff().map(Page::sight);
                assert!(
                    ($condition)(app, cx),
                    "{}: {sight:#?}",
                    stringify!($condition)
                );
            });
            draw(cx, "");
        }};
        () => {
            settle!(|app: &Workbench, _: &App| {
                app.active_multi_diff().is_some_and(|page| !page.busy())
            })
        };
    }
    let show = |cx: &mut AsyncApp, label: &str, files: &[Entry]| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let opening = Opening {
                    label: label.into(),
                    address: Some(format!("test:{label}")),
                    files: files.to_vec(),
                    ..Default::default()
                };
                app.show_multi_diff(opening, Default::default(), w, cx);
            })
            .unwrap();
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let sight = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).sight());
    let find = |cx: &mut AsyncApp, name: &str| -> Sight {
        let sight = sight(cx);
        let found = sight.iter().find(|file| file.name == name).cloned();
        found.unwrap_or_else(|| panic!("{name} is not in {sight:#?}"))
    };
    let cursor = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| page(app).cursor())
            .map(|(name, change)| format!("{name} {change}"))
            .unwrap_or_default()
    };
    let press = |cx: &mut AsyncApp, name: &str, spot: Spot, count: usize| {
        draw(cx, "");
        let place = view.read_with(cx, |app, _| {
            page(app).spot(name, spot, app.multi_diff_look())
        });
        let (x, y) = place.expect("in sight");
        click(cx, x, y, count);
        draw(cx, "");
    };
    let wheel = |cx: &mut AsyncApp, lines: f32| {
        let position = view.read_with(cx, |app, _| page(app).middle());
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let event = ScrollEvent {
                        position,
                        delta: ScrollDelta::Pixels(point(px(0.), px(-20. * lines))),
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::Scroll(event), cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };

    // The first change is chosen, and only what is in sight was read.
    run(cx, "sidebar");
    show(cx, "Review", &files);
    // The changes get the place of the list of files.
    run(cx, diff::many::contents::TOGGLE);
    settle!();
    view.downgrade()
        .update_in(cx, |app, w, _| {
            assert_eq!(app.tabs[app.active].title(), "Review (7 files)");
            assert!(page(app).focus.is_focused(w));
            assert_eq!(page(app).split(), Some(true));
        })
        .unwrap();
    assert_eq!(cursor(cx), "first.rs 0");
    let first = find(cx, "first.rs");
    assert_eq!((first.changes, first.kind.as_str()), (Some(2), "Renamed"));
    draw(cx, "multi-diff-cards");

    // The keys go through the changes of all files and begin again.
    for wanted in ["first.rs 1", "notes.md 0", "added.txt 0", "gone.txt 0"] {
        key(cx, "alt-f5");
        settle!();
        assert_eq!(cursor(cx), wanted);
    }
    draw(cx, "multi-diff-next");
    key(cx, "alt-shift-f5");
    settle!();
    assert_eq!(cursor(cx), "added.txt 0");
    key(cx, "ctrl-end");
    settle!();
    assert!(find(cx, "data.bin").binary);
    assert_eq!(find(cx, "after.txt").kind, "Renamed");
    assert_eq!(find(cx, "after.txt").changes, Some(0));
    draw(cx, "multi-diff-end");
    key(cx, "ctrl-home");
    settle!();

    // The header of the first file stays while its lines scroll.
    wheel(cx, 8.);
    settle!();
    assert!(find(cx, "first.rs").top < -100.);
    draw(cx, "multi-diff-sticky");
    press(cx, "first.rs", Spot::Fold, 1);
    let first = find(cx, "first.rs");
    assert!(first.collapsed && first.top == 0.);
    settle!();
    press(cx, "first.rs", Spot::Header, 1);
    settle!();
    assert!(!find(cx, "first.rs").collapsed);
    key(cx, "enter");
    assert!(find(cx, "first.rs").collapsed);
    run(cx, ids::COLLAPSE_ALL);
    settle!();
    let closed = sight(cx);
    assert_eq!(closed.len(), 7);
    assert!(closed.iter().all(|file| file.collapsed));
    draw(cx, "multi-diff-collapsed");
    view.read_with(cx, |app, cx| {
        let offers = |id: &'static str| app.palette_title(id, "x", cx).is_some();
        assert!(offers(ids::EXPAND_ALL) && !offers(ids::COLLAPSE_ALL));
        assert!(offers(ids::NEXT) && !offers(ids::OPEN));
    });
    run(cx, ids::EXPAND_ALL);
    settle!();
    assert!(!find(cx, "first.rs").collapsed);

    // The button in the header opens the file at the cursor, and the name
    // opens it, too. A double click only selects a word.
    let caret = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc)?;
        Some((doc.title.to_string(), doc.selection.1.line))
    };
    press(cx, "first.rs", Spot::Row(5), 2);
    settle!();
    view.read_with(cx, |app, _| assert!(app.active_multi_diff().is_some()));
    press(cx, "first.rs", Spot::Open, 1);
    settle!(|app: &Workbench, _: &App| caret(app) == Some(("first.rs".into(), 5)));
    show(cx, "Review", &files);
    settle!();
    press(cx, "notes.md", Spot::Name, 1);
    settle!(|app: &Workbench, _: &App| caret(app).is_some_and(|(name, _)| name == "notes.md"));
    show(cx, "Review", &files);
    settle!();
    press(cx, "first.rs", Spot::Row(4), 1);
    press(cx, "first.rs", Spot::Open, 1);
    settle!(|app: &Workbench, _: &App| caret(app) == Some(("first.rs".into(), 4)));

    // The list follows edits in an editor, and Save saves them.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            let text = code(&[4, 5, 30, 60]);
            editor.update(cx, |editor, cx| editor.set_value(text, w, cx));
            app.changed(app.active, w, cx);
        })
        .unwrap();
    show(cx, "Review", &files);
    settle!(|app: &Workbench, _: &App| page(app).sight()[0].changes == Some(3));
    assert_eq!(
        fs::read_to_string(base.join("1/new/first.rs")).unwrap(),
        code(&[4, 5, 60])
    );
    run(cx, "save");
    settle!(|_: &Workbench, _: &App| {
        fs::read_to_string(base.join("1/new/first.rs"))
            .is_ok_and(|text| text == code(&[4, 5, 30, 60]))
    });
    // It follows other programs too.
    fs::write(base.join("2/new/docs/notes.md"), "# Notes\n\nOne\n").unwrap();
    settle!(|app: &Workbench, _: &App| {
        let sight = page(app).sight();
        let mut notes = sight.iter().filter(|file| file.name == "notes.md");
        notes.next().is_some_and(|file| file.changes == Some(0))
    });
    // An arrow takes a change back in the file.
    press(cx, "first.rs", Spot::Revert(0), 1);
    settle!(|app: &Workbench, _: &App| page(app).sight()[0].changes == Some(2));
    view.read_with(cx, |app, _| {
        let doc = app.index(&base.join("1/new/first.rs")).unwrap();
        assert!(app.tabs[doc].dirty());
        assert_eq!(app.tabs[doc].doc().unwrap().text.as_ref(), code(&[30, 60]));
    });

    // The settings of comparisons and the other look.
    set(cx, "diffEditor.renderSideBySide", json!(false));
    settle!();
    assert_eq!(view.read_with(cx, |app, _| page(app).split()), Some(false));
    draw(cx, "multi-diff-inline");
    set(cx, "diffEditor.renderSideBySide", json!(true));
    set(cx, VARIANT, json!("noCards"));
    settle!();
    draw(cx, "multi-diff-plain");
    key(cx, "ctrl-end");
    settle!();
    draw(cx, "multi-diff-plain-end");
    set(cx, VARIANT, json!("cards"));

    // The tab comes back after it was closed, and after a restart.
    run(cx, "close");
    view.read_with(cx, |app, _| assert!(app.active_multi_diff().is_none()));
    run(cx, "reopenClosed");
    settle!();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.restart_editors(w, cx))
        .unwrap();
    settle!();
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].title(), "Review (7 files)");
    });
    // A list without a file keeps the state of the others.
    run(cx, ids::COLLAPSE_ALL);
    show(cx, "Review", &files[1..]);
    settle!();
    let left = sight(cx);
    assert_eq!(left.len(), 6);
    assert!(left.iter().all(|file| file.collapsed));

    // Thousands of files are only names until they come into sight.
    let mut large = vec![entry(1, "first.rs", "first.rs")];
    large.extend((0..MANY).map(|index| Entry {
        original: Some(uri("4/old/gone.txt")),
        modified: Some(uri(&format!("many/{index:04}.txt"))),
        open: None,
    }));
    show(cx, "Large", &large);
    settle!();
    assert!(view.read_with(cx, |app, _| page(app).read()) < 20);
    key(cx, "ctrl-end");
    settle!();
    let last = sight(cx).pop().unwrap();
    assert_eq!((last.name.as_str(), last.changes), ("2999.txt", Some(1)));
    let start = std::time::Instant::now();
    for _ in 0..20 {
        wheel(cx, -10.);
    }
    println!("20 frames of {MANY} files took {:?}.", start.elapsed());
    settle!();
    assert!(view.read_with(cx, |app, _| page(app).read()) < 200);
    draw(cx, "multi-diff-large");

    // An extension shows its own texts. A side can be missing or broken.
    view.read_with(cx, |app, _| app.execute("changes.show"));
    settle!(|app: &Workbench, _: &App| {
        app.tabs
            .get(app.active)
            .is_some_and(|tab| tab.title() == "From an Extension (3 files)")
    });
    settle!();
    let own = sight(cx);
    assert_eq!(
        (own[1].changes, own[1].kind.as_str()),
        (Some(1), "Modified")
    );
    assert_eq!((own[0].changes, own[0].kind.as_str()), (Some(1), "Added"));
    assert!(
        own[2]
            .trouble
            .as_ref()
            .is_some_and(|why| why.contains("asleep"))
    );
    draw(cx, "multi-diff-extension");
    for _ in 0..2 {
        view.read_with(cx, |app, _| app.execute("changes.reveal"));
        settle!(|app: &Workbench, _: &App| {
            app.tabs
                .get(app.active)
                .is_some_and(|tab| tab.title() == "At a Line (2 files)")
        });
        settle!();
        assert_eq!(cursor(cx), "second 0");
    }
    // The same source stays in one tab.
    view.read_with(cx, |app, _| {
        let lists = app.tabs.iter().filter(|tab| matches!(tab, Tab::Changes(_)));
        assert_eq!(lists.count(), 4);
    });

    // A group of an extension, from the middle button on its second file.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let id = *app.scm.entries.keys().next().unwrap();
            app.select_provider(Some(id), cx);
            app.command(&Cmd("scm"), w, cx);
        })
        .unwrap();
    settle!(|app: &Workbench, _: &App| app.changes.rows.len() == 3);
    let row = view.read_with(cx, |app, _| {
        let area = app.changes.scroll.0.borrow().base_handle.bounds();
        point(area.left() + px(90.), area.top() + px(22. * 2.5))
    });
    let button = MouseButton::Middle;
    for event in [
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: row,
            click_count: 1,
            ..Default::default()
        }),
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: row,
            click_count: 1,
            ..Default::default()
        }),
    ] {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
    }
    let named = |app: &Workbench, name: &str| {
        let tab = app.tabs.get(app.active);
        tab.is_some_and(|tab| tab.title() == name)
    };
    settle!(|app: &Workbench, _: &App| named(app, "Fixture: Pending (2 files)"));
    settle!();
    assert!(cursor(cx).starts_with("live.ts"));
    let counts = |app: &Workbench| -> Vec<_> {
        let sight = page(app).sight().into_iter();
        sight.map(|file| (file.name, file.changes)).collect()
    };
    let both = [("api.ts", 1), ("live.ts", 1)].map(|(name, n)| (name.to_owned(), Some(n)));
    view.read_with(cx, |app, _| assert_eq!(counts(app), both));
    draw(cx, "multi-diff-group");
    // What the extension hears of the tab.
    view.read_with(cx, |app, _| app.execute("changes.tab"));
    let heard = "The tab has was:/src/api.ts mem:/src/api.ts, was:/src/live.ts live:/src/live.ts";
    settle!(|app: &Workbench, _: &App| app.output.iter().any(|line| line.contains(heard)));
    // Its document changes, then its group does.
    view.read_with(cx, |app, _| app.execute("changes.edit"));
    settle!(|app: &Workbench, _: &App| counts(app)[1].1 == Some(2));
    view.read_with(cx, |app, _| app.execute("changes.fewer"));
    settle!(|app: &Workbench, _: &App| named(app, "Fixture: Pending (1 file)"));
    settle!();
    view.read_with(cx, |app, _| {
        assert_eq!(counts(app), [("live.ts".to_owned(), Some(2))])
    });
    println!(
        "Verified the changes of several files in one tab: reading what is in sight, headers, keys, edits from elsewhere, saving, the settings, thousands of files, its return, and lists and groups of extensions."
    );
}
