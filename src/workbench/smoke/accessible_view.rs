//! The Accessible View and the help: what they show for each part of the
//! window, their keys, and where the keyboard goes afterwards.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::{EditorMode, InputModeKind};

const TEXT: &str = "word deep\nstep\nlast\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("reading");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.steps"), TEXT).unwrap();
    fs::write(base.join("other.steps"), "word deep\nstop\nlast\nmore\n").unwrap();
    fs::write(base.join("book.cells"), "").unwrap();
    let extension = root.with_file_name("reading-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"reading","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "languages":[{"id":"steps","extensions":[".steps"]}],
            "debuggers":[{"type":"steps","label":"Steps"}],
            "notebooks":[{"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}]
        }}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const vscode = require('vscode');
const { commands, comments, debug, languages, notebooks, window, workspace, CommentMode, DebugAdapterInlineImplementation,
  EventEmitter, Hover, InlineCompletionItem, MarkdownString, NotebookCellData, NotebookCellKind, NotebookCellOutput,
  NotebookCellOutputItem, NotebookData, Range, Uri, VerboseHover } = vscode;
const file = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
class Adapter {
  count = 0;
  sent = new EventEmitter();
  onDidSendMessage = this.sent.event;
  handleMessage({ seq, command }) {
    const send = message => this.sent.fire({ seq: ++this.count, ...message });
    const event = (name, body) => send({ type: 'event', event: name, body });
    send({ type: 'response', request_seq: seq, success: true, command,
      body: { supportsConfigurationDoneRequest: true, threads: [] } });
    if (command === 'initialize') event('initialized');
    if (command === 'configurationDone') {
      event('output', { category: 'stdout', output: 'first line\n' });
      event('output', { category: 'stdout', output: 'second line\n' });
    }
    if (command === 'disconnect' || command === 'terminate') event('terminated');
  }
  dispose() {}
}
exports.activate = context => {
  const written = new EventEmitter();
  const controller = notebooks.createNotebookController('cells', 'cells', 'Cells');
  controller.executeHandler = async cells => {
    for (const cell of cells) {
      const run = controller.createNotebookCellExecution(cell);
      run.start(Date.now());
      await run.replaceOutput(new NotebookCellOutput([NotebookCellOutputItem.text('result of ' + cell.document.getText())]));
      run.end(true, Date.now());
    }
  };
  const review = comments.createCommentController('reading', 'Reading');
  const verbose = (level, range) => new VerboseHover('level ' + level, range, level < 2, level > 0);
  context.subscriptions.push(written, controller, review,
    languages.registerHoverProvider('steps', {
      provideHover(doc, position, token, context) {
        const range = doc.getWordRangeAtPosition(position);
        const word = doc.getText(range);
        if (word === 'word') return new Hover(new MarkdownString('# Word\n\nA **bold** word, see [docs](https://example.com/a).'));
        if (word === 'step') return new Hover(new MarkdownString(
          'First.\n\n```js\none();\ntwo();\n```\n\nThen.\n\n```js\nthree();\n```\n\nLast.'));
        if (word !== 'deep') return;
        const before = context?.previousHover?.contents[0];
        return verbose(before ? Number((before.value ?? before).at(-1)) + (context.verbosityDelta ?? 0) : 0, range);
      },
    }),
    languages.registerInlineCompletionItemProvider('steps', {
      provideInlineCompletionItems: (doc, position) => doc.lineAt(position).text === 'last'
        ? ['last one', 'last two'].map(text => new InlineCompletionItem(text, doc.lineAt(position).range)) : [],
    }),
    workspace.registerNotebookSerializer('cells', {
      deserializeNotebook: () => new NotebookData(
        ['one', 'two'].map(text => new NotebookCellData(NotebookCellKind.Code, text, 'steps'))),
      serializeNotebook: () => Buffer.from(''),
    }),
    debug.registerDebugAdapterDescriptorFactory('steps', {
      createDebugAdapterDescriptor: () => new DebugAdapterInlineImplementation(new Adapter()),
    }),
    commands.registerCommand('reading.debug', () => debug.startDebugging(undefined, { type: 'steps', name: 'Steps', request: 'launch' })),
    commands.registerCommand('reading.review', () => {
      const note = (name, body) => ({ author: { name }, body, mode: CommentMode.Preview });
      const thread = review.createCommentThread(file('main.steps'), new Range(1, 0, 1, 4),
        [note('Ada', new MarkdownString('Is this **right**?')), note('Bob', 'Yes.')]);
      thread.collapsibleState = 1;
    }),
    commands.registerCommand('reading.shell', () => window.createTerminal({ name: 'Shell',
      pty: { onDidWrite: written.event, open() {}, close() {}, handleInput() {} } }).show()),
    commands.registerCommand('reading.compare', () => commands.executeCommand('vscode.diff',
      file('main.steps'), file('other.steps'), 'Steps')));
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.steps").into()],
        extensions: vec![extension],
    }
}

/// A command as a shell with integration prints it.
fn ran(command: &str, output: &str) -> String {
    format!("\x1b]633;A\x07$ \x1b]633;B\x07{command}\r\n\x1b]633;C\x07{output}\r\n\x1b]633;D;0\x07")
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
    let base = root.with_file_name("reading");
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
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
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
    // The title, the text and the line of the cursor. The view must have the
    // keyboard.
    let read = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let shown = app.accessible_view()?;
                let state = shown.editor.read(cx);
                assert!(shown.editor.focus_handle(cx).is_focused(w));
                let line = state.cursor_position().line;
                Some((shown.title, state.text().to_string(), line))
            })
            .unwrap()
    };
    let shows = |cx: &mut AsyncApp, title: &str, text: &str, line: u32| {
        let expected = Some((title.to_owned(), text.to_owned(), line));
        assert_eq!(read(cx), expected);
    };
    let in_editor = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap();
                editor.focus_handle(cx).is_focused(w)
            })
            .unwrap()
    };
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap();
            editor.read(cx).text().to_string()
        })
    };
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    let titles = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.choices.iter();
            rows.map(|row| row.title.to_string()).collect::<Vec<_>>()
        })
    };

    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("fixture.reading") && app.active_path().is_some()
    );
    draw(cx, "");
    let (help_key, next) = match cfg!(target_os = "macos") {
        true => ("⌥F1", "⌥]"),
        false => ("Alt+F1", "Alt+]"),
    };

    // The help of the editor has the keys. Escape leaves it, and a letter
    // leaves it without being typed.
    place(cx, 0, 1);
    press(cx, &["alt-f1"]);
    draw(cx, "accessibility-help");
    let (title, help, line) = read(cx).unwrap();
    assert_eq!((title.as_str(), line), ("Text Editor Help", 0));
    assert!(help.contains("- All commands, with their keys: "), "{help}");
    assert!(!help.contains(['{', '}']), "{help}");
    press(cx, &["escape"]);
    assert!(read(cx).is_none() && in_editor(cx));
    press(cx, &["alt-f1", "down", "x"]);
    assert!(read(cx).is_none() && in_editor(cx));
    assert_eq!(text(cx), TEXT);
    set(
        cx,
        "accessibility.accessibleView.closeOnKeyPress",
        json!(false),
    );
    press(cx, &["alt-f1", "x"]);
    assert_eq!(read(cx).unwrap().1, help);

    // More about it is on a page. A desktop check only tells its address.
    assert!(help.contains("Open a page with more about it: "), "{help}");
    press(cx, &["alt-h"]);
    view.read_with(cx, |app, _| {
        let notice = app.toast.as_ref().map(|(_, text)| text.clone());
        let notice = notice.unwrap_or_default();
        assert!(
            notice.contains("https://go.microsoft.com/fwlink/?linkid=851010"),
            "{notice}"
        );
    });
    view.update(cx, |app, _| app.toast = None);
    command(cx, "workbench.action.focusActiveEditorGroup");
    press(cx, &["alt-f1"]);

    // Its commands without a key can get one.
    press(cx, &["alt-k"]);
    let without = titles(cx);
    assert!(
        without
            .iter()
            .any(|title| title.contains("Unfold") || title.contains("Sounds")),
        "{without:?}"
    );
    press(cx, &["escape"]);
    assert_eq!(read(cx).unwrap().1, help);
    press(cx, &["alt-a", "enter"]);
    view.read_with(cx, |app, cx| {
        let Some(Tab::Shortcuts(page)) = app.tabs.get(app.active) else {
            panic!("no page with shortcuts")
        };
        assert!(page.query.read(cx).value().starts_with("@command:"));
    });
    assert!(read(cx).is_none());
    press(cx, &["alt-f1"]);
    assert_eq!(read(cx).unwrap().0, "Keyboard Shortcuts Help");
    press(cx, &["escape"]);
    command(cx, "close");

    // A hover without the signs of Markdown.
    place(cx, 0, 1);
    command(cx, "hover");
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_some());
    draw(cx, "");
    press(cx, &["alt-f2"]);
    draw(cx, "accessible-hover");
    let hover = "Word\n\nA bold word, see docs (https://example.com/a).";
    shows(cx, "Hover", hover, 0);
    press(cx, &["down", "down"]);
    shows(cx, "Hover", hover, 2);
    press(cx, &["cmd-shift-o"]);
    assert_eq!(
        titles(cx),
        ["Word", "A bold word, see docs (https://example.com/a)."]
    );
    press(cx, &["enter"]);
    shows(cx, "Hover", hover, 0);
    press(cx, &["alt-f1"]);
    assert_eq!(read(cx).unwrap().0, "Accessible View Help");
    press(cx, &["escape"]);
    shows(cx, "Hover", hover, 0);
    // The hover is still there until the next key.
    press(cx, &["escape"]);
    let hovers = |app: &Workbench, _: &App| app.hovers.card.is_some();
    assert!(in_editor(cx) && view.read_with(cx, hovers));
    press(cx, &["escape"]);
    assert!(!view.read_with(cx, hovers));

    // From one piece of code to the next, if there is any.
    let code_ways = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let context = app.accessible_context(cx).into_iter();
            let mut set = context.filter(|entry| entry.1).map(|entry| entry.0);
            (
                app.accessible_offers("editor.action.accessibleViewNextCodeBlock"),
                set.any(|name| name == "accessibleViewInCodeBlock"),
            )
        })
    };
    assert_eq!(code_ways(cx), (false, false));
    place(cx, 1, 1);
    command(cx, "hover");
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_some());
    draw(cx, "");
    press(cx, &["alt-f2"]);
    let hover = "First.\n\none();\ntwo();\n\nThen.\n\nthree();\n\nLast.";
    shows(cx, "Hover", hover, 0);
    assert_eq!(code_ways(cx), (true, false));
    press(cx, &["cmd-alt-pagedown"]);
    shows(cx, "Hover", hover, 2);
    assert_eq!(code_ways(cx), (true, true));
    press(cx, &["cmd-alt-pagedown", "cmd-alt-pagedown"]);
    shows(cx, "Hover", hover, 7);
    press(cx, &["cmd-alt-pageup"]);
    shows(cx, "Hover", hover, 2);
    press(cx, &["cmd-alt-pageup"]);
    shows(cx, "Hover", hover, 2);
    press(cx, &["escape", "escape"]);

    // An extension can say more about it.
    place(cx, 0, 6);
    command(cx, "hover");
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_some());
    draw(cx, "");
    press(cx, &["alt-f2"]);
    shows(cx, "Hover", "level 0", 0);
    command(
        cx,
        "editor.action.increaseHoverVerbosityLevelFromAccessibleView",
    );
    for _ in 0..100 {
        if read(cx).unwrap().1 == "level 1" {
            break;
        }
        let wait = cx.background_executor().timer(Duration::from_millis(40));
        wait.await;
        draw(cx, "");
    }
    shows(cx, "Hover", "level 1", 0);
    press(cx, &["escape", "escape"]);

    // Suggestions one after the other, and the one that is read is accepted.
    let offered = |app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].editor().unwrap();
        app.inline.offers(cx).is_some() && EditorMode::has_inline_completion(editor.read(cx))
    };
    place(cx, 2, 4);
    command(cx, "inline.trigger");
    wait_for!(offered);
    press(cx, &["alt-f2"]);
    shows(cx, "Inline Suggestion (1 of 2)", "last one", 0);
    press(cx, &["alt-]", "alt-]"]);
    shows(cx, "Inline Suggestion (2 of 2)", "last two", 0);
    press(cx, &["escape"]);
    assert!(in_editor(cx));
    wait_for!(offered);
    press(cx, &["alt-f2", "ctrl-/"]);
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].editor().unwrap();
        editor.read(cx).text().to_string().contains("last two")
    });
    assert!(in_editor(cx));
    press(cx, &["cmd-z"]);
    assert_eq!(text(cx), TEXT);

    // Notifications, the newest first.
    place(cx, 1, 0);
    for (level, text) in [("error", "One is broken."), ("info", "Two is done.")] {
        view.update(cx, |app, cx| app.message(level, text, cx));
    }
    draw(cx, "");
    press(cx, &["alt-f2"]);
    let (title, text, _) = read(cx).unwrap();
    assert!(title.starts_with("Notification (1 of "), "{title}");
    assert_eq!(text, "Info: Two is done.");
    press(cx, &["alt-]"]);
    assert_eq!(read(cx).unwrap().1, "Error: One is broken.");
    press(cx, &["alt-["]);
    assert_eq!(read(cx).unwrap().1, "Info: Two is done.");
    press(cx, &["escape", "escape"]);
    view.update(cx, |app, _| app.toast = None);

    // The comments of a line.
    view.read_with(cx, |app, _| app.execute("reading.review"));
    wait_for!(|app: &Workbench, _: &App| app.comments.data.threads.len() == 1);
    draw(cx, "");
    command(cx, "workbench.action.focusCommentOnCurrentLine");
    wait_for!(|app: &Workbench, _: &App| app.comments.focused.is_some());
    draw(cx, "");
    press(cx, &["alt-f2"]);
    shows(cx, "Comment on line 2 (1 of 2)", "Ada\nIs this right?", 0);
    press(cx, &["alt-]"]);
    shows(cx, "Comment on line 2 (2 of 2)", "Bob\nYes.", 0);
    press(cx, &["escape"]);

    // The output of a terminal, which grows while it is read.
    view.read_with(cx, |app, _| app.execute("reading.shell"));
    wait_for!(|app: &Workbench, _: &App| app.active_terminal().is_some());
    draw(cx, "");
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let write = |cx: &mut AsyncApp, text: &str| {
        term.update(cx, |term, cx| term.write_data(text, cx));
        draw(cx, "");
    };
    view.downgrade()
        .update_in(cx, |_, w, cx| w.focus(&term.focus_handle(cx), cx))
        .unwrap();
    write(cx, &ran("make", "one\r\ntwo"));
    write(cx, &ran("ls", "a\r\nb"));
    let output = "$ make\none\ntwo\n$ ls\na\nb";
    press(cx, &["alt-f2"]);
    draw(cx, "accessible-terminal");
    shows(cx, "Terminal", output, 5);
    press(cx, &["alt-up"]);
    shows(cx, "Terminal", output, 3);
    press(cx, &["alt-up", "alt-up"]);
    shows(cx, "Terminal", output, 0);
    press(cx, &["alt-down"]);
    shows(cx, "Terminal", output, 3);
    press(cx, &["cmd-shift-o"]);
    assert_eq!(titles(cx), ["make", "ls"]);
    press(cx, &["enter"]);
    shows(cx, "Terminal", output, 0);
    command(cx, "workbench.action.terminal.scrollToBottomAccessibleView");
    shows(cx, "Terminal", output, 5);
    let waits_for = async |cx: &mut AsyncApp, lines: usize| {
        for _ in 0..100 {
            if read(cx).is_some_and(|(_, text, _)| text.lines().count() == lines) {
                break;
            }
            let wait = cx.background_executor().timer(Duration::from_millis(40));
            wait.await;
            draw(cx, "");
        }
    };
    let more = format!("{output}\n$ cat\nc");
    command(cx, "workbench.action.terminal.scrollToTopAccessibleView");
    press(cx, &["down"]);
    write(cx, &ran("cat", "c"));
    waits_for(cx, 8).await;
    shows(cx, "Terminal", &more, 1);

    // It opens at the end, or at the line where the user was.
    let to_terminal = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, cx| assert!(term.focus_handle(cx).is_focused(w)))
            .unwrap();
    };
    press(cx, &["escape"]);
    to_terminal(cx);
    press(cx, &["alt-f2"]);
    shows(cx, "Terminal", &more, 7);
    let keep = "terminal.integrated.accessibleViewPreserveCursorPosition";
    set(cx, keep, json!(true));
    press(cx, &["up", "up", "escape", "alt-f2"]);
    shows(cx, "Terminal", &more, 5);
    press(cx, &["escape"]);
    write(cx, &ran("cd", "d"));
    let more = format!("{more}\n$ cd\nd");
    press(cx, &["alt-f2"]);
    shows(cx, "Terminal", &more, 9);
    press(cx, &["alt-up", "escape"]);
    write(cx, "e");
    set(cx, keep, json!("always"));
    press(cx, &["alt-f2"]);
    assert_eq!(read(cx).unwrap().2, 8);
    press(cx, &["escape"]);
    write(cx, "\r\n");

    // A command can open it by itself.
    set(cx, keep, json!(false));
    write(cx, &ran("quiet", "f"));
    assert!(read(cx).is_none());
    let follow = "terminal.integrated.accessibleViewFocusOnCommandExecution";
    set(cx, follow, json!(true));
    write(cx, &ran("loud", "g"));
    draw(cx, "");
    let (title, text, _) = read(cx).unwrap();
    assert!(title == "Terminal" && text.ends_with("$ loud\ng"), "{text}");
    set(cx, follow, json!(false));
    press(cx, &["escape"]);
    press(cx, &["alt-f1"]);
    assert_eq!(read(cx).unwrap().0, "Terminal Help");
    press(cx, &["escape"]);
    to_terminal(cx);
    // Only a window for a screen reader takes this key from the terminal.
    press(cx, &["cmd-up"]);
    assert!(read(cx).is_none());

    // With a screen reader the parts tell about their help.
    set(cx, signals::READER, json!("on"));
    said(cx);
    press(cx, &["cmd-up"]);
    assert_eq!(read(cx).unwrap().0, "Terminal");
    let label = view.read_with(cx, |app, _| app.accessible_view().unwrap().label);
    assert_eq!(
        label,
        format!("Terminal. Press Escape to close. Press {help_key} for help.")
    );
    press(cx, &["escape"]);
    command(cx, "workbench.action.focusActiveEditorGroup");
    said(cx);
    command(cx, "workbench.action.terminal.focus");
    assert_eq!(said(cx), [format!("Terminal. Press {help_key} for help.")]);
    press(cx, &["alt-f1", "alt-f6"]);
    let setting = |cx: &mut AsyncApp, key: &str| {
        view.read_with(cx, |app, _| app.settings.get(key, "").clone())
    };
    assert_eq!(setting(cx, "accessibility.verbosity.terminal"), false);
    let help = read(cx).unwrap().1;
    assert!(!help.contains("No more hints"), "{help}");
    press(cx, &["escape"]);
    command(cx, "workbench.action.focusActiveEditorGroup");
    said(cx);
    command(cx, "workbench.action.terminal.focus");
    assert_eq!(said(cx), Vec::<String>::new());
    view.update(cx, |app, cx| app.message("warn", "Low on paper.", cx));
    let notice = said(cx).concat();
    assert!(
        notice.starts_with("Warning: Low on paper. Press "),
        "{notice}"
    );
    view.update(cx, |app, _| app.toast = None);

    // The debug console.
    view.read_with(cx, |app, _| app.execute("reading.debug"));
    wait_for!(|app: &Workbench, _: &App| {
        let mut choices = app.choices.iter();
        app.picker.is_some() && choices.any(|row| row.title.contains("Steps"))
    });
    draw(cx, "");
    press(cx, &["enter"]);
    wait_for!(|app: &Workbench, _: &App| app
        .repl
        .output()
        .iter()
        .any(|line| line.text.contains("second")));
    command(cx, "debug.console");
    press(cx, &["alt-f2"]);
    let (title, text, line) = read(cx).unwrap();
    assert_eq!(title, "Debug Console");
    assert!(text.contains("first line\nsecond line"), "{text}");
    assert_eq!(line as usize, text.lines().count() - 1);
    press(cx, &["escape", "alt-f1"]);
    assert_eq!(read(cx).unwrap().0, "Debug Console Help");
    press(cx, &["escape"]);
    command(cx, "debug.stop");
    command(cx, "workbench.action.closePanel");

    // The changes of a comparison, which goes along.
    said(cx);
    view.read_with(cx, |app, _| app.execute("reading.compare"));
    wait_for!(|app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(..))));
    command(cx, "workbench.action.focusActiveEditorGroup");
    let hints = said(cx);
    assert!(
        hints.contains(&"This is a comparison of two texts.".to_owned()),
        "{hints:?}"
    );
    assert!(
        hints.contains(&format!("Comparison. Press {help_key} for help.")),
        "{hints:?}"
    );
    press(cx, &["alt-f2"]);
    draw(cx, "accessible-comparison");
    shows(cx, "Change at line 2 (1 of 2)", "- step\n+ stop", 0);
    let label = view.read_with(cx, |app, _| app.accessible_view().unwrap().label);
    assert!(
        label.contains(&format!("Press {next} for the next one.")),
        "{label}"
    );
    press(cx, &["alt-]"]);
    shows(cx, "Change at line 4 (2 of 2)", "+ more", 0);
    press(cx, &["escape", "alt-f2"]);
    shows(cx, "Change at line 4 (2 of 2)", "+ more", 0);
    press(cx, &["escape"]);

    // The output of the selected cell.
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
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active), Some(Tab::Notebook(book)) if book.outputs().0.len() == 2
    ));
    command(cx, "notebook.focusTop");
    press(cx, &["alt-f2"]);
    shows(cx, "Output of cell 1 (1 of 2)", "result of one", 0);
    press(cx, &["alt-]"]);
    shows(cx, "Output of cell 2 (2 of 2)", "result of two", 0);

    // The release notes have a help and can be read as a text.
    press(cx, &["escape"]);
    said(cx);
    command(cx, "update.showCurrentReleaseNotes");
    let hints = said(cx);
    let hint = format!("Release Notes. Press {help_key} for help.");
    assert!(hints.contains(&hint), "{hints:?}");
    press(cx, &["alt-f1"]);
    draw(cx, "accessible-release-notes-help");
    let (title, help, _) = read(cx).unwrap();
    assert_eq!(title, "Release Notes Help");
    assert!(!help.contains("Open a page"), "{help}");
    assert!(!view.read_with(cx, |app, _| {
        app.accessible_offers("editor.action.accessibilityHelpOpenHelpLink")
    }));
    press(cx, &["escape", "alt-f2"]);
    let (title, notes, line) = read(cx).unwrap();
    assert!(title.starts_with("Release Notes: ") && line == 0, "{title}");
    assert!(
        notes.lines().count() > 3 && !notes.contains("]("),
        "{notes}"
    );
    press(cx, &["escape"]);
    command(cx, "close");
    command(cx, "notebook.focusTop");
    press(cx, &["alt-f2", "alt-]"]);

    // Out of sight it still has the keyboard. A click elsewhere closes it.
    set(cx, "accessibility.hideAccessibleView", json!(true));
    draw(cx, "accessible-hidden");
    shows(cx, "Output of cell 2 (2 of 2)", "result of two", 0);
    command(cx, "workbench.action.focusSideBar");
    assert!(read(cx).is_none());

    println!(
        "Verified the Accessible View for hovers, suggestions, notifications, comments, terminals, the debug console, comparisons, notebooks and release notes, the way from one piece of code to the next, the help for each part, hints for a screen reader, and their settings."
    );
}
