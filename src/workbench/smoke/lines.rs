//! What an editor shows beside and behind its lines: the current line,
//! numbers, controls to fold, the cursor and problems.
use super::*;
use gpui::{
    AsyncApp, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, point, size,
};
use gpui_kit::component::input::RopeExt;

const SOURCE: &str = "import one
import two
import three

fn first() {
    let unused = old();
}

fn second() {
    1 + 1;
}
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("lines");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.lines"), SOURCE).unwrap();
    fs::write(base.join("other.lines"), SOURCE).unwrap();
    fs::write(base.join("book.cells"), "import one").unwrap();
    let extension = root.with_file_name("lines-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"lines","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"languages":[{"id":"lines","extensions":[".lines"]}],"notebooks":[
            {"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}
        ]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { languages, workspace, Diagnostic, DiagnosticSeverity, DiagnosticTag, FoldingRange, FoldingRangeKind,
  NotebookCellData, NotebookCellKind, NotebookData, Range } = require('vscode');
exports.activate = context => {
  const problems = languages.createDiagnosticCollection('lines');
  const report = ({ languageId, uri }) => {
    if (languageId !== 'lines') return;
    const unused = new Diagnostic(new Range(5, 8, 5, 14), 'Not used', DiagnosticSeverity.Hint);
    unused.tags = [DiagnosticTag.Unnecessary];
    const old = new Diagnostic(new Range(5, 17, 5, 20), 'Old', DiagnosticSeverity.Hint);
    old.tags = [DiagnosticTag.Deprecated];
    problems.set(uri, [unused, old, new Diagnostic(new Range(9, 4, 9, 9), 'No effect', DiagnosticSeverity.Error)]);
  };
  workspace.textDocuments.forEach(report);
  context.subscriptions.push(problems, workspace.onDidOpenTextDocument(report),
    languages.registerFoldingRangeProvider('lines', { provideFoldingRanges: () => [
      new FoldingRange(0, 2, FoldingRangeKind.Imports), new FoldingRange(4, 6), new FoldingRange(8, 10),
    ] }), workspace.registerNotebookSerializer('cells', {
      deserializeNotebook: bytes => new NotebookData(
        [new NotebookCellData(NotebookCellKind.Code, Buffer.from(bytes).toString(), 'python')]),
      serializeNotebook: data => Buffer.from(data.cells[0].value),
    }));
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.lines").into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

/// The text and the space beside it, for one row.
fn row(app: &Workbench, cx: &App, line: usize) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let state = editor(app).read(cx);
    let (row, offset) = (
        state.row_bounds(line).unwrap(),
        state.text_origin_offset().unwrap(),
    );
    let text = Bounds::from_corners(
        row.origin + point(offset, px(0.)),
        // The ruler has a mark of the cursor, too.
        row.bottom_right() - point(px(20.), px(0.)),
    );
    (text, Bounds::new(row.origin, size(offset, row.size.height)))
}

fn folded(app: &Workbench, cx: &App, line: usize) -> bool {
    editor(app).read(cx).display_map().is_folded_at(line)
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
    let base = root.with_file_name("lines");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, events: Vec<PlatformInput>| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    for event in events {
                        w.dispatch_event(event, cx);
                    }
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, at| {
        let event = MouseMoveEvent {
            position: at,
            pressed_button: None,
            modifiers: Modifiers::default(),
        };
        send(cx, vec![PlatformInput::MouseMove(event)]);
    };
    let click = |cx: &mut AsyncApp, at| {
        hover(cx, at);
        let down = MouseDownEvent {
            position: at,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position: at,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        send(cx, vec![PlatformInput::MouseDown(down)]);
        send(cx, vec![PlatformInput::MouseUp(up)]);
    };
    let caret = |cx: &mut AsyncApp, line: usize, column: usize| {
        view.update(cx, |app, cx| {
            editor(app).clone().update(cx, |state, cx| {
                let at = state.text().line_start_offset(line) + column;
                state.set_selections(vec![(at..at, false)], cx);
            });
        });
        draw(cx, "");
        draw(cx, "");
    };
    // The pixels of a place in the window.
    let pixels = |cx: &mut AsyncApp, area: Bounds<Pixels>| {
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |_, w, _| {
                let scale = w.scale_factor();
                let at = |value: Pixels| (f32::from(value) * scale).round() as u32;
                let image = w.render_to_image().unwrap();
                let (x, y) = (at(area.left()), at(area.top()));
                let (wide, tall) = (at(area.right()) - x, at(area.bottom()) - y);
                (0..wide * tall)
                    .map(|i| image.get_pixel(x + i % wide, y + i / wide).0)
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    let count = |cx: &mut AsyncApp, area, color: [u8; 3]| {
        let color = [color[0], color[1], color[2], 255];
        pixels(cx, area)
            .iter()
            .filter(|pixel| **pixel == color)
            .count()
    };
    let beside = |cx: &mut AsyncApp, line| view.read_with(cx, |app, cx| row(app, cx, line));
    let within = |cx: &mut AsyncApp, line, color| {
        let (text, _) = beside(cx, line);
        count(cx, text, color)
    };
    let aside = |cx: &mut AsyncApp, line, color| {
        let (_, side) = beside(cx, line);
        count(cx, side, color)
    };

    wait_for!(|app: &Workbench, cx: &App| app.is_loaded("fixture.lines")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.lines"))
        && editor(app).read(cx).fold_candidates().len() == 3
        && app.problems.len() == 1
        && app.quiet_problems.len() == 2);
    const FRAME: [u8; 3] = [255, 0, 0];
    const FILL: [u8; 3] = [0, 0, 160];
    const CARET: [u8; 3] = [0, 255, 0];
    const NUMBER: [u8; 3] = [255, 255, 0];
    const ARROW: [u8; 3] = [255, 0, 255];
    let colors = |fill: Option<&str>| {
        let mut colors = json!({
            "editor.lineHighlightBorder": "#ff0000", "editorCursor.foreground": "#00ff00",
            "editorLineNumber.foreground": "#ffff00", "editorGutter.foldingControlForeground": "#ff00ff",
            "editor.foldBackground": "#005050"
        });
        if let Some(fill) = fill {
            colors["editor.lineHighlightBackground"] = json!(fill);
            colors["editor.inactiveLineHighlightBackground"] = json!("#a00000");
        }
        colors
    };
    draw(cx, "lines");
    set(cx, "workbench.colorCustomizations", colors(None));
    run(cx, "workbench.action.focusActiveEditorGroup");
    caret(cx, 9, 0);

    // The line of the cursor has a frame, but nothing beside it.
    let (text, side) = beside(cx, 9);
    assert!(count(cx, text, FRAME) > 500);
    assert_eq!(count(cx, side, FRAME), 0);
    assert_eq!(within(cx, 5, FRAME), 0);
    draw(cx, "lines-frame");
    set(cx, "editor.renderLineHighlight", json!("gutter"));
    assert_eq!(count(cx, text, FRAME), 0);
    assert!(count(cx, side, FRAME) > 50);
    set(cx, "editor.renderLineHighlight", json!("all"));
    assert!(count(cx, text, FRAME) > 500 && count(cx, side, FRAME) > 50);
    // A selection takes the place of the frame in the text.
    key(cx, "shift-down");
    assert!(count(cx, text, FRAME) == 0 && aside(cx, 10, FRAME) > 50);
    caret(cx, 9, 0);
    set(cx, "editor.renderLineHighlight", json!("none"));
    assert_eq!(count(cx, text, FRAME) + count(cx, side, FRAME), 0);
    set(cx, "editor.renderLineHighlight", json!("line"));
    // A color fills it, and another one while something else has the focus.
    set(cx, "workbench.colorCustomizations", colors(Some("#0000a0")));
    assert!(count(cx, text, FILL) > 5000);
    draw(cx, "lines-fill");
    run(cx, "explorer");
    assert_eq!(count(cx, text, FILL), 0);
    assert!(count(cx, text, [160, 0, 0]) > 5000);
    set(cx, "editor.renderLineHighlightOnlyWhenFocus", json!(true));
    assert_eq!(count(cx, text, [160, 0, 0]), 0);
    run(cx, "workbench.action.focusActiveEditorGroup");
    assert!(count(cx, text, FILL) > 5000);
    set(cx, "workbench.colorCustomizations", colors(None));

    // Numbers.
    let offset = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            f32::from(editor(app).read(cx).text_origin_offset().unwrap())
        })
    };
    let end = SOURCE.lines().count();
    assert!(aside(cx, end, NUMBER) > 5);
    set(cx, "editor.renderFinalNewline", json!("off"));
    assert_eq!(aside(cx, end, NUMBER), 0);
    assert!(aside(cx, end - 1, NUMBER) > 5);
    set(cx, "editor.renderFinalNewline", json!("dimmed"));
    assert_eq!(aside(cx, end, NUMBER), 0);
    draw(cx, "lines-dimmed");
    set(cx, "editor.renderFinalNewline", json!("on"));
    let usual = offset(cx);
    set(cx, "editor.lineNumbersMinChars", json!(8));
    let digit = (offset(cx) - usual) / 3.;
    assert!((5. ..12.).contains(&digit), "{digit}");
    set(cx, "editor.lineNumbersMinChars", json!(5));
    set(cx, "editor.glyphMargin", json!(false));
    assert!(offset(cx) < usual - 5.);
    set(cx, "editor.glyphMargin", json!(true));
    assert_eq!(offset(cx), usual);

    // Arrows to fold code.
    let middle = beside(cx, 7).0.center();
    hover(cx, middle);
    let (text, side) = beside(cx, 4);
    let arrow = point(side.right() - px(19.), side.center().y);
    assert_eq!(count(cx, side, ARROW), 0);
    hover(cx, arrow);
    assert!(count(cx, side, ARROW) > 5);
    hover(cx, middle);
    assert_eq!(count(cx, side, ARROW), 0);
    set(cx, "editor.showFoldingControls", json!("always"));
    assert!(count(cx, side, ARROW) > 5);
    assert_eq!(aside(cx, 5, ARROW), 0);
    draw(cx, "lines-arrows");
    set(cx, "editor.showFoldingControls", json!("never"));
    click(cx, arrow);
    assert!(!view.read_with(cx, |app, cx| folded(app, cx, 4)));
    assert_eq!(count(cx, side, ARROW), 0);
    set(cx, "editor.showFoldingControls", json!("mouseover"));
    click(cx, arrow);
    assert!(view.read_with(cx, |app, cx| folded(app, cx, 4)));
    const SHADE: [u8; 3] = [0, 0x50, 0x50];
    hover(cx, middle);
    draw(cx, "lines-folded");
    assert!(count(cx, text, SHADE) > 5000);
    // The edges of this one are smooth, so few of its pixels have its color.
    let pink = |pixel: &&[u8; 4]| pixel[0] > 150 && pixel[1] < 90 && pixel[2] > 150;
    assert!(pixels(cx, side).iter().filter(pink).count() > 5);
    // Text behind the fold keeps its own marks.
    let bright = |cx: &mut AsyncApp, line| {
        let (text, _) = beside(cx, line);
        let area = Bounds::new(text.origin, size(px(120.), text.size.height));
        let pale = |pixel: &&[u8; 4]| pixel[..3].iter().all(|part| *part > 170);
        pixels(cx, area).iter().filter(pale).count()
    };
    let (open, close) = (bright(cx, 8), bright(cx, 4));
    assert!(open > close / 2, "{open} {close}");
    set(cx, "editor.foldingHighlight", json!(false));
    assert_eq!(count(cx, text, SHADE), 0);
    set(cx, "editor.foldingHighlight", json!(true));
    // The dots behind the line open it again, and so can the space there.
    let behind = |cx: &mut AsyncApp, by: f32| {
        view.read_with(cx, |app, cx| {
            let state = editor(app).read(cx);
            let end = state.text().line_end_offset(4);
            let end = state.range_to_bounds(&(end..end)).unwrap();
            point(end.right() + px(by), end.center().y)
        })
    };
    let dots = behind(cx, 8.);
    click(cx, dots);
    assert!(!view.read_with(cx, |app, cx| folded(app, cx, 4)));
    let far = behind(cx, 150.);
    for (on, still) in [(false, true), (true, false)] {
        set(cx, "editor.unfoldOnClickAfterEndOfLine", json!(on));
        view.update(cx, |app, cx| {
            editor(app)
                .clone()
                .update(cx, |state, cx| state.set_folded(4, true, cx))
        });
        draw(cx, "");
        click(cx, far);
        assert_eq!(view.read_with(cx, |app, cx| folded(app, cx, 4)), still);
    }

    // The cursor. The component draws the usual one only in an active window.
    set(cx, "editor.cursorBlinking", json!("solid"));
    set(cx, "editor.cursorWidth", json!(3));
    caret(cx, 7, 0);
    let bar = |cx: &mut AsyncApp| {
        let (text, _) = beside(cx, 7);
        let area = Bounds::new(text.origin, size(px(4.), text.size.height));
        count(cx, area, CARET) as f32
    };
    draw(cx, "lines-cursor");
    let whole = bar(cx);
    assert!(whole > 15., "{whole}");
    set(cx, "editor.cursorHeight", json!(8));
    let part = bar(cx);
    assert!(part > 5. && part < whole * 0.6, "{part} {whole}");
    set(cx, "editor.cursorHeight", json!(0));
    set(cx, "editor.cursorSmoothCaretAnimation", json!("on"));
    caret(cx, 0, 0);
    caret(cx, 7, 0);
    cx.background_executor()
        .timer(Duration::from_millis(120))
        .await;
    caret(cx, 7, 0);
    let mut tries = 0;
    while (bar(cx) - whole).abs() >= whole * 0.2 {
        tries += 1;
        assert!(tries < 50);
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    set(cx, "editor.cursorSmoothCaretAnimation", json!("off"));
    // It gets smaller and larger, or it fades and comes back.
    for (way, least, most) in [("expand", 0.15, 0.85), ("smooth", -1., 0.01)] {
        set(cx, "editor.cursorBlinking", json!(way));
        caret(cx, 7, 0);
        let (mut left, mut back) = (false, false);
        for _ in 0..400 {
            let part = bar(cx) / whole;
            left |= part > least && part < most;
            back |= left && part > 0.95;
            if back {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(12))
                .await;
        }
        assert!(left && back, "{way} {left} {back}");
    }
    set(cx, "editor.cursorBlinking", json!("solid"));

    // Problems: faded, struck out and underlined.
    let compare = |cx: &mut AsyncApp, line, change: &dyn Fn(&mut AsyncApp)| {
        let (text, _) = beside(cx, line);
        let before = pixels(cx, text);
        change(cx);
        let after = pixels(cx, text);
        before.iter().zip(&after).filter(|(a, b)| a != b).count()
    };
    draw(cx, "lines-problems");
    for (name, line) in [("editor.showUnused", 5), ("editor.showDeprecated", 5)] {
        assert!(compare(cx, line, &|cx| set(cx, name, json!(false))) > 10);
        assert!(compare(cx, line, &|cx| set(cx, name, json!(true))) > 10);
    }
    let name = "editor.renderValidationDecorations";
    assert!(compare(cx, 9, &|cx| set(cx, name, json!("off"))) > 10);
    assert_eq!(
        compare(cx, 9, &|cx| set(
            cx,
            "files.readonlyInclude",
            json!({"**/main.lines": true})
        )),
        0
    );
    assert_eq!(compare(cx, 9, &|cx| set(cx, name, json!("editable"))), 0);
    assert!(compare(cx, 9, &|cx| set(cx, name, json!("on"))) > 10);
    draw(cx, "lines-problems-chosen");

    // A second view of the file marks them, too, and so does a language with
    // a grammar, which the component colors.
    run(cx, "workbench.action.splitEditorRight");
    let known = |app: &Workbench, cx: &App| {
        let count = |tab: &Tab| {
            let editor = tab.editor()?.read(cx);
            Some(editor.diagnostics()?.len())
        };
        app.tabs.iter().map(count).collect::<Vec<_>>()
    };
    assert_eq!(view.read_with(cx, known), [Some(3), Some(3)]);
    draw(cx, "lines-split");
    run(cx, "close");

    // Imports are folded when a file opens, but not again.
    set(cx, "editor.foldingImportsByDefault", json!(true));
    let path = base.join("other.lines");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("other.lines"))
        && folded(app, cx, 0));
    draw(cx, "lines-imports");
    assert!(!view.read_with(cx, |app, cx| folded(app, cx, 4)));

    // A cell marks its line and shows its cursor while it has the focus.
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    let cell = |app: &Workbench| match &app.tabs[app.active] {
        Tab::Notebook(book) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    run(cx, "notebook.cell.edit");
    draw(cx, "lines-cell");
    let place = view.read_with(cx, |app, cx| cell(app).unwrap().read(cx).input_bounds());
    assert!(count(cx, place, FRAME) > 200 && count(cx, place, CARET) > 15);
    run(cx, "explorer");
    assert_eq!(count(cx, place, FRAME) + count(cx, place, CARET), 0);
    run(cx, "close");

    // A separate window shows the same.
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    // The frame of its line needs the keyboard, which comes a moment later.
    let mut ready = false;
    for _ in 0..100 {
        ready = window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                input.focus_handle(cx).is_focused(w)
            })
            .unwrap();
        if ready {
            break;
        }
        let pause = Duration::from_millis(20);
        cx.background_executor().timer(pause).await;
    }
    assert!(ready);
    // What is folded comes along. Its color hides the frame of the line.
    assert!(view.read_with(cx, |app, cx| folded(app, cx, 0)));
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_action(Box::new(Cmd("editor.unfoldAll")), cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| !folded(app, cx, 0));
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.draw(cx).clear(cx);
            let image = w.render_to_image().unwrap();
            image.save("target/smoke/lines-window.png").unwrap();
            let yellow = image.pixels().filter(|pixel| pixel.0 == [255, 255, 0, 255]);
            assert!(yellow.count() > 50);
            let red = image.pixels().filter(|pixel| pixel.0 == [255, 0, 0, 255]);
            assert!(red.count() > 500);
            // The ruler is on the right.
            let edge = image.width() / 2;
            let green = image
                .enumerate_pixels()
                .filter(|(x, _, pixel)| *x < edge && pixel.0 == [0, 255, 0, 255]);
            assert!(green.count() > 60);
            assert!(f32::from(input.read(cx).text_origin_offset().unwrap()) > usual - 30.);
        })
        .unwrap();

    println!(
        "Verified the current line, line numbers, folding controls, folded imports, cursor size and movement, and marks for problems."
    );
}
