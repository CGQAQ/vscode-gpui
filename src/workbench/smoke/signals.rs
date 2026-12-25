//! Sounds and texts for a screen reader. Nothing is played here: the player
//! only notes the names of the sounds.
use super::*;
use gpui::AsyncApp;

const TEXT: &str = "start {\n  one\n  two\n}\nbad\nodd\nlast\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("signals");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.steps"), TEXT).unwrap();
    fs::write(base.join("other.steps"), format!("first\n{TEXT}")).unwrap();
    fs::write(base.join("book.cells"), "").unwrap();
    let extension = root.with_file_name("signals-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"signals","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "languages":[{"id":"steps","extensions":[".steps"]}],
            "notebooks":[{"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}]
        }}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const vscode = require('vscode');
const { commands, languages, notebooks, window, workspace, CodeAction, CodeActionKind, Diagnostic, DiagnosticSeverity,
  EventEmitter, FoldingRange, InlineCompletionItem, NotebookCellData, NotebookCellKind, NotebookData, Range, TextEdit,
  Uri, WorkspaceEdit } = vscode;
exports.activate = context => {
  const problems = languages.createDiagnosticCollection('signals');
  const check = doc => {
    if (doc.languageId !== 'steps') return;
    const found = [];
    for (let line = 0; line < doc.lineCount; line++) {
      const text = doc.lineAt(line).text;
      if (text === 'bad') found.push(new Diagnostic(new Range(line, 1, line, 3), 'Bad', DiagnosticSeverity.Error));
      if (text === 'odd') found.push(new Diagnostic(new Range(line, 0, line, 3), 'Odd', DiagnosticSeverity.Warning));
    }
    problems.set(doc.uri, found);
  };
  workspace.textDocuments.forEach(check);
  const written = new EventEmitter();
  const controller = notebooks.createNotebookController('cells', 'cells', 'Cells');
  controller.executeHandler = cells => {
    for (const cell of cells) {
      const run = controller.createNotebookCellExecution(cell);
      run.start(Date.now());
      run.end(cell.document.getText() !== 'fail', Date.now());
    }
  };
  context.subscriptions.push(problems, written, controller,
    workspace.onDidOpenTextDocument(check),
    workspace.onDidChangeTextDocument(event => check(event.document)),
    languages.registerFoldingRangeProvider('steps', { provideFoldingRanges: () => [new FoldingRange(0, 2)] }),
    languages.registerDocumentFormattingEditProvider('steps', {
      provideDocumentFormattingEdits: doc => [TextEdit.insert(doc.lineAt(doc.lineCount - 1).range.end, '!')],
    }),
    languages.registerCodeActionsProvider('steps', {
      provideCodeActions(doc, range) {
        const action = new CodeAction('Repair', CodeActionKind.QuickFix);
        action.edit = new WorkspaceEdit();
        action.edit.insert(doc.uri, doc.lineAt(doc.lineCount - 1).range.end, '?');
        return [action];
      },
    }),
    languages.registerInlineCompletionItemProvider('steps', {
      provideInlineCompletionItems: (doc, position) =>
        doc.lineAt(position).text === 'last' ? [new InlineCompletionItem('last and more', doc.lineAt(position).range)] : [],
    }),
    workspace.registerNotebookSerializer('cells', {
      deserializeNotebook: () => new NotebookData(
        ['fine', 'fail'].map(text => new NotebookCellData(NotebookCellKind.Code, text, 'steps'))),
      serializeNotebook: () => Buffer.from(''),
    }),
    commands.registerCommand('signals.shell', () => window.createTerminal({ name: 'Shell',
      pty: { onDidWrite: written.event, open() {}, close() {}, handleInput() {} } }).show()),
    commands.registerCommand('signals.compare', () => commands.executeCommand('vscode.diff',
      ...['main', 'other'].map(name => Uri.joinPath(workspace.workspaceFolders[0].uri, name + '.steps')), 'Steps')),
    commands.registerCommand('signals.wait', () => window.withProgress({ location: 10, title: 'Waiting' },
      () => new Promise(done => setTimeout(done, 3600)))));
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.steps").into()],
        extensions: vec![extension],
    }
}

/// Ask for the accessibility tree as a screen reader does.
#[cfg(windows)]
pub(super) fn ask_for_tree(w: &Window) {
    use ::windows::Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::{SendMessageW, WM_GETOBJECT},
    };
    let window = crate::webview::handle(w).unwrap().0 as isize;
    // The window answers in its own thread, which must not wait here.
    std::thread::spawn(move || unsafe {
        SendMessageW(
            HWND(window as *mut _),
            WM_GETOBJECT,
            Some(WPARAM(0)),
            Some(LPARAM(-25)),
        );
    });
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
    let base = root.with_file_name("signals");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let task = |cx: &mut AsyncApp, event: Value| {
        let event = serde_json::from_value(event).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.task_event(event, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let debugger = |cx: &mut AsyncApp, status: &str, reason: &str| {
        let update = json!({"kind":"state", "exception":null, "name":"Steps", "status":status, "reason":reason});
        let update = serde_json::from_value(update).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.handle_debug(update, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        draw(cx, "");
    };
    let rest = async |cx: &mut AsyncApp, time: u64| {
        let timer = cx.background_executor().timer(Duration::from_millis(time));
        timer.await;
        draw(cx, "");
    };
    // Only the texts of signals count here.
    let is_signal = |text: &String| {
        let others = ["Added breakpoint", "Removed breakpoint", "Screen Reader"];
        !others.iter().any(|start| text.starts_with(start))
    };
    // The sounds and texts since the last look, once there are enough.
    let heard = async |cx: &mut AsyncApp, step: u32, sounds: &[&str], texts: &[&str]| {
        let mut found = (vec![], vec![]);
        for _ in 0..200 {
            view.update(cx, |app, _| {
                found.0.extend(app.signals.heard());
                found
                    .1
                    .extend(app.signals.said().into_iter().filter(is_signal));
            });
            if found.0.len() >= sounds.len() && found.1.len() >= texts.len() {
                break;
            }
            rest(cx, 40).await;
        }
        rest(cx, 60).await;
        view.update(cx, |app, _| {
            found.0.extend(app.signals.heard());
            found
                .1
                .extend(app.signals.said().into_iter().filter(is_signal));
            app.signals.quiet();
        });
        assert_eq!(found.0, sounds, "line {step}: {:?}", found.1);
        assert_eq!(found.1, texts, "line {step}");
    };
    let place = |cx: &mut AsyncApp, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let at = Pos { line, character };
                app.focus_editor(w, cx);
                app.set_selection(app.active, at, at, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let is_shown = |title: &'static str| {
        move |app: &Workbench, _: &App| {
            let tab = app.front_tab();
            tab.is_some_and(|tab| tab.title().contains(title))
        }
    };

    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.signals") && app.active_path().is_some() && app.problems.len() == 2
    });
    draw(cx, "");

    // Only the signals count here, not the hints about help.
    for name in [
        "terminal",
        "diffEditor",
        "diffEditorActive",
        "notebook",
        "keybindingsEditor",
        "emptyEditorHint",
        "hover",
    ] {
        set(cx, &format!("accessibility.verbosity.{name}"), json!(false));
    }
    let suggested = "editor.screenReaderAnnounceInlineSuggestion";
    set(cx, suggested, json!(false));

    // Without a screen reader everything is quiet, and one sound can be on.
    place(cx, 4, 0);
    press(cx, &["down", "right"]);
    heard(cx, line!(), &[], &[]).await;
    let error = "accessibility.signals.positionHasError";
    set(cx, error, json!({"sound":"on"}));
    place(cx, 6, 0);
    place(cx, 4, 2);
    heard(cx, line!(), &["error"], &[]).await;
    set(cx, error, json!({}));

    // With one, each line tells what it has, and each place what is there.
    place(cx, 6, 0);
    press(cx, &["shift-alt-f1"]);
    view.read_with(cx, |app, _| {
        let setting = app.settings.get(signals::READER, "");
        assert_eq!(setting, "on");
    });
    press(cx, &["up"]);
    heard(cx, line!(), &["warning"], &["Warning on Line", "Warning"]).await;
    press(cx, &["up"]);
    heard(cx, line!(), &["error"], &["Error on Line"]).await;
    press(cx, &["right"]);
    rest(cx, 400).await;
    press(cx, &["right"]);
    rest(cx, 400).await;
    heard(cx, line!(), &["error", "error"], &["Error", "Error"]).await;

    // A sound can be off while the text stays.
    set(cx, error, json!({"sound":"off"}));
    press(cx, &["left"]);
    heard(cx, line!(), &[], &["Error"]).await;
    set(cx, error, json!({}));

    // Someone who moves on in time hears nothing of the line in between.
    let wait = "accessibility.signalOptions.debouncePositionChanges";
    set(cx, wait, json!(true));
    let delays = "accessibility.signalOptions.experimental.delays.general";
    set(cx, delays, json!({"sound":300, "announcement":500}));
    place(cx, 6, 0);
    press(cx, &["up", "up"]);
    heard(cx, line!(), &["error"], &["Error on Line"]).await;
    set(cx, wait, json!(false));

    // Lines that are folded away, and a breakpoint that appears.
    place(cx, 0, 0);
    command(cx, "editor.fold");
    heard(cx, line!(), &["foldedAreas"], &["Folded"]).await;
    set(cx, "debug.allowBreakpointsEverywhere", json!(true));
    place(cx, 6, 0);
    press(cx, &["f9"]);
    heard(cx, line!(), &["break"], &["Breakpoint"]).await;
    press(cx, &["f9"]);

    // Typing an error away and back. The line was told before.
    place(cx, 4, 3);
    heard(cx, line!(), &["error"], &["Error on Line", "Error"]).await;
    press(cx, &["x"]);
    wait_for!(|app: &Workbench, _: &App| app.problems.len() == 1);
    draw(cx, "");
    press(cx, &["backspace"]);
    wait_for!(|app: &Workbench, _: &App| app.problems.len() == 2);
    heard(cx, line!(), &["error"], &["Error"]).await;

    // An inline suggestion.
    place(cx, 6, 4);
    command(cx, "inline.trigger");
    heard(cx, line!(), &["quickFixes"], &[]).await;
    press(cx, &["escape"]);

    // The list plays each sound and saves which ones the user wants.
    // The rows themselves are said too.
    command(cx, "signals.sounds.help");
    let first = "Breakpoint on Line, checked, 1 of 27";
    heard(cx, line!(), &["break"], &[first]).await;
    draw(cx, "signal-sounds");
    view.read_with(cx, |app, _| {
        let titles: Vec<_> = app.choices.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles.len(), 27);
        assert_eq!(titles[..2], ["Breakpoint on Line", "Clear"]);
        assert!(titles.contains(&"Save (never)"));
        assert_eq!(app.picker.as_ref().unwrap().checked().unwrap().len(), 25);
    });
    press(cx, &["down"]);
    heard(cx, line!(), &["clear"], &["Clear, checked, 2 of 27"]).await;
    let typed = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let toggle = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.toggle_choice(app.selected, w, cx))
            .unwrap();
    };
    typed(cx, "save");
    toggle(cx);
    typed(cx, "clear");
    toggle(cx);
    let rows = [
        "Save (never), not checked, 1 of 1",
        "Clear, checked, 1 of 1",
        "Clear, not checked, 1 of 1",
    ];
    heard(cx, line!(), &["save", "clear"], &rows).await;
    press(cx, &["enter"]);
    view.read_with(cx, |app, _| {
        let value = |name: &str| {
            app.settings
                .get(&format!("accessibility.signals.{name}"), "")
        };
        assert_eq!(
            *value("save"),
            json!({"sound":"userGesture", "announcement":"never"})
        );
        assert_eq!(
            *value("clear"),
            json!({"sound":"off", "announcement":"auto"})
        );
        assert_eq!(*value("progress"), Value::Null);
    });
    command(cx, "accessibility.announcement.help");
    draw(cx, "signal-announcements");
    typed(cx, "save");
    toggle(cx);
    press(cx, &["enter"]);
    let rows = [
        "Breakpoint on Line, checked, 1 of 21",
        "Save (never), not checked, 1 of 1",
        "Save (never), checked, 1 of 1",
    ];
    heard(cx, line!(), &[], &rows).await;

    // Saving and formatting, only when the user does it.
    let format = "accessibility.signals.format";
    set(cx, format, json!({"sound":"userGesture"}));
    command(cx, "format");
    heard(cx, line!(), &["format"], &[]).await;
    press(cx, &["cmd-s"]);
    heard(cx, line!(), &["save"], &["Save"]).await;
    set(cx, "editor.formatOnSave", json!(true));
    // The extension host reads the setting a little later.
    rest(cx, 1000).await;
    place(cx, 6, 0);
    press(cx, &["y", "cmd-s"]);
    heard(cx, line!(), &["save"], &["Save"]).await;
    set(cx, format, json!({"sound":"always"}));
    press(cx, &["y", "cmd-s"]);
    heard(cx, line!(), &["format", "save"], &["Save"]).await;
    set(cx, "editor.formatOnSave", json!(false));

    // A code action, a second after it is done. The list has the keyboard, so
    // a screen reader follows it without a text.
    place(cx, 6, 0);
    command(cx, "codeAction");
    wait_for!(|app: &Workbench, _: &App| app.action_list.titles().contains(&"Repair"));
    press(cx, &["enter"]);
    heard(
        cx,
        line!(),
        &["codeActionTriggered", "codeActionApplied"],
        &[],
    )
    .await;
    press(cx, &["cmd-s"]);
    heard(cx, line!(), &["save"], &["Save"]).await;

    // Going through the changes of a comparison, which starts at the first.
    view.read_with(cx, |app, _| app.execute("signals.compare"));
    wait_for!(is_shown("Steps"));
    rest(cx, 300).await;
    command(cx, "workbench.action.compareEditor.nextChange");
    command(cx, "workbench.action.compareEditor.nextChange");
    let first = "first, line 1, added";
    heard(
        cx,
        line!(),
        &["diffLineModified", "diffLineInserted"],
        &["last, line 8, added", first],
    )
    .await;

    // What a shell tells about its commands, and its bell.
    view.read_with(cx, |app, _| app.execute("signals.shell"));
    wait_for!(|app: &Workbench, _: &App| app.active_terminal().is_some());
    draw(cx, "");
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let ran = |command: &str, code: i32| {
        format!("\x1b]633;A\x07$ \x1b]633;B\x07{command}\r\n\x1b]633;C\x07\x1b]633;D;{code}\x07")
    };
    for (text, sound, said) in [
        (ran("make", 2), "error", "Command Failed"),
        (
            ran("ls", 0),
            "terminalCommandSucceeded",
            "Command Succeeded",
        ),
        ("\x07".to_owned(), "terminalBell", "Terminal Bell"),
    ] {
        term.update(cx, |term, cx| term.write_data(&text, cx));
        heard(cx, line!(), &[sound], &[said]).await;
    }
    command(cx, "workbench.action.terminal.clear");
    heard(cx, line!(), &[], &["Clear"]).await;

    // Cells of a notebook.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_notebook(&base.join("book.cells"), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active), Some(Tab::Notebook(book)) if book.code().count() == 2
    ));
    draw(cx, "");
    command(cx, "notebook.execute");
    heard(
        cx,
        line!(),
        &["taskCompleted", "taskFailed"],
        &["Notebook Cell Completed", "Notebook Cell Failed"],
    )
    .await;
    press(cx, &["cmd-s"]);
    heard(cx, line!(), &["save"], &["Save"]).await;

    // Tasks and the debugger, as their events arrive.
    for (code, sound, said) in [
        (0, "taskCompleted", "Task Completed"),
        (1, "taskFailed", "Task Failed"),
    ] {
        rest(cx, 1300).await;
        task(cx, json!({"op":"started","run":"a","name":"Build"}));
        task(
            cx,
            json!({"op":"ended","run":"a","code":code,"error":null,"cancelled":false}),
        );
        heard(cx, line!(), &[sound], &[said]).await;
    }
    for reason in ["step", "breakpoint"] {
        debugger(cx, "paused", reason);
    }
    heard(cx, line!(), &["break"], &["Breakpoint"]).await;
    debugger(cx, "idle", "");

    // Something that takes longer than three seconds.
    view.read_with(cx, |app, _| app.execute("signals.wait"));
    wait_for!(|app: &Workbench, _: &App| !app.progress.is_empty());
    heard(cx, line!(), &["progress"], &[]).await;
    wait_for!(|app: &Workbench, _: &App| app.progress.is_empty());

    // The texts are in the tree that a screen reader reads.
    #[cfg(windows)]
    {
        view.downgrade()
            .update_in(cx, |_, w, _| ask_for_tree(w))
            .unwrap();
        for _ in 0..100 {
            rest(cx, 40).await;
            let active = view
                .downgrade()
                .update_in(cx, |_, w, _| w.is_a11y_active())
                .unwrap();
            if active {
                break;
            }
        }
        view.update(cx, |app, cx| app.announce("Something new", cx));
        draw(cx, "");
        let tree = view
            .downgrade()
            .update_in(cx, |_, w, _| w.debug_a11y_tree_json().unwrap())
            .unwrap();
        assert!(tree.contains("Something new"), "{tree}");
    }

    // The rows in the Settings editor.
    command(cx, "workbench.action.openAccessibilitySettings");
    draw(cx, "signal-settings");
    println!(
        "Verified sounds and announcements for the cursor, saving, formatting, code actions, comparisons, terminals, notebooks, tasks, debugging and progress, their settings, delays and lists."
    );
}
