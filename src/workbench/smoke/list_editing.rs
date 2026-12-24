//! Typing in a list of several files: the file with the cursor has an editor,
//! the others wait for a click, and unsaved changes outlive the list. A
//! comparison comes back with its unsaved changes after a restart.
use super::*;
use crate::workbench::diff::many::{Page, probe::Spot};
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, Point,
    ScrollDelta, ScrollEvent, point,
};
use gpui_kit::component::input::RopeExt;
use source_control::git_fixture::run as git;

const LINES: usize = 200;

/// Line numbers as names, so that a picture tells where each line is.
fn text(name: &str, changed: &[usize]) -> String {
    let line = |n: usize| match changed.contains(&n) {
        true => format!("{name} {n} is new\n"),
        false => format!("{name} {n}\n"),
    };
    (0..LINES).map(line).collect()
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("listed");
    fs::create_dir_all(&base).unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    let write = |name: &str, text: String| fs::write(base.join(name), text).unwrap();
    for name in ["alpha", "beta", "delta"] {
        write(&format!("{name}.txt"), text(name, &[]));
    }
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "base"]);
    write("delta.txt", text("delta", &[7]));
    git(&base, &["add", "delta.txt"]);
    write("alpha.txt", text("alpha", &[5, 50, 100, 150, 190]));
    write("beta.txt", text("beta", &[3]));
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

fn page(app: &Workbench) -> &Page {
    app.active_multi_diff().expect("a list of changes")
}

/// The list is in front, and this many of its files were read.
fn opened(app: &Workbench, count: usize) -> bool {
    let page = app.active_multi_diff();
    page.is_some_and(|page| !page.busy() && page.read() == count)
}

/// The user is in the editor of a file in the list.
fn inside(app: &Workbench) -> bool {
    app.active_multi_diff().is_some() && app.groups.is_inner(app.active)
}

fn doc(app: &Workbench) -> &Document {
    app.tabs[app.active].doc().unwrap()
}

fn line(app: &Workbench, n: usize) -> &str {
    doc(app).text.lines().nth(n).unwrap_or_default()
}

fn cursor(app: &Workbench, cx: &App) -> (usize, usize) {
    let at = doc(app).current_selection(cx).1;
    (at.line, at.character)
}

fn title(app: &Workbench) -> &str {
    app.front_tab().map(|tab| tab.title()).unwrap_or_default()
}

/// The middle of the first letter of a line in the editor.
fn letter(app: &Workbench, cx: &App, n: usize, column: usize) -> Option<Point<gpui::Pixels>> {
    let state = page(app).typed()?.right_editor()?.read(cx);
    let at = state.text().line_start_offset(n) + column;
    Some(state.range_to_bounds(&(at..at + 1))?.center())
}

/// How far a line is from the same line of the original, up or down.
fn apart(app: &Workbench, cx: &App, old: usize, new: usize) -> Option<f32> {
    let place = page(app).typed()?.letter(true, old, 0)?;
    Some(f32::from(letter(app, cx, new, 0)?.y - place.y).abs())
}

fn has_file(app: &Workbench, name: &str) -> bool {
    let is = |tab: &Tab| tab.path().is_some_and(|path| path.ends_with(name));
    (0..app.tabs.len()).any(|ix| is(&app.tabs[ix]) && !app.groups.is_inner(ix))
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    cx.update(answers::install);
    let base = workspace::canonicalize(root.with_file_name("listed")).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..250 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    // The lines of both sides are beside each other, once they are compared.
    macro_rules! near {
        ($($pair:expr),+) => {{
            wait_for!(|app: &Workbench, cx: &App| {
                let doc = doc(app);
                let is_known = page(app).typed().is_some_and(|diff| {
                    diff.compared_with(doc.version, !doc.dirty())
                });
                is_known && [$($pair),+].iter().all(|&(old, new)| {
                    apart(app, cx, old, new).is_some_and(|far| far < 1.)
                })
            });
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let keys = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
    };
    let click = |cx: &mut AsyncApp, position: Point<gpui::Pixels>| {
        handle
            .update(cx, |_, w, cx| {
                let (button, click_count) = (MouseButton::Left, 1);
                let modifiers = Modifiers::default();
                let down = MouseDownEvent {
                    button,
                    position,
                    modifiers,
                    click_count,
                    first_mouse: false,
                };
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                let up = MouseUpEvent {
                    button,
                    position,
                    modifiers,
                    click_count,
                };
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    // A row of a file that is only to be read until then.
    let row = |cx: &mut AsyncApp, name: &str, row: usize| {
        let place = view.read_with(cx, |app, _| {
            page(app).spot(name, Spot::Row(row), app.multi_diff_look())
        });
        let (x, y) = place.unwrap_or_else(|| panic!("{name} is not in sight"));
        click(cx, point(px(x), px(y)));
    };
    let wheel = |cx: &mut AsyncApp, lines: f32| {
        let position = view.read_with(cx, |app, _| page(app).middle());
        let event = PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., lines)),
            ..Default::default()
        });
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    run(cx, "sidebar");
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 3);

    // Staged changes are only to be read.
    run(cx, "git.viewStagedChanges");
    wait_for!(|app: &Workbench, _: &App| opened(app, 1));
    // Without the list, both sides have room beside each other.
    run(cx, crate::workbench::diff::many::contents::TOGGLE);
    row(cx, "delta.txt", 4);
    key(cx, "x");
    view.read_with(cx, |app, _| {
        assert!(!inside(app) && page(app).typed().is_none());
        assert!(page(app).list.in_text());
    });
    run(cx, "close");

    // A click makes the modified side of a file an editor.
    run(cx, "git.viewChanges");
    wait_for!(|app: &Workbench, _: &App| opened(app, 2));
    draw(cx, "listed-start");
    let height = view.read_with(cx, |app, _| page(app).sight()[0].height);
    row(cx, "alpha.txt", 5);
    wait_for!(|app: &Workbench, _: &App| inside(app));
    draw(cx, "listed-clicked");
    let first = view.read_with(cx, |app, cx| {
        // Nothing moves, and the cursor is where the click was.
        assert_eq!(page(app).sight()[0].height, height);
        assert_eq!((app.tabs.len(), app.groups.indices(0).len()), (2, 1));
        assert!(!app.has_changes(0));
        cursor(app, cx)
    });
    assert_eq!(first.0, 5);
    near!((3, 3), (5, 5), (8, 8));

    // Typing changes the comparison at once.
    keys(cx, &["home", "x", "enter"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 6) == "alpha 5 is new");
    near!((3, 3), (8, 9));
    draw(cx, "listed-typed");
    view.read_with(cx, |app, _| assert!(app.has_changes(0)));
    // After a moment the file has a tab, too, which stays in the background.
    wait_for!(|app: &Workbench, _: &App| has_file(app, "alpha.txt"));
    view.read_with(cx, |app, _| {
        assert!(inside(app) && doc(app).dirty());
        assert_eq!(app.groups.indices(0).len(), 2);
    });
    keys(cx, &["ctrl-z", "ctrl-z", "ctrl-z"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 5) == "alpha 5 is new" && !doc(app).dirty());
    near!((3, 3), (8, 8));

    // The arrow keys go over hidden lines.
    keys(cx, &["down", "down", "down", "end", "right", "y"]);
    wait_for!(|app: &Workbench, cx: &App| {
        cursor(app, cx) == (47, 1) && line(app, 47) == "yalpha 47"
    });
    near!((47, 47));
    // Other keys show them, and the list goes along.
    key(cx, "ctrl-end");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).0 == LINES);
    near!((LINES - 1, LINES - 1));
    draw(cx, "listed-end");
    keys(cx, &["l", "a", "s", "t"]);
    wait_for!(|app: &Workbench, _: &App| doc(app).text.ends_with("alpha 199\nlast"));
    near!((LINES - 1, LINES - 1));
    // The wheel scrolls the list, not the editor alone.
    for _ in 0..3 {
        wheel(cx, 10.);
    }
    near!((102, 102));
    draw(cx, "listed-wheel");
    // Typing comes back to the cursor from far away.
    for _ in 0..30 {
        wheel(cx, 10.);
    }
    key(cx, "!");
    wait_for!(|app: &Workbench, cx: &App| {
        doc(app).text.ends_with("last!") && letter(app, cx, LINES, 0).is_some()
    });
    near!((LINES - 1, LINES - 1));
    key(cx, "ctrl-home");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (0, 0));
    near!((0, 0), (4, 4));
    // Find shows hidden lines, too.
    keys(cx, &["ctrl-f", "1", "2", "5"]);
    wait_for!(|app: &Workbench, cx: &App| {
        let finder = app.active_finder(cx);
        finder.is_some_and(|finder| finder.label().0.ends_with("of 1"))
    });
    keys(cx, &["enter", "escape"]);
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).0 == 125);
    near!((125, 125));
    draw(cx, "listed-found");
    key(cx, "ctrl-home");
    near!((0, 0), (4, 4));

    // The original side has a cursor of its own.
    let place = view.read_with(cx, |app, _| page(app).typed().unwrap().letter(true, 4, 2));
    click(cx, place.unwrap());
    key(cx, "z");
    view.read_with(cx, |app, _| {
        assert!(!inside(app) && page(app).typed().is_some());
        assert!(!page(app).typed().unwrap().new_text().contains('z'));
    });

    // Save writes every file of the list. Its tab stays.
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.has_changes(0) && !page(app).busy());
    let read = |name: &str| fs::read_to_string(base.join(name)).unwrap();
    assert!(read("alpha.txt").contains("\nyalpha 47\n"));
    assert!(read("alpha.txt").ends_with("alpha 199\nlast!"));

    // Another file gets the editor, and the first one goes on in its tab.
    run(cx, crate::workbench::diff::many::commands::COLLAPSE_ALL);
    run(cx, crate::workbench::diff::many::commands::EXPAND_ALL);
    wait_for!(|app: &Workbench, _: &App| !page(app).busy());
    let place = view.read_with(cx, |app, cx| {
        assert!(!inside(app));
        letter(app, cx, 4, 0)
    });
    click(cx, place.unwrap());
    wait_for!(|app: &Workbench, _: &App| inside(app));
    key(cx, "q");
    wait_for!(|app: &Workbench, _: &App| line(app, 4).starts_with('q') && doc(app).dirty());
    for _ in 0..40 {
        wheel(cx, -10.);
    }
    row(cx, "beta.txt", 2);
    wait_for!(|app: &Workbench, _: &App| {
        inside(app)
            && doc(app)
                .path
                .as_ref()
                .is_some_and(|path| path.ends_with("beta.txt"))
    });
    draw(cx, "listed-other");
    keys(cx, &["home", "b"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 2) == "bbeta 2");
    near!((2, 2), (3, 3));
    view.read_with(cx, |app, _| {
        let text = page(app).after("alpha.txt").unwrap();
        assert!(text.contains("\nqalpha 4\n"), "the unsaved text shows");
        assert!(app.has_changes(0) && has_file(app, "alpha.txt"));
    });

    // The next change can be in the other file.
    run(cx, crate::workbench::diff::many::commands::PREVIOUS);
    wait_for!(|app: &Workbench, cx: &App| {
        let doc = app.tabs[app.active].doc();
        let name = doc.and_then(|doc| doc.path.as_deref());
        inside(app)
            && name.is_some_and(|path| path.ends_with("alpha.txt"))
            && cursor(app, cx).0 == LINES
    });
    draw(cx, "listed-previous");

    // The list closes without a question. Its changes are in the tabs.
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| app.active_multi_diff().is_none());
    view.read_with(cx, |app, _| {
        for name in ["alpha.txt", "beta.txt"] {
            let path = base.join(name);
            let doc = app.index(&path).and_then(|ix| app.tabs[ix].doc());
            assert!(doc.is_some_and(|doc| doc.dirty()), "{name}");
        }
    });
    draw(cx, "listed-closed");

    // Unsaved changes in a list and in a comparison come back.
    let beta = base.join("beta.txt");
    run(cx, "save");
    run(cx, "saveAll");
    wait_for!(|app: &Workbench, _: &App| app.tabs.iter().all(|tab| !tab.dirty()));
    run(cx, "workbench.action.closeAllEditors");
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());
    run(cx, "git.viewChanges");
    wait_for!(|app: &Workbench, _: &App| opened(app, 2));
    row(cx, "alpha.txt", 2);
    wait_for!(|app: &Workbench, _: &App| inside(app));
    keys(cx, &["home", "1"]);
    wait_for!(|app: &Workbench, _: &App| doc(app).dirty());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.restart_editors(w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| !page.busy()) && has_file(app, "alpha.txt")
    });
    view.read_with(cx, |app, _| {
        assert!(app.has_changes(app.front_index()), "{}", title(app));
        assert!(page(app).after("alpha.txt").unwrap().contains("\n1alpha "));
    });
    draw(cx, "listed-restarted");
    // The list takes back what is not saved.
    let question = "Revert alpha.txt to the version on disk?";
    cx.update(|cx| answers::expect(cx, question, "Revert"));
    run(cx, "revert");
    wait_for!(|app: &Workbench, _: &App| {
        let text = page(app).after("alpha.txt").unwrap_or_default();
        !app.has_changes(app.front_index()) && text.contains("\nalpha 2\n")
    });
    assert!(cx.update(|cx| answers::done(cx)));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let change = app.git.changes.iter().find(|change| change.path == beta);
            app.compare_change(change.unwrap().clone(), false, w, cx);
        })
        .unwrap();
    let compares = |app: &Workbench| match app.front_tab() {
        Some(Tab::Diff(diff, _)) => !diff.is_waiting() && app.groups.is_inner(app.active),
        _ => false,
    };
    wait_for!(|app: &Workbench, _: &App| compares(app));
    keys(cx, &["ctrl-home", "2"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 0) == "2beta 0");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.restart_editors(w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        compares(app) && doc(app).dirty() && line(app, 0) == "2beta 0"
    });
    view.read_with(cx, |app, _| {
        assert!(!has_file(app, "beta.txt"), "it is only in its comparison");
    });
    draw(cx, "listed-compared");
    println!(
        "Verified typing in a list of several files: the click that makes an editor, hidden lines, scrolling, Find, the original side, Save, another file, closing without a question, Revert, and unsaved changes after a restart."
    );
}
