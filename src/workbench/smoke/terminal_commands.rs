//! Commands of terminals and their keys: scrolling, selections, commands the
//! shell told about, names, groups, and text that comes from an editor.
use super::{pairs_probe::*, *};
use crate::workbench::quick_access::Button;
use gpui::{AsyncApp, ClipboardItem};
use std::{cell::RefCell, rc::Rc};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("commands");
    fs::create_dir_all(base.join("inner folder")).unwrap();
    fs::write(base.join("run me.js"), "start\n").unwrap();
    let extension = root.with_file_name("terminal-commands-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"shells","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, EventEmitter } = require('vscode');
let count = 0;
exports.activate = context => {
  const written = new EventEmitter();
  context.subscriptions.push(written,
    commands.registerCommand('shells.open', () => window.createTerminal({ name: 'Shell ' + ++count,
      pty: { onDidWrite: written.event, open() {}, close() {}, handleInput() {} } }).show()),
    commands.registerCommand('shells.send', () =>
      commands.executeCommand('workbench.action.terminal.sendSequence', { text: 'from ${fileBasename}' })));
  window.showInformationMessage('ready');
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![],
        extensions: vec![extension],
        disable_extensions: false,
    }
}

/// A command as a shell with integration prints it.
fn ran(command: &str, output: &str, code: i32) -> String {
    format!(
        "\x1b]633;A\x07$ \x1b]633;B\x07{command}\r\n\x1b]633;C\x07{output}\x1b]633;D;{code}\x07"
    )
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
    let windows = cfg!(windows);
    let mac = cfg!(target_os = "macos");
    let base = root.with_file_name("commands");
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str, arg: Value| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.run_terminal_command(id, &arg, w, cx), "{id}");
            })
            .unwrap();
        draw(cx, "");
    };
    let copied = |cx: &mut AsyncApp| {
        let text = cx.update(|cx| clipboard::get(cx)?.text());
        cx.update(|cx| clipboard::put(ClipboardItem::new_string(String::new()), cx));
        text.unwrap_or_default().replace("\r\n", "\n")
    };
    let toast = |cx: &mut AsyncApp| {
        view.update(cx, |app, _| app.toast.take())
            .map(|(_, text)| text)
    };
    let typing = |cx: &mut AsyncApp, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let names = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let names = app.terminal_names().into_iter();
            names.map(|(_, name)| name).collect::<Vec<_>>()
        })
    };

    // Every terminal is an extension's, so nothing here starts a program.
    wait_for!(|app: &Workbench, _: &App| app
        .toast
        .as_ref()
        .is_some_and(|(_, text)| text == "ready"));
    let open = async |cx: &mut AsyncApp, count: usize| {
        view.read_with(cx, |app, _| app.execute("shells.open"));
        wait_until!(view, cx, |app: &Workbench, _: &App| {
            app.terminal_names().len() == count
                && app.bottom_visible
                && app.bottom == Bottom::Terminal
        });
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
        view.downgrade()
            .update_in(cx, |_, w, cx| w.focus(&term.focus_handle(cx), cx))
            .unwrap();
        draw(cx, "");
        (term, sent)
    };
    let (term, sent) = open(cx, 1).await;
    let write = |cx: &mut AsyncApp, text: &str| {
        term.update(cx, |term, cx| term.write_data(text, cx));
        draw(cx, "");
    };
    let took = || std::mem::take(&mut *sent.borrow_mut());
    let first = |cx: &mut AsyncApp| {
        let text = term.read_with(cx, |term, _| term.contents());
        text.lines().next().unwrap_or_default().to_owned()
    };
    let scrolled = |cx: &mut AsyncApp| term.read_with(cx, |term, _| term.scrolled());
    let selected = |cx: &mut AsyncApp| {
        term.read_with(cx, |term, _| term.selected_text())
            .map(|text| text.replace("\r\n", "\n"))
    };

    // Lines, pages and both ends.
    let lines: String = (1..=80).map(|n| format!("line {n}\r\n")).collect();
    write(cx, &lines);
    assert_eq!(scrolled(cx), 0);
    let [line, page, top, bottom] = if windows {
        ["ctrl-alt-pageup", "shift-pageup", "ctrl-home", "ctrl-end"]
    } else if mac {
        ["cmd-alt-pageup", "pageup", "cmd-home", "cmd-end"]
    } else {
        ["", "shift-pageup", "shift-home", "shift-end"]
    };
    if line.is_empty() {
        // On Linux the same keys select commands.
        run(cx, "workbench.action.terminal.scrollUp", Value::Null);
    } else {
        press(cx, line);
    }
    assert_eq!(scrolled(cx), 1);
    press(cx, page);
    let shown = term.read_with(cx, |term, _| term.contents().lines().count());
    assert_eq!(scrolled(cx), shown);
    run(cx, "workbench.action.terminal.scrollDownPage", Value::Null);
    assert_eq!(scrolled(cx), 1);
    press(cx, top);
    assert_eq!(first(cx), "line 1");
    // New output does not move what someone looks at.
    write(cx, "more\r\n");
    assert_eq!(first(cx), "line 1");
    press(cx, bottom);
    assert_eq!(scrolled(cx), 0);
    assert_eq!(took(), "", "these keys are not for the shell");
    write(cx, "\x1b[?1049h");
    press(cx, if mac { page } else { top });
    assert_ne!(took(), "", "a program with the whole screen gets them");
    write(cx, "\x1b[?1049l");

    // From command to command, and what they printed.
    let [up, more, clear, copy] = if mac {
        ["cmd-up", "cmd-shift-up", "cmd-k", "cmd-c"]
    } else if windows {
        ["ctrl-up", "ctrl-shift-up", "", "ctrl-c"]
    } else {
        ["ctrl-up", "ctrl-shift-up", "", "ctrl-shift-c"]
    };
    write(cx, "\x1b]633;P;Cwd=/work\x07");
    write(cx, &ran("make", &"built\r\n".repeat(30), 0));
    write(cx, "\x1b]633;P;Cwd=/tmp\x07");
    write(cx, &ran("cat  notes", "one\r\ntwo\r\n", 2));
    write(cx, "\x1b]633;A\x07$ \x1b]633;B\x07");
    press(cx, up);
    draw(cx, "terminal-command-mark");
    press(cx, more);
    assert!(selected(cx).unwrap().starts_with("$ make\nbuilt\n"));
    draw(cx, "terminal-command-selection");
    press(cx, copy);
    assert!(copied(cx).ends_with("built"));
    if windows {
        assert_eq!(selected(cx), None);
        press(cx, copy);
        assert_eq!(took(), "\x03", "without a selection it interrupts");
    } else {
        assert!(selected(cx).is_some());
        press(cx, "ctrl-c");
        assert_eq!((selected(cx), took()), (None, "\x03".into()));
    }
    let id = "workbench.action.terminal.copyLastCommand";
    run(cx, id, Value::Null);
    assert_eq!(copied(cx), "cat  notes");
    let id = "workbench.action.terminal.copyLastCommandOutput";
    run(cx, id, Value::Null);
    assert_eq!(copied(cx), "one\ntwo\n");
    let id = "workbench.action.terminal.copyLastCommandAndLastCommandOutput";
    run(cx, id, Value::Null);
    assert_eq!(copied(cx), "cat  notes\none\ntwo\n");

    // A list of commands and one of folders.
    press(cx, "ctrl-alt-r");
    let titles = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.choices.iter();
            rows.map(|row| (row.title.clone(), row.detail.clone()))
                .collect::<Vec<_>>()
        })
    };
    let row = |title: &str, detail: &str| (title.to_owned(), detail.to_owned());
    assert_eq!(
        titles(cx),
        [row("cat  notes", "/tmp exitCode: 2"), row("make", "/work")]
    );
    draw(cx, "terminal-recent-commands");
    // The terminal shows the command of the row, and goes back after it.
    let before = scrolled(cx);
    press(cx, "down");
    assert!(scrolled(cx) > before);
    let text = term.read_with(cx, |term, _| term.contents());
    assert!(text.contains("$ make"), "{text}");
    draw(cx, "terminal-recent-shown");
    press(cx, "escape");
    assert_eq!(scrolled(cx), before);
    press(cx, "ctrl-alt-r");
    press(cx, "down");
    press(cx, "alt-enter");
    assert_eq!(took(), "make");
    assert_eq!(scrolled(cx), 0);
    // What a command printed opens behind the list.
    press(cx, "ctrl-alt-r");
    let tap = |cx: &mut AsyncApp, row: usize, button: Button| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let buttons = app.quick_buttons(&app.choices[row]);
                assert!(buttons.contains(&button), "{buttons:?}");
                app.press_quick_button(row, button, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    tap(cx, 0, Button::Output);
    wait_for!(|app: &Workbench, _: &App| {
        let tab = app.tabs.get(app.active);
        matches!(tab, Some(Tab::Virtual(doc)) if doc.text.as_ref() == "one\ntwo\n")
    });
    view.read_with(cx, |app, _| {
        let title = app.tabs[app.active].title().to_string();
        assert!(title.starts_with("cat  notes... "), "{title}");
        assert!(app.picks_recent_command());
    });
    draw(cx, "terminal-recent-output");
    // The first letters of words only fit when asked for.
    typing(cx, "cn");
    assert_eq!(titles(cx), []);
    view.update(cx, |app, cx| app.toggle_loose_runs(cx));
    assert_eq!(titles(cx), [row("cat  notes", "/tmp exitCode: 2")]);
    draw(cx, "terminal-recent-loose");
    press(cx, "escape");
    press(cx, "ctrl-alt-r");
    press(cx, "enter");
    assert_eq!(took(), "cat  notes\r");
    let id = "workbench.action.terminal.goToRecentDirectory";
    run(cx, id, Value::Null);
    assert_eq!(titles(cx), [row("/tmp", ""), row("/work", "")]);
    press(cx, "escape");
    let focused = view
        .downgrade()
        .update_in(cx, |_, w, cx| term.focus_handle(cx).is_focused(w))
        .unwrap();
    assert!(focused, "the terminal has the keyboard again");

    // Editing keys, sequences and the clipboard.
    let word = if mac {
        "alt-backspace"
    } else {
        "ctrl-backspace"
    };
    press(cx, word);
    assert_eq!(took(), "\x17");
    press(cx, "alt-up");
    assert_eq!(took(), "\x1b[1;5A");
    let id = "workbench.action.terminal.sendSequence";
    run(cx, id, json!({"text": "a\n"}));
    assert_eq!(took(), "a\r");
    run(cx, id, Value::Null);
    typing(cx, r"b\x1b\r");
    press(cx, "enter");
    assert_eq!(took(), "b\x1b\r");
    cx.update(|cx| clipboard::put(ClipboardItem::new_string("pasted".into()), cx));
    press(cx, if mac { "cmd-v" } else { "ctrl-shift-v" });
    assert_eq!(took(), "pasted");
    run(cx, "workbench.action.terminal.selectAll", Value::Null);
    assert!(selected(cx).unwrap().contains("line 5\n"));
    press(cx, "escape");
    assert_eq!(selected(cx), None);
    if clear.is_empty() {
        run(cx, "workbench.action.terminal.clear", Value::Null);
    } else {
        press(cx, clear);
    }
    let text = term.read_with(cx, |term, _| term.contents());
    assert_eq!(text.trim_end(), "$");
    press(cx, top);
    assert_eq!(scrolled(cx), 0, "nothing is left above");

    // Text and files from an editor, which keeps the keyboard.
    let path = base.join("run me.js");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("run me.js")));
    draw(cx, "");
    let target = view.read_with(cx, |app, _| editor(app).clone());
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            w.focus(&target.focus_handle(cx), cx);
            let (text, ranges) = parse("  on|e\ntwo\n");
            target.update(cx, |state, cx| {
                state.replace_all(text, w, cx);
                state.set_selections(ranges, cx);
            });
        })
        .unwrap();
    run(cx, "workbench.action.terminal.runSelectedText", Value::Null);
    assert_eq!(took(), "one\r");
    run(cx, "workbench.action.terminal.runActiveFile", Value::Null);
    let file = took();
    assert!(file.contains("run me.js") && file.ends_with("\r"), "{file}");
    let focused = view
        .downgrade()
        .update_in(cx, |_, w, cx| target.focus_handle(cx).is_focused(w))
        .unwrap();
    assert!(focused);
    view.read_with(cx, |app, _| app.execute("shells.send"));
    for _ in 0..40 {
        if !sent.borrow().is_empty() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
    assert_eq!(took(), "from run me.js");

    // Names, groups and panes.
    let (other, _) = open(cx, 2).await;
    run(cx, "workbench.action.terminal.rename", Value::Null);
    typing(cx, "Server");
    press(cx, "enter");
    assert_eq!(names(cx), ["1: Shell 1", "2: Server"]);
    run(
        cx,
        "workbench.action.terminal.renameWithArg",
        json!({"name": "Web"}),
    );
    assert_eq!(names(cx)[1], "2: Web");
    let active =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    press(cx, if mac { "cmd-shift-]" } else { "ctrl-pagedown" });
    assert_eq!(active(cx), term);
    run(cx, "workbench.action.terminal.focusAtIndex2", Value::Null);
    assert_eq!(active(cx), other);
    run(cx, "workbench.action.terminal.join", Value::Null);
    assert_eq!(titles(cx), [row("Shell 1", "")]);
    press(cx, "enter");
    assert_eq!(names(cx), ["1.1: Web", "1.2: Shell 1"]);
    let width = |cx: &mut AsyncApp| other.read_with(cx, |term, _| term.area().size.width);
    let before = width(cx);
    let id = "workbench.action.terminal.resizePaneRight";
    run(cx, id, Value::Null);
    draw(cx, "terminal-groups");
    let cell = other.read_with(cx, |term, _| term.cell().width);
    let grown = f32::from(width(cx) - before);
    assert!((grown - f32::from(cell) * 4.).abs() < 2., "{grown}");
    let height = |cx: &mut AsyncApp| other.read_with(cx, |term, _| term.area().size.height);
    let before = height(cx);
    run(cx, "workbench.action.terminal.resizePaneUp", Value::Null);
    assert!(height(cx) > before);
    toast(cx);
    run(cx, "workbench.action.terminal.join", Value::Null);
    assert_eq!(toast(cx).unwrap(), "All terminals are joined already");
    run(cx, "workbench.action.terminal.relaunch", Value::Null);
    assert!(toast(cx).unwrap().starts_with("Only shells"));
    run(cx, "workbench.action.terminal.killAll", Value::Null);
    wait_for!(|app: &Workbench, _: &App| app.terminal_names().is_empty());

    // The commands are still there in the next terminal.
    open(cx, 1).await;
    press(cx, "ctrl-alt-r");
    assert_eq!(titles(cx), [row("cat  notes", ""), row("make", "")]);
    let group = view.read_with(cx, |app, _| app.choices[0].group.clone());
    assert_eq!(group.as_deref(), Some("previous session"));
    // One can be on top of the list, and another one gone.
    let groups = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.choices.iter();
            rows.map(|row| (row.title.clone(), row.group.clone().unwrap_or_default()))
                .map(|(title, group)| format!("{group}:{title}"))
                .collect::<Vec<_>>()
        })
    };
    let written = async |cx: &mut AsyncApp| {
        let time = Duration::from_millis(300);
        cx.background_executor().timer(time).await;
    };
    tap(cx, 1, Button::Pin);
    let all = ["pinned:make", "previous session:cat  notes", ":make"];
    assert_eq!(groups(cx), all);
    view.read_with(cx, |app, _| assert_eq!(app.selected, 1));
    draw(cx, "terminal-recent-pinned");
    written(cx).await;
    press(cx, "escape");
    press(cx, "ctrl-alt-r");
    assert_eq!(groups(cx), all);
    typing(cx, "A");
    assert_eq!(groups(cx), all[1..]);
    typing(cx, "");
    tap(cx, 1, Button::Forget);
    assert_eq!(groups(cx), ["pinned:make", "previous session:make"]);
    written(cx).await;
    press(cx, "escape");
    let id = "workbench.action.terminal.clearPreviousSessionHistory";
    run(cx, id, Value::Null);
    press(cx, "ctrl-alt-r");
    assert_eq!(groups(cx), ["pinned:make"]);
    tap(cx, 0, Button::Unpin);
    assert_eq!(groups(cx), [""; 0]);
    written(cx).await;
    press(cx, "escape");
    press(cx, "ctrl-alt-r");
    assert!(toast(cx).unwrap().starts_with("No commands to show"));
    run(cx, "workbench.action.terminal.killAll", Value::Null);
    wait_for!(|app: &Workbench, _: &App| app.terminal_names().is_empty());

    // A real shell in another folder. Its prompt names the folder on Windows.
    let id = "workbench.action.terminal.newWithCwd";
    run(cx, id, json!({"cwd": "${workspaceFolder}/inner folder"}));
    let shell = active(cx);
    let ready = async |cx: &mut AsyncApp| {
        for _ in 0..200 {
            draw(cx, "");
            let (pid, text) = shell.read_with(cx, |term, _| (term.pid(), term.contents()));
            if pid.is_some() && text.contains(if windows { "inner folder" } else { "" }) {
                return pid;
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        let text = shell.read_with(cx, |term, _| (term.pid(), term.contents()));
        panic!("the shell has no prompt: {text:?}");
    };
    let before = ready(cx).await;
    run(cx, "workbench.action.terminal.relaunch", Value::Null);
    assert_ne!(ready(cx).await, before);
    run(cx, "workbench.action.terminal.killAll", Value::Null);
    wait_for!(|app: &Workbench, _: &App| app.terminal_names().is_empty());
    println!(
        "Verified terminal commands that scroll, select, copy, clear, send, rename, join, resize and list what ran, with their keys."
    );
}
