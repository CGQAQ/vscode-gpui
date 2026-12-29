//! Drags from other programs and to them. The checks play the other program:
//! they call the window as the system does, and never move the real pointer.
use super::{editor_windows_probe::picture, *};
use crate::workbench::{
    system_drag::{Load, check},
    view::pointer::target_in,
};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, point,
};

const NOTES: &str = "first line\nsecond line\n";
const PAGE: &str = "Read this page.\n\n";
const ROW: f32 = 22.;

fn rows() -> String {
    (1..=300).map(|row| format!("row {row}\n")).collect()
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("system-drag");
    fs::create_dir_all(base.join("deep")).unwrap();
    for (name, text) in [
        ("notes.txt", NOTES),
        ("page.md", PAGE),
        ("rows.txt", &rows()),
        ("locked.txt", "locked text\n"),
    ] {
        fs::write(base.join(name), text).unwrap();
    }
    let outside = root.with_file_name("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("from \u{e9}.txt"), "from outside\n").unwrap();
    let extension = root.with_file_name("system-drag-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"system-drag","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { DocumentDropEdit, languages } = require('vscode');
exports.activate = context => context.subscriptions.push(
  languages.registerDocumentDropEditProvider('plaintext', {
    async provideDocumentDropEdits(document, position, transfer) {
      const [page, text] = await Promise.all(['text/html', 'text/plain'].map(type => transfer.get(type).asString()));
      return new DocumentDropEdit(`${page} says ${text}`);
    },
  }, { dropMimeTypes: ['text/html'] }));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("notes.txt").into()],
        extensions: vec![extension],
    }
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
    cx.update(answers::install);
    let base = workspace::canonicalize(root.with_file_name("system-drag")).unwrap();
    let outside = workspace::canonicalize(root.with_file_name("outside")).unwrap();
    let left = MouseButton::Left;
    let none = Modifiers::default();
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&base.join(name), None, w, cx)
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let editor = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tabs[app.active].text_editor().unwrap().clone()
        })
    };
    let text = |app: &Workbench| {
        let doc = app.tabs[app.active].text();
        doc.map(|doc| doc.text.to_string()).unwrap_or_default()
    };
    // Where a letter of an editor is.
    let letter = |cx: &mut AsyncApp, editor: &Entity<EditorState>, at: usize| {
        editor.read_with(cx, |state, _| {
            let bounds = state.range_to_bounds(&(at..at)).unwrap();
            bounds.origin + point(px(1.), bounds.size.height / 2.)
        })
    };
    let row = |cx: &mut AsyncApp, name: &str| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let ix = app.workspace.position(&base.join(name)).unwrap();
            let list = &app.tree_scroll.0.borrow().base_handle;
            let top = list.bounds().origin + list.offset();
            top + point(px(70.), px(ROW * (ix as f32 + 0.5)))
        })
    };
    let caret = |cx: &mut AsyncApp, editor: &Entity<EditorState>| {
        editor.read_with(cx, |state, _| state.selections()[0].0.clone())
    };
    let words = |text: &str| Load::Text(text.into());
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.system-drag"));
    wait_for!(|app: &Workbench, _: &App| app.workspace.position(&base.join("rows.txt")).is_some());
    draw(cx, "");

    // Text of another program: a line shows where it goes.
    let notes = editor(cx);
    let guest = check::Guest::new(&words("one \u{1f408}\ntwo "), handle, cx);
    let first = letter(cx, &notes, 6);
    assert!(guest.enter(first));
    assert_eq!(cx.update(|_| target_in(&notes)), Some(6));
    draw(cx, "system-drag-over");
    let second = letter(cx, &notes, 11);
    assert!(guest.over(second));
    assert_eq!(cx.update(|_| target_in(&notes)), Some(11));
    guest.leave();
    assert_eq!(cx.update(|_| target_in(&notes)), None);
    // The Explorer has no use for it.
    let folder = row(cx, "deep");
    assert!(!guest.enter(folder));
    assert!(guest.over(second));
    assert!(guest.drop(second));
    let dropped = NOTES.replace("second", "one \u{1f408}\ntwo second");
    wait_for!(|app: &Workbench, _: &App| text(app) == dropped);
    assert_eq!(cx.update(|_| target_in(&notes)), None);
    let end = 11 + "one \u{1f408}\ntwo ".len();
    assert_eq!(caret(cx, &notes), end..end);
    draw(cx, "system-drag-dropped");
    let focused = handle.update(cx, |_, w, cx| notes.focus_handle(cx).is_focused(w));
    assert!(focused.unwrap());
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == NOTES);

    // An extension gets the page that it is from, too.
    let guest = check::Guest::new(&words("bold"), handle, cx);
    let guest = guest.with(Some("<b>bold</b>"), None);
    assert!(guest.enter(first));
    assert!(guest.drop(first));
    let said = NOTES.replace("first ", "first <b>bold</b> says bold");
    wait_for!(|app: &Workbench, _: &App| text(app) == said);
    key(cx, "escape");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == NOTES);

    // A very long text doesn't go through the extensions.
    let long = "0123456789abcde\n".repeat(80 * 1024);
    let guest = check::Guest::new(&words(&long), handle, cx);
    draw(cx, "system-drag-long");
    assert!(guest.enter(second));
    assert_eq!(cx.update(|_| target_in(&notes)), Some(11));
    assert!(guest.drop(second));
    wait_for!(|app: &Workbench, _: &App| text(app).len() == NOTES.len() + long.len());
    draw(cx, "");
    let end = 11 + long.len();
    assert_eq!(caret(cx, &notes), end..end);
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == NOTES);

    // A link stays one in Markdown. An address alone goes in as it is.
    open(cx, "page.md");
    let page = editor(cx);
    let address = "https://example.com/page";
    let end = letter(cx, &page, PAGE.len());
    let guest = check::Guest::new(&words(address), handle, cx).with(None, Some(address));
    assert!(guest.enter(end));
    assert!(guest.drop(end));
    let alone = format!("{PAGE}{address}");
    wait_for!(|app: &Workbench, _: &App| text(app) == alone);
    key(cx, "escape");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == PAGE);
    draw(cx, "");
    let guest = check::Guest::new(&words("A page"), handle, cx).with(None, Some(address));
    assert!(guest.enter(end));
    assert!(guest.drop(end));
    let linked = format!("{PAGE}[text]({address})");
    wait_for!(|app: &Workbench, _: &App| text(app) == linked);
    draw(cx, "system-drag-link");
    key(cx, "escape");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == PAGE);

    // The editor scrolls while the text rests near its edge.
    open(cx, "rows.txt");
    let long = editor(cx);
    let guest = check::Guest::new(&words("here "), handle, cx);
    let low = long.read_with(cx, |state, _| {
        let view = state.input_bounds();
        point(view.center().x, view.bottom() - px(4.))
    });
    assert!(guest.enter(low));
    for _ in 0..12 {
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        assert!(guest.over(low));
        draw(cx, "");
    }
    let scrolled = long.read_with(cx, |state, _| -state.scroll_y_f64());
    assert!(scrolled > 60., "{scrolled}");
    guest.leave();

    // Files that can't change take nothing, and neither does an editor whose
    // setting is off.
    view.update(cx, |app, cx| {
        let locked = json!({"locked.txt": true});
        app.write_preference(false, "files.readonlyInclude", locked, cx)
            .unwrap();
        app.apply_settings(cx);
    });
    open(cx, "locked.txt");
    wait_for!(|app: &Workbench, _: &App| {
        app.readonly_reason(&base.join("locked.txt")).is_some()
    });
    draw(cx, "");
    let locked = editor(cx);
    let place = letter(cx, &locked, 2);
    assert!(!guest.enter(place));
    assert!(!guest.drop(place));
    open(cx, "notes.txt");
    let set = |cx: &mut AsyncApp, value: bool| {
        view.update(cx, |app, cx| {
            app.write_preference(false, "editor.dropIntoEditor.enabled", json!(value), cx)
                .unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    set(cx, false);
    assert!(!guest.enter(first));
    guest.leave();
    set(cx, true);
    assert!(guest.enter(first));
    guest.leave();
    view.read_with(cx, |app, _| assert_eq!(text(app), NOTES));

    // Files of another program open, or go into a folder.
    let from = outside.join("from \u{e9}.txt");
    let files = Load::Files(vec![from.clone()]);
    let guest = check::Guest::new(&files, handle, cx);
    assert!(guest.enter(second));
    draw(cx, "");
    assert!(guest.over(second));
    draw(cx, "system-drag-files");
    assert!(guest.drop(second));
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&*from));
    assert!(!cx.update(|cx| cx.has_active_drag()));
    let folder = row(cx, "deep");
    assert!(guest.enter(folder));
    draw(cx, "");
    assert!(guest.over(folder));
    draw(cx, "");
    assert!(guest.drop(folder));
    let copy = base.join("deep").join("from \u{e9}.txt");
    wait_for!(|_: &Workbench, _: &App| copy.is_file());
    assert!(from.is_file());

    // What leaves the window goes to other programs. The checks end that at
    // once.
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let to = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseMoveEvent {
            position,
            pressed_button: Some(left),
            modifiers,
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let press = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseMoveEvent {
            position,
            modifiers,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseMove(event));
        let event = MouseDownEvent {
            position,
            modifiers,
            button: left,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let release = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseUpEvent {
            position,
            button: left,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(event));
    };
    // Beside all screens, so that no other window of the app is there.
    let away = point(px(-9000.), px(300.));
    macro_rules! drags_out {
        ($from:expr, $keys:expr, $load:expr) => {
            let from = $from;
            press(cx, from, none);
            to(cx, from + point(px(6.), px(2.)), $keys);
            to(cx, from + point(px(12.), px(4.)), $keys);
            assert_eq!(check::left(), None);
            to(cx, away, $keys);
            let mut last = None;
            wait_for!(|_: &Workbench, cx: &App| {
                last = last.take().or_else(check::left);
                last.is_some() && !check::is_out() && !cx.has_active_drag()
            });
            assert_eq!(last, Some($load));
        };
    }
    let paths = |names: &[&str]| Load::Files(names.iter().map(|name| base.join(name)).collect());
    // Files are the work of GPUI on macOS.
    if cfg!(windows) {
        drags_out!(row(cx, "page.md"), none, paths(&["page.md"]));
        for name in ["page.md", "deep", "rows.txt"] {
            let place = row(cx, name);
            let keys = match name {
                "page.md" => none,
                _ => Modifiers::control(),
            };
            press(cx, place, keys);
            release(cx, place, keys);
        }
        drags_out!(
            row(cx, "rows.txt"),
            none,
            paths(&["deep", "page.md", "rows.txt"])
        );
        for name in ["page.md", "deep", "rows.txt"] {
            assert!(base.join(name).exists());
        }
        // A tab opens a window there, or goes as a file if Alt says that.
        open(cx, "notes.txt");
        let tab = view.read_with(cx, |app, _| {
            let slot = app
                .groups
                .indices(0)
                .iter()
                .position(|&ix| ix == app.active);
            let area = app.groups.scroll(0).bounds_for_item(slot.unwrap()).unwrap();
            area.center()
        });
        let alt = Modifiers::alt();
        press(cx, tab, none);
        to(cx, tab + point(px(6.), px(2.)), none);
        to(cx, away, none);
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        assert_eq!(check::left(), None);
        to(cx, tab, none);
        release(cx, tab, none);
        drags_out!(tab, alt, paths(&["notes.txt"]));
        cx.update(|cx| assert_eq!(cx.windows().len(), 1));
    } else {
        open(cx, "notes.txt");
    }

    // Text leaves a copy, and stays where it is.
    let notes = editor(cx);
    notes.update(cx, |state, cx| {
        state.set_selections(vec![(6..17, false)], cx);
    });
    draw(cx, "");
    let from = letter(cx, &notes, 13);
    press(cx, from, none);
    to(cx, from + point(px(6.), px(0.)), none);
    assert_eq!(check::left(), None);
    to(cx, away, none);
    let mut last = None;
    wait_for!(|_: &Workbench, _: &App| {
        last = last.take().or_else(check::left);
        last.is_some() && !check::is_out()
    });
    assert_eq!(last, Some(words("line\nsecond")));
    view.read_with(cx, |app, _| assert_eq!(text(app), NOTES));
    // The gesture is over.
    let start = letter(cx, &notes, 2);
    to(cx, start, none);
    draw(cx, "system-drag-after");
    assert_eq!(caret(cx, &notes), 6..17);

    // On macOS, text that comes back goes on as before: it moves.
    #[cfg(target_os = "macos")]
    {
        check::stay();
        let from = letter(cx, &notes, 13);
        press(cx, from, none);
        to(cx, from + point(px(6.), px(0.)), none);
        to(cx, away, none);
        assert!(check::is_out());
        assert_eq!(check::left(), Some(words("line\nsecond")));
        // GPUI repeats an old place, which means nothing now.
        to(cx, from, none);
        let start = letter(cx, &notes, 0);
        let own = check::Guest::own(handle, cx);
        assert!(own.enter(start));
        assert!(own.drop(start));
        check::end();
        let moved = "line\nsecondfirst  line\n";
        wait_for!(|app: &Workbench, _: &App| text(app) == moved);
        assert!(!check::is_out());
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| text(app) == NOTES);
    }

    // A window of its own takes text as well.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("workbench.action.moveEditorToNewWindow"), w, cx)
        })
        .unwrap();
    wait_for!(|_: &Workbench, cx: &App| cx.windows().len() == 2);
    let other = cx.update(|cx| cx.windows().into_iter().find(|one| *one != handle));
    let other = other.unwrap();
    picture(cx, other, "");
    picture(cx, other, "");
    let guest = check::Guest::new(&words("new "), other, cx);
    let place = letter(cx, &notes, 11);
    assert!(guest.enter(place));
    picture(cx, other, "system-drag-window");
    assert!(guest.drop(place));
    let dropped = NOTES.replace("second", "new second");
    wait_for!(|app: &Workbench, _: &App| text(app) == dropped);

    println!(
        "Verified text, links and files that other programs drop into editors and folders, and files, tabs and text that leave the window for them."
    );
}
