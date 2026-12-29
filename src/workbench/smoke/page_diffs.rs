//! Two editors of an extension side by side: changes of a repository, files
//! and versions of an extension. Then what languages say in a list of changes,
//! and the columns that the keyboard selects there.
use super::{editor_windows_probe::picture as paint, gallery::manage, *};
use crate::workbench::{diff::many::probe::Spot, groups::MAIN};
use gpui::{AnyWindowHandle, AsyncApp};
use gpui_kit::component::input::Undo;
use serde_json::{Value, json};
use source_control::git_fixture::run as git;

const NOTES: [&str; 2] = [
    "let one\nuse one\n\nlong words\nab\nthe end\n",
    "let two\nuse two\n\nlong word\nab\nlet other\n",
];

/// What a page of the extension shows.
const SHOWN: &str = "(() => { const squares = document.querySelectorAll('main > div').length;
    return document.querySelector('p')?.textContent + ' #' + squares + (window.kept ?? ''); })()";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("page-diffs")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    let save = |name: &str, contents: &[u8]| fs::write(base.join(name), contents).unwrap();
    save("a.sheet", b"one");
    save("b.grid", &[0, 1, 2]);
    save("c.broken", b"one");
    save("gone.sheet", b"gone");
    save("plan.notes", NOTES[0].as_bytes());
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "first"]);
    save("a.sheet", b"one two");
    save("b.grid", &[0, 1, 2, 9, 7]);
    save("c.broken", b"two");
    save("plan.notes", NOTES[1].as_bytes());
    save("new.sheet", b"new");
    fs::remove_file(base.join("gone.sheet")).unwrap();
    let mut launch = Launch::from_args([base.into_os_string()]).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test");
    launch.extensions = vec![here.join("sheets-fixture"), here.join("texts-fixture")];
    launch
}

/// The page of a side, and where it is among the tabs.
fn page(app: &Workbench, side: usize) -> Option<(usize, &WebPane)> {
    let outer = app.groups.outer(app.active);
    app.tabs.get(outer)?.pages()?;
    let ix = app.pages_in(outer)[side]?;
    Some((ix, app.tabs[ix].pane()?))
}

fn notes(app: &Workbench) -> Option<&diff::DiffEditor> {
    app.active_multi_diff()?.text_of("plan.notes")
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
    let windows = |cx: &mut AsyncApp| -> Vec<AnyWindowHandle> {
        view.read_with(cx, |app, _| {
            let windows = app.auxiliary_windows().into_iter();
            windows.filter_map(|found| found.window).collect()
        })
    };
    let draw = |cx: &mut AsyncApp, name: &str| {
        draw(cx, name);
        for window in windows(cx) {
            paint(cx, window, "");
        }
    };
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
    // Wait until a page shows this text and as many squares.
    macro_rules! shows {
        ($side:expr, $wanted:expr) => {{
            let mut found = String::new();
            for _ in 0..375 {
                let (tell, told) = async_channel::bounded(1);
                let asks = view.read_with(cx, |app, _| {
                    page(app, $side).is_some_and(|(_, pane)| {
                        let tell = move |found| {
                            let _ = tell.try_send(found);
                        };
                        pane.panel.probe(SHOWN, tell).is_ok()
                    })
                });
                if asks {
                    let answer = told.recv().await.unwrap_or_default();
                    found = serde_json::from_str(&answer).unwrap_or_default();
                }
                if found == $wanted {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
                draw(cx, "");
            }
            assert_eq!(found, $wanted);
        }};
    }
    let picture = async |cx: &mut AsyncApp, side: usize, name: &str| {
        #[cfg(drawn_pages)]
        {
            let (tell, told) = async_channel::bounded(1);
            let path = format!("target/smoke/{name}-page.png");
            view.read_with(cx, |app, _| {
                let (_, pane) = page(app, side).unwrap();
                let done = move || {
                    let _ = tell.try_send(());
                };
                pane.panel.picture(Path::new(&path), done).unwrap();
            });
            told.recv().await.unwrap();
        }
        let _ = (side, name, cx);
    };
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let compare = |cx: &mut AsyncApp, name: &str| {
        update(cx, &|app, w, cx| {
            let path = base.join(name);
            let change = app.git.changes.iter().find(|change| change.path == path);
            let change = change.unwrap().clone();
            app.compare_change(change, false, w, cx);
        });
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        update(cx, &|app, _, cx| {
            app.write_preference(false, name, value.clone(), cx)
                .unwrap();
            app.apply_settings(cx);
        });
    };
    let tell = |cx: &mut AsyncApp, id: &str, args: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":id,"args":args}));
        });
    };
    let title = |app: &Workbench| {
        let tab = app.front_tab().filter(|tab| tab.pages().is_some());
        tab.map_or_else(String::new, |tab| tab.title().to_string())
    };
    let sides = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| [0, 1].map(|side| page(app, side).is_some()))
    };
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 6);
    wait_for!(|app: &Workbench, _: &App| {
        ["test.sheets", "fixture.texts"]
            .iter()
            .all(|id| app.is_loaded(id))
    });

    // The version of Git is on the left, the file on the right.
    compare(cx, "a.sheet");
    shows!(0, "git one #3");
    shows!(1, "file one two #7");
    view.read_with(cx, |app, _| {
        assert_eq!(title(app), "a.sheet (Working Tree)");
        assert_eq!(page(app, 1).unwrap().0, app.active);
    });
    draw(cx, "page-diffs-texts");
    picture(cx, 0, "page-diffs-old").await;
    picture(cx, 1, "page-diffs-new").await;

    // The file has unsaved changes and is saved, wherever the keyboard is.
    tell(cx, "sheets.add", json!([]));
    shows!(1, "file one two+ #8");
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
    draw(cx, "page-diffs-unsaved");
    update(cx, &|app, w, cx| {
        let left = page(app, 0).unwrap().0;
        app.activate(left, w, cx);
    });
    view.read_with(cx, |app, _| {
        assert_eq!(page(app, 0).unwrap().0, app.active);
        assert_eq!(title(app), "a.sheet (Working Tree)");
    });
    run(cx, "save");
    let saved = || fs::read(base.join("a.sheet")).unwrap() == b"one two+";
    wait_for!(|app: &Workbench, _: &App| {
        saved() && page(app, 1).is_some_and(|(ix, _)| !app.tabs[ix].dirty())
    });
    // The same comparison stays in its tab.
    let count = view.read_with(cx, |app, _| app.tabs.len());
    compare(cx, "a.sheet");
    shows!(0, "git one #3");
    shows!(1, "file one two+ #8");
    assert_eq!(view.read_with(cx, |app, _| app.tabs.len()), count);

    // Both pages go to another window with what is in them, and are saved
    // there.
    macro_rules! wait_windows {
        ($count:expr) => {
            wait_for!(|app: &Workbench, _: &App| {
                let windows = app.auxiliary_windows();
                windows.len() == $count && windows.iter().all(|found| found.window.is_some())
            })
        };
    }
    let there = |cx: &mut AsyncApp, id: &'static str| {
        let window = windows(cx).remove(0);
        window
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    macro_rules! seen_in {
        ($main:expr) => {
            wait_for!(|app: &Workbench, _: &App| {
                [0, 1].iter().all(|&side| {
                    page(app, side).is_some_and(|(ix, pane)| {
                        pane.panel.visible() && (app.window_of_tab(ix) == MAIN) == $main
                    })
                })
            })
        };
    }
    let keep = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            for side in [0, 1] {
                let (_, pane) = page(app, side).unwrap();
                pane.panel
                    .probe("window.kept = ' and more'", |_| {})
                    .unwrap();
            }
        });
    };
    keep(cx);
    run(cx, auxiliary::MOVE);
    wait_windows!(1);
    seen_in!(false);
    shows!(0, "git one #3 and more");
    shows!(1, "file one two+ #8 and more");
    let window = windows(cx).remove(0);
    paint(cx, window, "page-diffs-window");
    picture(cx, 0, "page-diffs-window-old").await;
    picture(cx, 1, "page-diffs-window-new").await;
    for (side, wanted) in [(0, "one two++"), (1, "one two+++")] {
        update(cx, &|app, w, cx| {
            let ix = page(app, side).unwrap().0;
            app.activate(ix, w, cx);
        });
        tell(cx, "sheets.add", json!([]));
        wait_for!(|app: &Workbench, _: &App| app.tabs[page(app, 1).unwrap().0].dirty());
        there(cx, "save");
        let saved = || fs::read(base.join("a.sheet")).unwrap() == wanted.as_bytes();
        wait_for!(|app: &Workbench, _: &App| {
            saved() && page(app, 1).is_some_and(|(ix, _)| !app.tabs[ix].dirty())
        });
    }
    shows!(1, "file one two+++ #10 and more");
    // There is no copy of one side. The comparison comes back whole.
    there(cx, auxiliary::COPY);
    assert_eq!(view.read_with(cx, |app, _| app.tabs.len()), count);
    there(cx, auxiliary::RETURN);
    wait_windows!(0);
    seen_in!(true);
    shows!(0, "git one #3 and more");
    shows!(1, "file one two+++ #10 and more");
    run(cx, auxiliary::MOVE);
    wait_windows!(1);
    seen_in!(false);
    there(cx, "close");
    wait_windows!(0);
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), count - 3);
        assert!(app.tabs.get(app.active).is_none());
    });
    fs::write(base.join("a.sheet"), "one two+").unwrap();

    // Files that are no text have the editor that fits, with an Undo.
    compare(cx, "b.grid");
    shows!(0, "git 0,1,2 #3");
    shows!(1, "file 0,1,2,9,7 #5");
    tell(cx, "sheets.add", json!(["new"]));
    shows!(1, "file 0,1,2,9,7,6 #6");
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
    draw(cx, "page-diffs-data");
    update(cx, &|_, w, cx| w.dispatch_action(Box::new(Undo), cx));
    shows!(1, "file 0,1,2,9,7 #5");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());

    // A new file has no other side, and neither has a deleted one.
    compare(cx, "new.sheet");
    shows!(1, "file new #3");
    assert_eq!(sides(cx), [false, true]);
    compare(cx, "gone.sheet");
    shows!(0, "git gone #4");
    assert_eq!(sides(cx), [true, false]);
    draw(cx, "page-diffs-deleted");
    compare(cx, "c.broken");
    wait_for!(|app: &Workbench, _: &App| {
        let tab = app.front_tab();
        tab.and_then(Tab::pages)
            .is_some_and(|pages| pages.failed() == ["This sheet is broken"; 2])
    });
    draw(cx, "page-diffs-broken");

    // A commit in the Timeline, and what changed since then.
    update(cx, &|app, w, cx| {
        app.open_file(&base.join("a.sheet"), None, w, cx);
    });
    set(cx, "git.timeline.showUncommitted", json!(true));
    run(cx, "timeline.focus");
    let row = |app: &Workbench, open: bool| {
        app.timeline.rows.iter().position(|row| match row {
            timeline::Row::Commit(_) => !open,
            timeline::Row::Open(_) => open,
            _ => false,
        })
    };
    wait_for!(|app: &Workbench, _: &App| {
        !app.timeline.loading() && [false, true].iter().all(|open| row(app, *open).is_some())
    });
    update(cx, &|app, w, cx| {
        let commit = row(app, false).unwrap();
        app.open_timeline_item(app.timeline.version, commit, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with("a.sheet ("));
    shows!(1, "git one #3");
    assert_eq!(sides(cx), [false, true]);
    view.update(cx, |app, cx| {
        let rows = [false, true].map(|open| row(app, open).unwrap());
        app.timeline.selection.select(rows[0], false, false);
        app.timeline.selection.select(rows[1], true, false);
        assert!(app.timeline.comparable());
        cx.notify();
    });
    run(cx, timeline::COMPARE);
    shows!(0, "git one #3");
    shows!(1, "file one two+ #8");

    // Two files, and a version of an extension beside a file.
    update(cx, &|app, w, cx| {
        app.compare_files(base.join("a.sheet"), base.join("new.sheet"), w, cx);
    });
    shows!(0, "file one two+ #8");
    shows!(1, "file new #3");
    let file = json!({"$mid":1, "scheme":"file",
        "path":url::Url::from_file_path(base.join("a.sheet")).unwrap().path()});
    let past = json!({"$mid":1, "scheme":"past", "path":"/a.sheet"});
    tell(cx, "vscode.diff", json!([past, file, "Old and New"]));
    wait_for!(|app: &Workbench, _: &App| title(app) == "Old and New");
    shows!(0, "past old #3");
    shows!(1, "file one two+ #8");
    // Another process for extensions makes the pages again.
    run(cx, manage::RESTART);
    shows!(0, "past old #3");
    shows!(1, "file one two+ #8");
    let count = view.read_with(cx, |app, _| app.tabs.len());
    run(cx, "close");
    // Both pages went with their tab.
    assert_eq!(view.read_with(cx, |app, _| app.tabs.len()), count - 3);

    // Settings bring the text back.
    let rules = json!({"*.sheet":"default"});
    set(cx, "workbench.diffEditorAssociations", rules);
    compare(cx, "a.sheet");
    wait_for!(|app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(..))));

    // Languages know the files of a list that are on the screen.
    set(cx, "diffEditor.codeLens", json!(true));
    set(
        cx,
        "diffEditor.useInlineViewWhenSpaceIsLimited",
        json!(false),
    );
    run(cx, "git.viewChanges");
    wait_for!(|app: &Workbench, _: &App| notes(app).is_some());
    let lenses = [[Some(0), Some(0)], [None, Some(5)]];
    wait_for!(|app: &Workbench, _: &App| notes(app).is_some_and(|diff| diff.lens_lines() == lenses));
    let hints = |app: &Workbench, new| notes(app).map(|diff| app.side_hints(diff.version, new));
    wait_for!(|app: &Workbench, _: &App| {
        hints(app, false) == Some(vec!["7 : note".into()])
            && hints(app, true) == Some(vec!["7 : note".into(), "39 : note".into()])
    });
    draw(cx, "page-diffs-list");
    // A click on a lens runs its command.
    let letter = |cx: &mut AsyncApp, old: bool, line: usize| {
        view.read_with(cx, |app, _| notes(app)?.letter(old, line, 0))
            .expect("in sight")
    };
    view.update(cx, |app, _| app.toast = None);
    let at = letter(cx, true, 0);
    click(cx, f32::from(at.x) + 10., f32::from(at.y) - 18., 1);
    wait_for!(|app: &Workbench, _: &App| {
        app.toast
            .as_ref()
            .is_some_and(|(_, text)| text.contains("plan.notes"))
    });

    // Columns in the version of Git, with the keyboard.
    let at = letter(cx, true, 3);
    click(cx, at.x.into(), at.y.into(), 1);
    draw(cx, "");
    key(cx, "home");
    let step = |cx: &mut AsyncApp, id: &str| {
        update(cx, &|app, w, cx| {
            assert!(app.editor_command(id, &Value::Null, false, w, cx));
        });
    };
    let selected =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.compared().unwrap().selected_text(cx));
    // Linux has no keys for these.
    let names = [
        ("cursorColumnSelectRight", "cmd-alt-shift-right"),
        ("cursorColumnSelectDown", "cmd-alt-shift-down"),
    ];
    for at in [0, 0, 0, 0, 1, 1] {
        let (id, keys) = names[at];
        if cfg!(target_os = "linux") {
            step(cx, id);
        } else {
            key(cx, keys);
            draw(cx, "");
        }
    }
    assert_eq!(selected(cx), (true, "long|ab|the ".into()));
    draw(cx, "page-diffs-columns");
    step(cx, "cursorColumnSelectUp");
    step(cx, "cursorColumnSelectLeft");
    assert_eq!(selected(cx), (true, "lon|ab".into()));
    set(cx, "editor.columnSelection", json!(true));
    key(cx, "shift-down");
    draw(cx, "");
    assert_eq!(selected(cx), (true, "lon|ab|the".into()));

    // A file that is no text has a button for its editor.
    let (x, y) = view.read_with(cx, |app, _| {
        let page = app.active_multi_diff().unwrap();
        let header = page.spot("b.grid", Spot::Header, app.multi_diff_look());
        (page.middle().x.into(), header.unwrap().1 + 82.)
    });
    click(cx, x, y, 1);
    wait_for!(|app: &Workbench, _: &App| title(app) == "b.grid");
    shows!(0, "git 0,1,2 #3");
    shows!(1, "file 0,1,2,9,7 #5");

    // After a restart the extension makes both pages again.
    update(cx, &|app, w, cx| app.restart_editors(w, cx));
    view.read_with(cx, |app, _| {
        assert_eq!(title(app), "b.grid");
        assert!(page(app, 0).is_none() && page(app, 1).is_none());
    });
    shows!(0, "git 0,1,2 #3");
    shows!(1, "file 0,1,2,9,7 #5");
    println!(
        "Verified editors of extensions side by side: changes in Git, saving, Undo, another window, new, deleted and broken files, commits, two files, versions of an extension, another extension host, a restart and the setting for texts, and in a list of changes inlay hints, code lenses and columns with the keyboard."
    );
}
