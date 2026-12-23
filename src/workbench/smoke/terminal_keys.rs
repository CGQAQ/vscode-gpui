//! Which keys a shell gets, and what the mouse and the clipboard do in a
//! terminal.
use super::*;
use gpui::{
    AsyncApp, ClipboardItem, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, point, px,
};
use std::{cell::RefCell, rc::Rc};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("keys");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("notes.txt");
    fs::write(&file, "one\n").unwrap();
    let extension = root.with_file_name("terminal-keys-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"shells","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"commands":[{"command":"shells.hello","title":"Hello"}],
            "keybindings":[{"key":"ctrl+y","command":"shells.hello"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, EventEmitter } = require('vscode');
exports.activate = context => {
  const written = new EventEmitter();
  context.subscriptions.push(written,
    commands.registerCommand('shells.hello', () => window.showInformationMessage('hello')));
  window.createTerminal({ name: 'Shell',
    pty: { onDidWrite: written.event, open() {}, close() {}, handleInput() {} } }).show();
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![file.into()],
        extensions: vec![extension],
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
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let mac = cfg!(target_os = "macos");
    cx.update(answers::install);
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            let name = format!("terminal.integrated.{name}");
            app.write_preference(false, &name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.terminal_names().len() == 1
        && app.bottom_visible
        && app.bottom == Bottom::Terminal);
    draw(cx, "");
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let sent = Rc::new(RefCell::new(String::new()));
    let log = sent.clone();
    cx.update(|cx| {
        cx.subscribe(&term, move |_, event, _| {
            if let crate::terminal::TerminalEvent::Input(text) = event {
                log.borrow_mut().push_str(text);
            }
        })
        .detach();
    });
    let took = || std::mem::take(&mut *sent.borrow_mut());
    let focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, cx| w.focus(&term.focus_handle(cx), cx))
            .unwrap();
        draw(cx, "");
    };
    let listed = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.picker.is_some());
    let sidebar = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.sidebar_visible);
    let tabs = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tabs.len());
    focus(cx);

    // Keys that mean something to a shell, although the window has them too.
    if !mac {
        let (shown, open) = (sidebar(cx), tabs(cx));
        press(cx, "ctrl-b");
        press(cx, "ctrl-w");
        assert_eq!(took(), "\x02\x17");
        assert_eq!((sidebar(cx), tabs(cx)), (shown, open));
        press(cx, "ctrl-p");
        assert!(
            listed(cx) && took().is_empty(),
            "this command skips the shell"
        );
        press(cx, "escape");
        let own = json!([
            "workbench.action.toggleSidebarVisibility",
            "-workbench.action.quickOpen",
            "shells.hello"
        ]);
        press(cx, "ctrl-y");
        assert_eq!(took(), "\x19");
        set(cx, "commandsToSkipShell", own);
        press(cx, "ctrl-b");
        assert_ne!(sidebar(cx), shown);
        press(cx, "ctrl-b");
        focus(cx);
        press(cx, "ctrl-p");
        assert!(!listed(cx));
        assert_eq!(took(), "\x10");
        press(cx, "ctrl-y");
        wait_for!(|app: &Workbench, _: &App| app
            .toast
            .as_ref()
            .is_some_and(|(_, text)| text == "hello"));
        assert_eq!(took(), "");
        set(cx, "sendKeybindingsToShell", json!(true));
        press(cx, "ctrl-b");
        assert_eq!(took(), "\x02");
        press(cx, "ctrl-shift-p");
        assert!(listed(cx), "no shell knows this key");
        press(cx, "escape");
        set(cx, "sendKeybindingsToShell", json!(false));
        set(cx, "commandsToSkipShell", json!([]));

        press(cx, "ctrl-k");
        assert_eq!(took(), "");
        press(cx, "ctrl-s");
        view.read_with(cx, |app, _| assert_eq!(app.tabs.len(), open + 1));
        press(cx, "ctrl-w");
        assert_eq!(tabs(cx), open);
        focus(cx);
        set(cx, "allowChords", json!(false));
        press(cx, "ctrl-k");
        assert_eq!(took(), "\x0b");
        set(cx, "allowChords", json!(true));
    }
    press(cx, "alt-f");
    assert_eq!(took(), if mac { "f" } else { "\x1bf" });
    if mac {
        set(cx, "macOptionIsMeta", json!(true));
        press(cx, "alt-f");
        assert_eq!(took(), "\x1bf");
    }
    press(cx, "shift-f7");
    press(cx, "insert");
    assert_eq!(took(), "\x1b[18;2~\x1b[2~");

    // The mouse. Cells are counted from the first one in view.
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let at = |cx: &mut AsyncApp, row: f32, col: f32| {
        term.read_with(cx, |term, _| {
            let cell = term.cell();
            term.area().origin + point(cell.width * (col + 0.3), cell.height * (row + 0.5))
        })
    };
    let (left, middle, right) = (MouseButton::Left, MouseButton::Middle, MouseButton::Right);
    let none = Modifiers::default();
    let shift = Modifiers::shift();
    let alt = Modifiers::alt();
    let down = |cx: &mut AsyncApp, position, button, modifiers, click_count| {
        let event = MouseDownEvent {
            position,
            button,
            modifiers,
            click_count,
            first_mouse: false,
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let hover = |cx: &mut AsyncApp, position, modifiers| {
        let event = MouseMoveEvent {
            position,
            pressed_button: Some(left),
            modifiers,
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let up = |cx: &mut AsyncApp, position, button, modifiers| {
        let event = MouseUpEvent {
            position,
            button,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(event));
    };
    let click = |cx: &mut AsyncApp, (row, col), button, modifiers, count| {
        let place = at(cx, row, col);
        down(cx, place, button, modifiers, count);
        up(cx, place, button, modifiers);
    };
    let selected = |cx: &mut AsyncApp| {
        term.read_with(cx, |term, _| term.selected_text())
            .map(|text| text.replace("\r\n", "\n"))
    };
    let copied = |cx: &mut AsyncApp| {
        let text = cx.update(|cx| clipboard::get(cx)?.text());
        cx.update(|cx| clipboard::put(ClipboardItem::new_string(String::new()), cx));
        text.unwrap_or_default().replace("\r\n", "\n")
    };
    let clip = |cx: &mut AsyncApp, text: &str| {
        let item = ClipboardItem::new_string(text.into());
        cx.update(|cx| clipboard::put(item, cx));
    };
    let write = |cx: &mut AsyncApp, text: &str| {
        term.update(cx, |term, cx| term.write_data(text, cx));
        draw(cx, "");
    };
    write(cx, "alpha beta/gamma (delta)\r\none two\r\nthree\r\n$ word");
    clip(cx, "");
    click(cx, (0., 7.), left, none, 2);
    assert_eq!(selected(cx).unwrap(), "beta/gamma");
    assert_eq!(copied(cx), "");
    set(cx, "wordSeparators", json!(" /"));
    set(cx, "copyOnSelection", json!(true));
    click(cx, (0., 7.), left, none, 2);
    assert_eq!(copied(cx), "beta");
    set(cx, "copyOnSelection", json!(false));
    click(cx, (1., 2.), left, none, 3);
    assert_eq!(selected(cx).unwrap(), "one two");

    // Words stay whole while the selection grows, and Shift goes on with it.
    let (from, to) = (at(cx, 0., 1.), at(cx, 1., 1.));
    down(cx, from, left, none, 2);
    hover(cx, to, none);
    assert_eq!(selected(cx).unwrap(), "alpha beta/gamma (delta)\none");
    up(cx, to, left, none);
    click(cx, (0., 7.), left, shift, 1);
    assert_eq!(selected(cx).unwrap(), "alpha beta");
    click(cx, (0., 2.), left, none, 1);
    assert_eq!(selected(cx), None);
    click(cx, (0., 5.), left, shift, 1);
    assert_eq!(selected(cx).unwrap(), "pha");

    let (from, to) = (at(cx, 0., 1.), at(cx, 2., 4.));
    down(cx, from, left, alt, 1);
    hover(cx, to, alt);
    draw(cx, "terminal-block-selection");
    up(cx, to, left, alt);
    assert_eq!(selected(cx).unwrap(), "lph\nne\nhre");
    assert_eq!(took(), "");
    click(cx, (3., 2.), left, alt, 1);
    assert_eq!(took(), "\x1b[D".repeat(4));
    set(cx, "altClickMovesCursor", json!(false));
    click(cx, (3., 2.), left, alt, 1);
    assert_eq!(took(), "");

    // Below the terminal, the selection goes on with the lines that follow.
    let lines: String = (1..=60).map(|n| format!("\r\nline {n}")).collect();
    write(cx, &lines);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("workbench.action.terminal.scrollToTop"), w, cx)
        })
        .unwrap();
    draw(cx, "");
    let start = at(cx, 0., 0.);
    let below = term.read_with(cx, |term, _| {
        let area = term.area();
        point(area.origin.x + px(40.), area.bottom() + px(60.))
    });
    down(cx, start, left, none, 1);
    hover(cx, below, none);
    for _ in 0..60 {
        if term.read_with(cx, |term, _| term.scrolled()) == 0 {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        draw(cx, "");
    }
    up(cx, below, left, none);
    let text = selected(cx).unwrap();
    assert!(
        text.starts_with("alpha") && text.contains("line 59\n"),
        "{text}"
    );
    assert_eq!(term.read_with(cx, |term, _| term.scrolled()), 0);

    // The other buttons, and what a shell gets from the clipboard.
    set(cx, "rightClickBehavior", json!("copyPaste"));
    click(cx, (0., 2.), right, none, 1);
    assert_eq!(copied(cx), text);
    assert_eq!(selected(cx), None);
    clip(cx, "ls");
    click(cx, (0., 2.), right, none, 1);
    assert_eq!(took(), "ls");
    set(cx, "rightClickBehavior", json!("nothing"));
    click(cx, (0., 2.), right, none, 1);
    set(cx, "middleClickBehavior", json!("paste"));
    click(cx, (0., 2.), middle, none, 1);
    assert_eq!(took(), "ls");
    set(cx, "middleClickBehavior", json!("default"));
    click(cx, (0., 2.), middle, none, 1);
    assert_eq!(took(), "");

    let paste = |cx: &mut AsyncApp, text: &str| {
        clip(cx, text);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("workbench.action.terminal.paste"), w, cx)
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let question = "Are you sure you want to paste 2 lines of text into the terminal?";
    paste(cx, "ls\n");
    assert_eq!(took(), "ls");
    for (button, text) in [
        ("Cancel", ""),
        ("Paste", "a\rb"),
        ("Paste as one line", "ab"),
    ] {
        cx.update(|cx| answers::expect(cx, question, button));
        paste(cx, "a\nb");
        wait_for!(|_: &Workbench, cx: &App| answers::done(cx)
            && sent.borrow().is_empty() == text.is_empty());
        assert_eq!(took(), text, "{button}");
    }
    write(cx, "\x1b[?2004h");
    paste(cx, "a\nb");
    assert_eq!(took(), "\x1b[200~a\rb\x1b[201~");
    set(cx, "ignoreBracketedPasteMode", json!(true));
    paste(cx, "a\nb");
    assert_eq!(took(), "a\rb");
    set(cx, "enableMultiLinePasteWarning", json!("always"));
    cx.update(|cx| answers::expect(cx, question, "Paste and Don’t Ask Again"));
    paste(cx, "a\nb");
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx)
        && app
            .settings
            .get("terminal.integrated.enableMultiLinePasteWarning", "")
            == "never");
    draw(cx, "");
    paste(cx, "c\nd");
    assert_eq!(took(), "a\rbc\rd");
    cx.update(|cx| cx.reset_prompt_builder());
    println!(
        "Verified keys that go to the shell or skip it, Alt and function keys, selecting with the mouse, its other buttons, and pasting several lines."
    );
}
