//! Menus and header buttons without a mouse, where the keys did nothing
//! before: lists of tests and of the debugger, terminals, extensions, cells,
//! comparisons and windows of their own.
use super::*;
use crate::workbench::debug::values::Pane;
use gpui::{AnyWindowHandle, AsyncApp, Bounds, Pixels, PlatformInput, Point};

/// Buttons in the title of the primary side bar.
const FIRST: &str = "header-move-view-0";
const REFRESH: &str = "header-refresh-0";
const MATH: &str = "// Math\nfunction divide(a, b) {\n  return check(a / b);\n}\n\n// Tests\ntest('divides', () => {\n  divide(1, 0);\n});\n";

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = breakpoints_probe::launch(root);
    let base = root.with_file_name("counting");
    fs::write(base.join("math.test.js"), MATH).unwrap();
    fs::write(base.join("text.test.js"), "// Text\ntest('joins');\n").unwrap();
    fs::write(base.join("book.cells"), "").unwrap();
    fs::write(base.join("old.txt"), "one\nsame\n").unwrap();
    fs::write(base.join("new.txt"), "one\nsame\nmore\n").unwrap();
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.arg("-C").arg(&base);
        git.args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
        ]);
        let output = git.args(args).output().unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "--template=", "-b", "main"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "Start"]);
    let extension = root.with_file_name("key-menus-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"keys","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[{"type":"cells","displayName":"Cells",
            "selector":[{"filenamePattern":"*.cells"}]}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, workspace, EventEmitter, NotebookCellData, NotebookCellKind, NotebookData, Uri } = require('vscode');
exports.activate = context => {
  const written = new EventEmitter();
  const file = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
  context.subscriptions.push(written,
    workspace.registerNotebookSerializer('cells', {
      deserializeNotebook: () => new NotebookData(
        ['one', 'two', 'three'].map(text => new NotebookCellData(NotebookCellKind.Code, text, 'plaintext'))),
      serializeNotebook: () => Buffer.from(''),
    }),
    commands.registerCommand('keys.shell', () => {
      window.createTerminal({ name: 'Shell', pty: { onDidWrite: written.event, close() {}, handleInput() {},
        open() { written.fire('first\r\nsecond\r\n$ '); } } }).show();
    }),
    commands.registerCommand('keys.compare', () =>
      commands.executeCommand('vscode.diff', file('old.txt'), file('new.txt'), 'Old and new')));
};
",
    )
    .unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/test-results-fixture");
    launch.extensions.extend([extension, tests]);
    launch
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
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
    let base = root.with_file_name("counting");
    // A key without a text, in any window.
    let send = |cx: &mut AsyncApp, window: AnyWindowHandle, name: &'static str| {
        let event = KeyDownEvent {
            keystroke: Keystroke::parse(name).unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        window
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::KeyDown(event), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    /// The only menu that opens, after a key.
    macro_rules! menu {
        ($key:expr) => {
            menu!($key, handle)
        };
        ($key:expr, $window:expr) => {{
            draw(cx, "");
            menu_key_probe::opened();
            send(cx, $window, $key);
            let mut found = vec![];
            for _ in 0..100 {
                draw(cx, "");
                found.extend(menu_key_probe::opened());
                if !found.is_empty() {
                    break;
                }
                let time = Duration::from_millis(20);
                cx.background_executor().timer(time).await;
            }
            assert_eq!(found.len(), 1, "{found:?}");
            found.pop().unwrap()
        }};
    }
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let inside = |area: Bounds<Pixels>, at: Point<Pixels>| {
        assert!(area.contains(&at), "{at:?} {area:?}");
    };
    // Whether a button has the keyboard. Another window can move the pointer
    // meanwhile, so the mark around it does not count.
    let has = |cx: &mut AsyncApp, id: &'static str| {
        let app = view.downgrade();
        (app.update_in(cx, |app, w, cx| {
            app.parts.links.focus(id.into(), cx).is_focused(w)
        }))
        .unwrap()
    };
    let reach = |cx: &mut AsyncApp, id: &'static str, back: bool| {
        for _ in 0..60 {
            press(cx, if back { "shift-tab" } else { "tab" });
            if has(cx, id) {
                return;
            }
        }
        panic!("Tab does not reach {id}");
    };

    // The tree of tests.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.keys"));
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Testing, w, cx);
        w.focus(&app.test_tree.focus, cx);
    });
    let listed = |app: &Workbench| {
        let items = app.testing.items.iter();
        items.map(|item| item.label.clone()).collect::<Vec<_>>()
    };
    let closed = ["Results", "Math", "Text"];
    let open = ["Results", "Math", "adds numbers", "divides numbers", "Text"];
    wait_for!(|app: &Workbench, _: &App| listed(app) == closed);
    let chosen = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let row = app.selected_test();
            row.map(|row| app.testing.items[row].label.clone())
                .unwrap_or_default()
        })
    };
    press(cx, "down");
    assert_eq!(chosen(cx), "Results");
    press(cx, "down");
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| listed(app) == open);
    press(cx, "left");
    wait_for!(|app: &Workbench, _: &App| listed(app) == closed);
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| listed(app) == open);
    press(cx, "right");
    press(cx, "down");
    assert_eq!(chosen(cx), "divides numbers");
    let (about, at) = menu!("menu");
    assert_eq!(about, "test");
    view.read_with(cx, |app, _| {
        let list = app.test_tree.scroll.0.borrow().base_handle.bounds();
        inside(list, at);
        assert!(at.y > list.top() + px(70.) && at.y < list.top() + px(100.));
    });
    draw(cx, "key-menus-tests");
    // The source, first without leaving the tree.
    press(cx, "space");
    wait_for!(|app: &Workbench, _: &App| {
        app.active_path()
            .is_some_and(|path| path.ends_with("math.test.js"))
    });
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let mut items = app.testing.items.iter();
        !app.testing.running
            && app.results.runs.len() == 1
            && items.any(|item| item.label == "divides numbers" && item.state == "failed")
    });
    // The panel opened without taking the keyboard.
    update(cx, &|app, w, _| assert!(app.test_tree.focus.is_focused(w)));
    press(cx, "home");
    assert_eq!(chosen(cx), "Results");

    // The results of the run.
    update(cx, &|app, w, cx| {
        app.close_test_peek(w, cx);
        app.show_bottom(Bottom::TestResults, w, cx);
        w.focus(&app.results.focus, cx);
    });
    press(cx, "down");
    press(cx, "down");
    let (about, at) = menu!("shift-f10");
    assert_eq!(about, "result");
    view.read_with(cx, |app, _| {
        inside(app.results.scroll.0.borrow().base_handle.bounds(), at);
    });

    // Buttons in the header of a view.
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Explorer, w, cx);
        w.focus(&app.explorer.focus, cx);
    });
    fs::write(base.join("late.txt"), "late\n").unwrap();
    // The buttons are one stop for Tab, and the arrows go on from there.
    reach(cx, FIRST, true);
    for _ in 0..20 {
        if !has(cx, REFRESH) {
            press(cx, "right");
        }
    }
    draw(cx, "key-menus-refresh");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.workspace
            .position(&app.workspace.root.join("late.txt"))
            .is_some()
    });
    assert!(has(cx, REFRESH));
    menu_key_probe::opened();

    // Breakpoints, the call stack and values.
    update(cx, &|app, w, cx| {
        let start = Pos {
            line: 1,
            character: 0,
        };
        let path = app.workspace.root.join("demo.counter");
        app.open_file(&path, Some(start), w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active].doc().unwrap().language() == "counter"
    });
    press(cx, "f9");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.len() == 1);
    press(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        let mut choices = app.choices.iter();
        choices.any(|item| item.title == "Debug Counter")
    });
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let rows = app.debug.value_rows(Pane::Variables);
        rows.iter().any(|row| row.trail == ["Locals", "count"])
    });
    command(cx, "workbench.debug.action.focusVariablesView");
    press(cx, "down");
    let sidebar = |app: &Workbench| app.debug.scroll.bounds();
    let (about, first) = menu!("menu");
    assert_eq!(about, "value");
    view.read_with(cx, |app, _| inside(sidebar(app), first));
    press(cx, "down");
    let (_, second) = menu!("shift-f10");
    assert!(second.y > first.y, "{first:?} {second:?}");
    command(cx, "workbench.debug.action.focusCallStackView");
    press(cx, "end");
    let (about, at) = menu!("menu");
    assert_eq!(about, "frame");
    view.read_with(cx, |app, _| inside(sidebar(app), at));
    command(cx, "workbench.debug.action.focusBreakpointsView");
    press(cx, "end");
    let (about, at) = menu!("menu");
    assert_eq!(about, "breakpoint");
    view.read_with(cx, |app, _| inside(sidebar(app), at));
    draw(cx, "key-menus-debugger");
    // The lines of the console.
    update(cx, &|app, w, cx| {
        app.show_bottom(Bottom::Debug, w, cx);
        w.focus(&app.repl.lines_focus, cx);
    });
    wait_for!(|app: &Workbench, _: &App| app
        .repl
        .rows()
        .is_some_and(|rows| rows.keys().count() > 0));
    press(cx, "end");
    let (about, at) = menu!("menu");
    assert_eq!(about, "console");
    view.read_with(cx, |app, _| {
        inside(app.repl.rows().unwrap().list.viewport_bounds(), at)
    });
    command(cx, "debug.stop");
    wait_for!(|app: &Workbench, _: &App| app.debug.active_session().is_none());

    // The graph of commits, and an extension.
    command(cx, "workbench.scm.history.focus");
    wait_for!(|app: &Workbench, _: &App| !app.graph.rows.is_empty());
    press(cx, "down");
    press(cx, "end");
    let (about, at) = menu!("menu");
    assert_eq!(about, "commit");
    view.read_with(cx, |app, _| {
        inside(app.graph.scroll.0.borrow().base_handle.bounds(), at);
    });
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Extensions, w, cx);
        app.focus_shelf(gallery::shelves::Shelf::Session, w, cx);
    });
    let (about, _) = menu!("menu");
    let shelf = gallery::shelves::Shelf::Session;
    let first = view.read_with(cx, |app, _| app.shelf_ids(shelf)[0].to_owned());
    assert_eq!(about, first);
    draw(cx, "key-menus-extension");

    // A terminal. A shell gets Shift+F10, as in Code OSS.
    view.read_with(cx, |app, _| app.execute("keys.shell"));
    wait_for!(|app: &Workbench, cx: &App| {
        let terminal = app.active_terminal();
        terminal.is_some_and(|terminal| terminal.read(cx).contents().contains("second"))
    });
    update(cx, &|app, w, cx| {
        app.command(&Cmd("workbench.action.terminal.focus"), w, cx)
    });
    let (about, at) = menu!("menu");
    assert_eq!(about, "terminal");
    let corner = view.read_with(cx, |app, cx| {
        let terminal = app.active_terminal().unwrap().read(cx);
        inside(terminal.area(), at);
        at - terminal.area().origin
    });
    assert!(corner.x > px(8.) && corner.y > px(30.), "{corner:?}");
    draw(cx, "key-menus-terminal");
    send(cx, handle, "shift-f10");
    assert_eq!(menu_key_probe::opened(), []);
    // The list of terminals.
    view.read_with(cx, |app, _| app.execute("keys.shell"));
    wait_for!(|app: &Workbench, _: &App| app.terminal_names().len() == 2);
    command(cx, "workbench.action.terminal.focusTabs");
    press(cx, "end");
    let (about, at) = menu!("shift-f10");
    assert_eq!(about, "terminal-tab");
    let list = view
        .downgrade()
        .update_in(cx, |app, w, _| app.terminals.focused_row(w));
    let (scroll, count, row) = list.unwrap().unwrap();
    assert_eq!((count, row), (2, Some(1)));
    inside(scroll.0.borrow().base_handle.bounds(), at);

    // The cells of a notebook, and the text of one.
    let path = base.join("book.cells");
    update(cx, &|app, w, cx| app.open_notebook(&path, w, cx));
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.tabs.get(app.active), Some(Tab::Notebook(book)) if book.sketch().len() == 3)
    });
    update(cx, &|app, w, cx| app.focus_editor(w, cx));
    if view.read_with(cx, |app, _| app.focused_cell().is_some()) {
        press(cx, "escape");
    }
    let cell = |cx: &mut AsyncApp, index: usize| {
        view.read_with(cx, |app, _| {
            let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
                panic!("no notebook");
            };
            book.place_of(index).unwrap()
        })
    };
    press(cx, "down");
    let (about, at) = menu!("menu");
    assert_eq!(about, "cell");
    inside(cell(cx, 1), at);
    draw(cx, "key-menus-cell");
    press(cx, "enter");
    // The text gets the keyboard when it is drawn.
    for _ in 0..100 {
        let app = view.downgrade();
        let typing = app.update_in(cx, |app, w, cx| {
            let text = app.focused_cell().unwrap();
            text.focus_handle(cx).is_focused(w)
        });
        if typing.unwrap() {
            break;
        }
        let time = Duration::from_millis(20);
        cx.background_executor().timer(time).await;
        draw(cx, "");
    }
    let (about, at) = menu!("shift-f10");
    assert_eq!(about, "editor");
    inside(cell(cx, 1), at);

    // A comparison without an editor, below its cursor.
    update(cx, &|app, _, _| app.read_comparisons_only(true));
    view.read_with(cx, |app, _| app.execute("keys.compare"));
    wait_for!(|app: &Workbench, _: &App| {
        app.active_comparison()
            .is_some_and(|diff| diff.chosen_text().is_some())
    });
    update(cx, &|app, w, cx| app.focus_editor(w, cx));
    let (about, first) = menu!("menu");
    assert_eq!(about, "comparison");
    update(cx, &|app, _, cx| {
        let end = Pos {
            line: 0,
            character: 3,
        };
        assert!(app.reveal_modified(end, cx));
    });
    let (_, second) = menu!("shift-f10");
    let step = second - first;
    // At first the cursor is at the change in the last line.
    assert!(step.x > px(3.) && step.y < px(-10.), "{first:?} {second:?}");
    draw(cx, "key-menus-comparison");
    update(cx, &|app, _, cx| {
        app.read_comparisons_only(false);
        cx.notify();
    });
    wait_for!(|app: &Workbench, _: &App| app.groups.is_inner(app.active));
    let (about, _) = menu!("shift-f10");
    assert_eq!(about, "editor");

    // A window of its own.
    update(cx, &|app, w, cx| {
        let start = Pos {
            line: 1,
            character: 2,
        };
        let path = app.workspace.root.join("words.txt");
        app.open_file(&path, Some(start), w, cx);
    });
    command(cx, "workbench.action.moveEditorToNewWindow");
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, _) = view.read_with(cx, |app, _| app.text_window().unwrap());
    let (about, at) = menu!("shift-f10", window);
    assert_eq!(about, "editor");
    assert!(at.x > px(30.) && at.y > px(40.), "{at:?}");

    println!(
        "Verified the menu keys in tests, results, debugger lists, the console, commits, extensions, terminals, cells, comparisons and separate windows, the keys of the tree of tests, and Refresh by Tab."
    );
}
