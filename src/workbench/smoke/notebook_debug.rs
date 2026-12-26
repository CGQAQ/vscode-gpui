//! Breakpoints in the cells of notebooks, and a program that stops there:
//! clicks and keys, the widget for conditions, names, the box of an exception,
//! a second editor, cells that go away, and a notebook that opens again.
use super::*;
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point,
};
use gpui_kit::component::input::GutterColumn;
use host::debug::Status;

/// Runs all lines of the cells, and stops at breakpoints and at "fail".
const SCRIPT: &str = r#"const { commands, debug, languages, notebooks, window, workspace, DebugAdapterInlineImplementation, EventEmitter,
  InlineValueText, NotebookCellData, NotebookCellKind, NotebookData } = require('vscode');
const paths = new Set();
class Adapter {
  sent = new EventEmitter();
  onDidSendMessage = this.sent.event;
  points = new Map();
  count = 0;
  at = -1;
  constructor(runs) {
    this.runs = runs;
    this.lines = runs.flatMap(({ cell }, index) => cell.document.getText().split('\n')
      .map((text, line) => ({ index, text, line: line + 1, path: cell.document.uri.toString() })));
  }
  send(message) { this.sent.fire({ seq: ++this.count, ...message }); }
  event(event, body) { this.send({ type: 'event', event, body }); }
  go(one) {
    const last = this.lines[this.at];
    const next = this.lines[++this.at];
    if (next?.index !== last?.index) {
      if (last) this.runs[last.index].run.end(true, Date.now());
      if (next) this.runs[next.index].run.start(Date.now());
    }
    if (!next) return this.event('terminated');
    const stop = reason => this.event('stopped', { reason, threadId: 1 });
    if (next.text === 'fail') return stop('exception');
    if (this.points.get(next.path)?.includes(next.line)) return stop('breakpoint');
    return one ? stop('step') : this.go(one);
  }
  handleMessage({ seq, command, arguments: args }) {
    const respond = body => this.send({ type: 'response', request_seq: seq, success: true, command, body });
    const here = this.lines[this.at];
    const source = path => ({ name: 'made up', path });
    switch (command) {
      case 'initialize':
        respond({ supportsConfigurationDoneRequest: true, supportsExceptionInfoRequest: true,
          supportsBreakpointLocationsRequest: true, supportsConditionalBreakpoints: true, supportsEvaluateForHovers: true });
        return this.event('initialized');
      case 'setBreakpoints':
        paths.add(args.source.path);
        this.points.set(args.source.path, args.breakpoints.map(({ line }) => line));
        return respond({ breakpoints: args.breakpoints.map(({ line }) => ({ line, verified: true })) });
      case 'breakpointLocations': return respond({ breakpoints: [1, 3].map(column => ({ line: args.line, column })) });
      case 'configurationDone': respond(); return this.go(false);
      case 'continue': respond({}); return this.go(false);
      case 'next': respond(); return this.go(true);
      case 'threads': return respond({ threads: [{ id: 1, name: 'cells' }] });
      case 'stackTrace': return respond({ stackFrames: [
        { id: 1, name: 'cell', line: here.line, column: 1, source: source(here.path) },
        { id: 2, name: 'start', line: 1, column: 1, source: source(this.lines[0].path) },
      ] });
      case 'exceptionInfo': return respond({ exceptionId: 'Broken', description: 'The battery is low',
        breakMode: 'always', details: { stackTrace: 'at start\nat cell' } });
      case 'scopes': return respond({ scopes: [] });
      case 'evaluate': return respond({ result: args.expression.length + ' letters', variablesReference: 0 });
      case 'disconnect': respond(); return this.event('terminated');
      default: return respond({});
    }
  }
  dispose() {}
}
exports.activate = ({ subscriptions }) => {
  let runs;
  const kernel = notebooks.createNotebookController('stops', 'stops', 'Stops');
  kernel.supportedLanguages = ['note'];
  kernel.executeHandler = cells => {
    runs = cells.map(cell => ({ cell, run: kernel.createNotebookCellExecution(cell) }));
    return debug.startDebugging(undefined, { type: 'stops', name: 'Cells', request: 'launch' });
  };
  subscriptions.push(kernel,
    languages.registerInlineValuesProvider('note', {
      provideInlineValues: (doc, range, { stoppedLocation: { start } }) =>
        [new InlineValueText(doc.lineAt(0).range, 'stopped at ' + doc.lineAt(start.line).text)],
    }),
    commands.registerCommand('stops.paths', () => window.showInformationMessage([...paths].sort().join(' '))),
    debug.registerDebugAdapterDescriptorFactory('stops', {
      createDebugAdapterDescriptor: () => new DebugAdapterInlineImplementation(new Adapter(runs)),
    }),
    workspace.registerNotebookSerializer('stops', {
      deserializeNotebook: bytes => new NotebookData(JSON.parse(Buffer.from(bytes).toString()).map(([language, text]) =>
        new NotebookCellData(NotebookCellKind.Code, text, language))),
      serializeNotebook: ({ cells }) => Buffer.from(JSON.stringify(cells.map(cell => [cell.languageId, cell.value]))),
    }));
};
"#;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-debug");
    let extension = root.with_file_name("notebook-debug-extension");
    fs::create_dir_all(&base).unwrap();
    fs::create_dir_all(&extension).unwrap();
    let long: Vec<_> = (0..30).map(|line| format!("step {line}")).collect();
    let cells = json!([
        ["note", "one\ntwo\nthree"],
        ["note", "red\ngreen\nblue\nfail\nblack"],
        ["words", "only text\nwithout a debugger"],
        ["note", long.join("\n")],
    ]);
    fs::write(base.join("my plan.stops"), cells.to_string()).unwrap();
    fs::write(base.join("main.note"), "a file\nwith lines\n").unwrap();
    let manifest = json!({
        "publisher":"local", "name":"stops", "version":"1.0.0", "engines":{"vscode":"*"},
        "main":"main.js", "activationEvents":["*"],
        "contributes":{
            "languages":[{"id":"note", "extensions":[".note"]}, {"id":"words"}],
            "breakpoints":[{"language":"note"}],
            "debuggers":[{"type":"stops", "label":"Stops", "languages":["note"]}],
            "commands":[{"command":"stops.paths", "title":"Paths"}],
            "notebooks":[{"type":"stops", "displayName":"Stops",
                "selector":[{"filenamePattern":"*.stops"}]}]
        }
    });
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(extension.join("main.js"), SCRIPT).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

fn book(app: &Workbench, group: usize) -> &notebook::Notebook {
    let ix = app.groups.selected(group).unwrap();
    app.tabs[ix].book().unwrap()
}

fn editor(app: &Workbench, group: usize, index: usize) -> Entity<EditorState> {
    book(app, group).code().nth(index).unwrap().0.clone()
}

/// Where the breakpoints are, in the order of the list.
fn points(app: &Workbench) -> Vec<String> {
    let points = app.debug.points.iter();
    points
        .map(|point| format!("{}:{}", app.debug.source_name(&point.path), point.line))
        .collect()
}

/// The line in which the program stands, with the cell.
fn stop(app: &Workbench) -> Option<String> {
    let frame = app.debug.frames.first()?;
    let name = app.debug.source_name(frame.path.as_deref()?);
    (app.debug.status == Status::Paused).then(|| format!("{name}:{}", frame.line))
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
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            for _ in 0..5 {
                draw(cx, "");
            }
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-debug")).unwrap();
    let path = base.join("my plan.stops");
    let settle = |cx: &mut AsyncApp| (0..5).for_each(|_| draw(cx, ""));
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        settle(cx);
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        settle(cx);
    };
    // The cursor in the text of a cell.
    let enter = |cx: &mut AsyncApp, index: usize, line: usize| {
        run(cx, "notebook.focusTop");
        match index {
            0 => run(cx, "notebook.cell.edit"),
            _ => (0..index).for_each(|_| run(cx, "notebook.focusNextEditor")),
        }
        view.update(cx, |app, cx| {
            let at = Pos { line, character: 2 };
            app.set_selection(app.active, at, at, cx);
        });
        settle(cx);
        view.read_with(cx, |app, _| {
            let ix = app.active;
            assert_eq!(app.tabs[ix].book().unwrap().cell_in_use(), index);
        });
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let (button, click_count) = (MouseButton::Left, 1);
        let down = MouseDownEvent {
            position,
            button,
            click_count,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            button,
            click_count,
            ..Default::default()
        };
        let over = MouseMoveEvent {
            position,
            ..Default::default()
        };
        for event in [
            PlatformInput::MouseMove(over),
            PlatformInput::MouseDown(down),
            PlatformInput::MouseUp(up),
        ] {
            handle
                .update(cx, |_, w, cx| w.dispatch_event(event, cx))
                .unwrap();
            settle(cx);
        }
    };
    // The place for icons beside a line.
    let beside = |cx: &mut AsyncApp, group: usize, index: usize, line: usize| {
        let editor = view.read_with(cx, |app, _| editor(app, group, index));
        editor.read_with(cx, |state, _| {
            point_marks_probe::beside(state, line, GutterColumn::Icons)
        })
    };
    let listed = |cx: &mut AsyncApp| view.read_with(cx, |app, _| points(app));
    let has_keys = |cx: &mut AsyncApp, group: usize, index: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let focus = editor(app, group, index).focus_handle(cx);
                focus.is_focused(w)
            })
            .unwrap()
    };
    let cell = |number: usize, line: usize| format!("my plan.stops • Cell {number}:{line}");
    let stops = |number: usize, line: usize| {
        let wanted = cell(number, line);
        move |app: &Workbench, _: &App| stop(app).as_ref() == Some(&wanted)
    };

    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("local.stops") && app.debug.languages.as_deref() == Some(&["note".to_owned()])
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));

    // Cells with a debugger for their language have a column for breakpoints.
    let lanes = view.read_with(cx, |app, _| app.lanes(book(app, 0).texts()));
    assert_eq!(lanes[..4], [true, true, false, true]);
    // A click there is enough, and the cell gets the keyboard.
    enter(cx, 0, 0);
    let at = beside(cx, 0, 1, 1);
    click(cx, at);
    assert_eq!(listed(cx), [cell(2, 2)]);
    assert!(has_keys(cx, 0, 1));
    // The key works in the text. The cells have the order of their page.
    enter(cx, 0, 1);
    press(cx, "f9");
    assert_eq!(listed(cx), [cell(1, 2), cell(2, 2)]);
    press(cx, "f9");
    assert_eq!(listed(cx), [cell(2, 2)]);
    press(cx, "f9");
    enter(cx, 2, 0);
    press(cx, "f9");
    assert_eq!(listed(cx), [cell(1, 2), cell(2, 2)]);
    draw(cx, "notebook-points");

    // The widget has room below the line, also at the end of the page.
    enter(cx, 3, 28);
    run(cx, "debug.condition");
    let (area, page, row) = view.read_with(cx, |app, cx| {
        let widget = app.debug.widget.as_ref().unwrap();
        let state = editor(app, 0, 3);
        let row = state.read(cx).row_bounds(28).unwrap();
        (widget.area.get(), book(app, 0).page_bounds(), row)
    });
    draw(cx, "notebook-points-condition");
    assert!(area.top() >= row.bottom() - px(1.), "{area:?} {row:?}");
    assert!(area.size.height > px(20.) && area.bottom() <= page.bottom());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let widget = app.debug.widget.as_ref().unwrap();
            let input = widget.input.clone();
            assert!(input.focus_handle(cx).is_focused(w));
            input.update(cx, |input, cx| input.set_value("ready == 7", w, cx));
        })
        .unwrap();
    press(cx, "enter");
    assert_eq!(listed(cx), [cell(1, 2), cell(2, 2), cell(4, 29)]);
    assert!(has_keys(cx, 0, 3));
    let condition = view.read_with(cx, |app, _| app.debug.points[2].condition.clone());
    assert_eq!(condition.as_deref(), Some("ready == 7"));

    // Breakpoints go along with their lines and cells.
    enter(cx, 1, 0);
    press(cx, "home");
    press(cx, "enter");
    assert_eq!(listed(cx)[1], cell(2, 3));
    press(cx, "cmd-z");
    assert_eq!(listed(cx)[1], cell(2, 2));
    press(cx, "escape");
    run(cx, "notebook.cell.moveUp");
    assert_eq!(listed(cx), [cell(1, 2), cell(2, 2), cell(4, 29)]);
    run(cx, "notebook.cell.moveDown");
    // Two commands go from one to the next, also between cells.
    enter(cx, 0, 0);
    let is_at = |cell: usize, line: usize| {
        move |app: &Workbench, cx: &App| {
            let tab = &app.tabs[app.active];
            tab.text().is_some_and(|doc| {
                let here = doc.current_selection(cx).1.line;
                (tab.book().unwrap().cell_in_use(), here) == (cell, line)
            })
        }
    };
    for (cell, line) in [(0, 1), (1, 1), (3, 28), (0, 1)] {
        run(cx, "editor.debug.action.goToNextBreakpoint");
        wait_for!(is_at(cell, line));
    }

    // The program stops in a cell, which comes into view.
    run(cx, "notebook.execute");
    wait_for!(|app: &Workbench, _: &App| {
        let mut choices = app.choices.iter();
        app.picker.is_some() && choices.any(|row| row.title.contains("Cells"))
    });
    press(cx, "enter");
    wait_for!(stops(1, 2));
    draw(cx, "notebook-stop");
    wait_for!(is_at(0, 1));
    // How long the cell runs says nothing now.
    view.read_with(cx, |app, _| {
        let frame = &app.debug.frames[1];
        assert_eq!(app.debug.frame_place(frame), "my plan.stops • Cell 1:1:1");
        assert!(
            app.debug
                .frame_tip(frame)
                .contains("my plan.stops • Cell 1")
        );
        let told = book(app, 0).run_of(0, false).unwrap();
        assert_eq!(told, "Running ");
    });
    // Values stand behind the lines, and the debugger knows what is under the
    // mouse or the cursor.
    let values = |app: &Workbench, index: usize| {
        let hints = app
            .layers
            .shown_inlays
            .get(&editor(app, 0, index).entity_id());
        let labels = hints.into_iter().flatten().map(|hint| match &hint.label {
            lsp_types::InlayHintLabel::String(text) => text.trim().to_owned(),
            _ => String::new(),
        });
        labels.filter(|label| !label.is_empty()).collect::<Vec<_>>()
    };
    wait_for!(|app: &Workbench, _: &App| values(app, 0) == ["stopped at two"]);
    run(cx, "debug.showHover");
    wait_for!(|app: &Workbench, _: &App| {
        let says = hovers_probe::says(app).concat();
        says.contains("3 letters")
    });
    draw(cx, "notebook-stop-values");
    press(cx, "escape");
    press(cx, "f10");
    wait_for!(stops(1, 3));
    wait_for!(|app: &Workbench, _: &App| values(app, 0) == ["stopped at three"]);
    press(cx, "f10");
    wait_for!(stops(2, 1));
    wait_for!(|app: &Workbench, _: &App| {
        values(app, 0).is_empty() && values(app, 1) == ["stopped at red"]
    });
    wait_for!(is_at(1, 0));
    press(cx, "f5");
    wait_for!(stops(2, 2));

    // The box of an exception opens below its line.
    press(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.exception_box.is_some());
    draw(cx, "notebook-exception");
    view.read_with(cx, |app, cx| {
        let own = editor(app, 0, 1);
        let (line, rows) = app.exception_rows(&own).unwrap();
        assert_eq!((stop(app), line), (Some(cell(2, 4)), 3));
        let state = own.read(cx);
        let (above, below) = (state.row_bounds(3).unwrap(), state.row_bounds(4).unwrap());
        let height = state.line_height().unwrap() * rows as f32;
        assert!((below.top() - above.bottom() - height).abs() < px(1.));
        let areas = app.debug.exception_box.as_ref().unwrap().areas();
        let area = areas.borrow()[&own.entity_id()];
        let page = book(app, 0).page_bounds();
        assert!(area.top() >= above.bottom() - px(1.) && area.bottom() <= page.bottom());
    });
    press(cx, "escape");
    view.read_with(cx, |app, _| assert!(app.debug.exception_box.is_none()));
    press(cx, "f5");
    wait_for!(stops(4, 29));
    wait_for!(is_at(3, 28));
    press(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    draw(cx, "notebook-stop-end");
    // The debugger knew the cells by the addresses of their texts.
    let keys = view.read_with(cx, |app, _| {
        app.execute("stops.paths");
        let texts = book(app, 0).texts();
        let keys = texts.map(|doc| doc.source().unwrap().display().to_string());
        let mut keys: Vec<_> = keys.take(4).collect();
        keys.remove(2);
        keys.sort();
        keys.join(" ")
    });
    wait_for!(|app: &Workbench, _: &App| {
        let mut notices = app.notices.list.items().iter();
        notices.any(|notice| notice.text.shown.contains(&keys))
    });

    // A second editor has the same breakpoints, and a click there is enough.
    enter(cx, 0, 0);
    run(cx, "workbench.action.splitEditor");
    settle(cx);
    wait_for!(|app: &Workbench, _: &App| {
        let texts = [0, 1].map(|group| editor(app, group, 1).entity_id());
        let hints = texts.map(|id| app.layers.shown_inlays.get(&id));
        hints.into_iter().flatten().all(Vec::is_empty)
    });
    draw(cx, "notebook-points-twice");
    run(cx, "group.first");
    let at = beside(cx, 1, 1, 0);
    click(cx, at);
    assert_eq!(listed(cx)[1..3], [cell(2, 1), cell(2, 2)]);
    assert!(has_keys(cx, 1, 1));
    click(cx, at);
    assert_eq!(listed(cx), [cell(1, 2), cell(2, 2), cell(4, 29)]);
    run(cx, "close");

    // A cell takes its breakpoints along when it is deleted.
    enter(cx, 0, 0);
    press(cx, "escape");
    run(cx, "notebook.cell.delete");
    assert_eq!(listed(cx), [cell(1, 2), cell(3, 29)]);
    // The cells have other addresses when the notebook opens again.
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    let addresses = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let points = app.debug.points.iter();
            points.map(|point| point.path.clone()).collect::<Vec<_>>()
        })
    };
    let before = addresses(cx);
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path).is_none());
    assert_eq!(listed(cx), [cell(1, 2), cell(3, 29)]);
    let after = addresses(cx);
    assert!(before.iter().zip(&after).all(|(old, new)| old != new));
    // A breakpoint of the list opens the notebook at its cell.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let id = app.debug.points[1].id.clone();
            app.open_point(&id, host::Placement::default(), w, cx);
        })
        .unwrap();
    // The jump into the cell comes right after the notebook.
    wait_for!(|app: &Workbench, _: &App| {
        app.notebook_index(&path) == Some(app.active) && app.tabs[app.active].text().is_some()
    });
    wait_for!(is_at(2, 28));
    assert_eq!(listed(cx), [cell(1, 2), cell(3, 29)]);
    view.read_with(cx, |app, _| {
        let own: Vec<_> = book(app, 0).texts().map(Document::source).collect();
        assert!(after.iter().all(|key| own.contains(&Some(key))));
    });
    draw(cx, "notebook-points-again");
    println!(
        "Verified breakpoints in cells: clicks, keys, a condition, moved lines, stops, an exception, a second editor, deleted cells, and a notebook that opens again."
    );
}
