//! Fonts of editors, terminals, the Debug Console, notebooks and commit
//! messages, and zooming with the mouse wheel.
use super::*;
use gpui::{AsyncApp, FontWeight, Modifiers, ScrollDelta, ScrollEvent, point};

const SOURCE: &str = "iiii // narrow
MMMM // wide
fn main() {
    let next = |a: u32| if a >= 2 && a != 3 { a } else { a + 1 };
    println!(\"{}\", next(1)); // => 2
}
";
/// It is on every computer that runs these checks.
const OTHER: &str = "Courier New";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("fonts");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.rs"), SOURCE).unwrap();
    fs::write(base.join("notes.txt"), "iiii\nMMMM\n").unwrap();
    fs::write(base.join("book.cells"), "print('iiii')").unwrap();
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(&base)
        .args(["init", "--template=", "-b", "main"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let extension = root.with_file_name("font-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"fonts","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[
            {"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}
        ]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { CodeLens, commands, languages, ViewColumn, window, NotebookCellData, NotebookCellKind, NotebookCellOutput,
  NotebookCellOutputItem, NotebookData, Range, workspace } = require('vscode');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('fonts.page', () => {
    const page = window.createWebviewPanel('fonts', 'Page', ViewColumn.One, { enableScripts: true });
    page.webview.onDidReceiveMessage(text => console.log('Page font: ' + text));
    page.webview.html = `<pre id="text">iiii in a page</pre><script>
      const api = acquireVsCodeApi();
      let last;
      setInterval(() => {
        const style = getComputedStyle(document.getElementById('text'));
        const root = getComputedStyle(document.documentElement);
        const size = root.getPropertyValue('--vscode-editor-font-size');
        const text = style.fontFamily + ' ' + size;
        if (text !== last) api.postMessage(last = text);
      }, 50);
    </script>`;
  }),
  workspace.registerNotebookSerializer('cells', {
    deserializeNotebook: bytes => {
      const code = new NotebookCellData(NotebookCellKind.Code, Buffer.from(bytes).toString(), 'python');
      code.outputs = [new NotebookCellOutput([NotebookCellOutputItem.text('iiii printed\nMMMM printed')])];
      return new NotebookData([code, new NotebookCellData(NotebookCellKind.Markup, 'Some **formatted** text', 'markdown')]);
    },
    serializeNotebook: data => Buffer.from(data.cells[0].value),
  }),
  languages.registerCodeLensProvider('rust', {
    provideCodeLenses: () => [new CodeLens(new Range(2, 0, 2, 0), { title: 'Run main', command: 'none' })],
  }),
);
"#,
    )
    .unwrap();
    let file = base.join("main.rs");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

/// The widths of four narrow and four wide letters as the editor drew them.
fn widths(app: &Workbench, cx: &App) -> (f32, f32) {
    let state = editor(app).read(cx);
    let text = state.text().to_string();
    let width = |letters: &str| {
        let from = text.find(letters).unwrap();
        let left = |at: usize| state.range_to_bounds(&(at..at)).unwrap().left();
        f32::from(left(from + 4) - left(from))
    };
    (width("iiii"), width("MMMM"))
}

/// How far the third line is below the second one.
fn gap(app: &Workbench, cx: &App) -> f32 {
    let state = editor(app).read(cx);
    let top = |line| f32::from(state.row_bounds(line).unwrap().top());
    top(2) - top(1)
}

fn letters(app: &Workbench, cx: &App) -> fonts::Letters {
    app.letters(app.active_path(), "rust", cx)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("fonts");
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
    };
    let wheel = |cx: &mut AsyncApp, at: gpui::Point<gpui::Pixels>, delta, held: bool| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let modifiers = match held {
                        true => Modifiers::secondary_key(cx),
                        false => Modifiers::default(),
                    };
                    let event = gpui::MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers,
                    };
                    w.dispatch_event(gpui::PlatformInput::MouseMove(event), cx);
                    let event = ScrollEvent {
                        position: at,
                        delta,
                        modifiers,
                        ..Default::default()
                    };
                    w.dispatch_event(gpui::PlatformInput::Scroll(event), cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let up = ScrollDelta::Lines(point(0., 1.));
    let down = ScrollDelta::Lines(point(0., -1.));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.fonts")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.rs")));
    draw(cx, "");

    // The usual font has letters of one width, and the parts of the editor
    // that are drawn over the text measure the same width.
    let check = |cx: &mut AsyncApp, family: &str, is_even: bool| -> f32 {
        let letters = view.read_with(cx, letters);
        assert_eq!(letters.font.family, family);
        let narrow = view
            .downgrade()
            .update_in(cx, |_, w, _| f32::from(letters.width('i', w)))
            .unwrap();
        let drawn = view.read_with(cx, widths);
        assert_eq!((drawn.0 - drawn.1).abs() < 0.1, is_even, "{drawn:?}");
        assert!((drawn.0 - narrow * 4.).abs() < 0.2, "{drawn:?} {narrow}");
        drawn.0
    };
    let usual = view.read_with(cx, |app, cx| letters(app, cx).font.family);
    if cfg!(windows) {
        assert_eq!(usual, "Consolas");
    }
    let before = check(cx, &usual, true);
    draw(cx, "font-usual");

    // The first installed family of a list, one without even letters, and one
    // that is missing.
    let list = format!("'No such font', \"{OTHER}\", {usual}");
    set(cx, "editor.fontFamily", json!(list));
    let after = check(cx, OTHER, true);
    assert!((before - after).abs() > 0.5, "{before} {after}");
    draw(cx, "font-other");
    view.read_with(cx, |_, cx| assert_eq!(fonts::mono(cx), OTHER));
    set(cx, "editor.fontFamily", json!("Arial"));
    check(cx, "Arial", false);
    draw(cx, "font-uneven");
    set(cx, "editor.fontFamily", json!("'No such font'"));
    check(cx, &usual, true);

    // Space between letters moves everything else in the line along.
    set(cx, "editor.renderWhitespace", json!("all"));
    set(cx, "editor.rulers", json!([20, 40]));
    draw(cx, "font-unspaced");
    set(cx, "editor.letterSpacing", json!(4));
    let wide = check(cx, &usual, true);
    assert!((wide - before - 16.).abs() < 0.2, "{before} {wide}");
    draw(cx, "font-spaced");
    set(cx, "editor.letterSpacing", json!(-1.5));
    let close = check(cx, &usual, true);
    assert!((before - close - 6.).abs() < 0.2, "{before} {close}");
    draw(cx, "font-close");
    set(cx, "editor.letterSpacing", json!(0));
    assert_eq!(check(cx, &usual, true), before);
    set(cx, "editor.rulers", json!([]));
    set(cx, "editor.renderWhitespace", json!("selection"));

    // Weight, ligatures, and a language of its own.
    set(cx, "editor.fontFamily", json!("Cascadia Code"));
    draw(cx, "font-plain");
    set(cx, "editor.fontLigatures", json!(true));
    set(cx, "editor.fontWeight", json!("bold"));
    draw(cx, "font-ligatures");
    view.read_with(cx, |app, cx| {
        let font = letters(app, cx).font;
        assert_eq!(font.weight, FontWeight::BOLD);
        assert!(font.features.0.iter().all(|(_, value)| *value == 1));
    });
    set(cx, "editor.fontLigatures", json!(false));
    set(cx, "editor.fontWeight", json!("normal"));
    set(cx, "editor.fontFamily", json!(usual.to_string()));
    let own = json!({"editor.fontFamily": OTHER, "editor.fontSize": 20});
    set(cx, "[rust]", own);
    let large = check(cx, OTHER, true);
    assert!((large - after * 20. / 13.).abs() < 0.5, "{large} {after}");
    set(cx, "[rust]", json!({}));

    // Links above code. A larger one takes more rows.
    wait_for!(|app: &Workbench, _: &App| app.lenses.has_title("Run main"));
    draw(cx, "");
    draw(cx, "font-lens");
    let row = view.read_with(cx, |app, _| app.metrics(app.active_path(), "rust").height);
    view.read_with(cx, |app, cx| assert_eq!(gap(app, cx), 2. * row));
    set(cx, "editor.codeLensFontSize", json!(24));
    set(cx, "editor.codeLensFontFamily", json!(OTHER));
    draw(cx, "font-lens-large");
    view.read_with(cx, |app, cx| assert_eq!(gap(app, cx), 3. * row));
    set(cx, "editor.codeLensFontSize", json!(0));
    set(cx, "editor.codeLensFontFamily", json!(""));

    // A theme that is light instead of dark keeps the font.
    set(cx, "editor.fontFamily", json!(OTHER));
    let theme = |cx: &mut AsyncApp, is_light: bool| {
        let id = theme::builtins()
            .into_iter()
            .find(|theme| (theme.kind == "light") == is_light)
            .unwrap()
            .id;
        set(cx, "workbench.colorTheme", json!(id));
        view.read_with(cx, |_, cx| {
            assert_eq!((cx.global::<theme::Active>().kind == "light"), is_light);
            assert_eq!(fonts::mono(cx), OTHER);
        });
    };
    theme(cx, true);
    theme(cx, false);

    // The wheel zooms while Ctrl or Cmd is held, but only if that is on.
    let zoom = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.editor_zoom);
    let middle = view.read_with(cx, |app, cx| editor(app).read(cx).input_bounds().center());
    wheel(cx, middle, up, true);
    assert_eq!(zoom(cx), 0);
    set(cx, "editor.mouseWheelZoom", json!(true));
    wheel(cx, middle, up, false);
    assert_eq!(zoom(cx), 0);
    wheel(cx, middle, up, true);
    wheel(cx, middle, up, true);
    assert_eq!(zoom(cx), 2);
    let step = ScrollDelta::Pixels(point(px(0.), px(-12.)));
    wheel(cx, middle, step, true);
    assert_eq!(zoom(cx), 2);
    wheel(cx, middle, step, true);
    assert_eq!(zoom(cx), 1);
    wheel(cx, middle, down, true);
    assert_eq!(zoom(cx), 0);
    set(cx, "editor.fontFamily", json!(usual.to_string()));

    // Terminals.
    run(cx, "terminalNew");
    wait_for!(
        |app: &Workbench, cx: &App| app.active_terminal().is_some_and(|term| !term
            .read(cx)
            .contents()
            .trim()
            .is_empty())
    );
    let cell = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let cell = app.active_terminal().unwrap().read(cx).cell();
            (f32::from(cell.width), f32::from(cell.height))
        })
    };
    let first = cell(cx);
    draw(cx, "font-terminal");
    set(cx, "terminal.integrated.lineHeight", json!(1.5));
    assert_eq!(cell(cx), (first.0, (first.1 * 1.5).floor()));
    set(cx, "terminal.integrated.lineHeight", json!(1));
    set(cx, "terminal.integrated.fontFamily", json!(OTHER));
    assert!((cell(cx).0 - first.0).abs() > 0.1);
    set(cx, "terminal.integrated.fontFamily", json!(""));
    let size = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.settings.get("terminal.integrated.fontSize", "").clone()
        })
    };
    run(cx, terminals::ZOOM_IN);
    run(cx, terminals::ZOOM_IN);
    assert_eq!(size(cx), 15);
    assert!(cell(cx).1 > first.1);
    draw(cx, "font-terminal-large");
    run(cx, terminals::ZOOM_OUT);
    assert_eq!(size(cx), 14);
    let inside = view.read_with(cx, |app, cx| {
        app.active_terminal().unwrap().read(cx).area().center()
    });
    wheel(cx, inside, up, true);
    assert_eq!(size(cx), 14);
    set(cx, "terminal.integrated.mouseWheelZoom", json!(true));
    wheel(cx, inside, up, true);
    assert_eq!(size(cx), 15);
    assert_eq!(zoom(cx), 0);
    run(cx, terminals::ZOOM_RESET);
    assert_eq!(size(cx), 13);
    assert_eq!(cell(cx), first);

    // The Debug Console, commit messages and notebooks.
    set(cx, "debug.console.fontSize", json!(18));
    set(cx, "debug.console.fontFamily", json!(OTHER));
    view.read_with(cx, |app, cx| {
        let text = app.settings.debug_font(cx);
        assert_eq!(
            (text.font.family.as_ref(), text.size, text.line),
            (OTHER, 18., 25.)
        );
    });
    set(cx, "scm.inputFontFamily", json!("editor"));
    set(cx, "scm.inputFontSize", json!(18));
    run(cx, "scm");
    wait_for!(|app: &Workbench, _: &App| !app.git.branch.is_empty());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let input = app.git_commit.input.clone();
            input.update(cx, |input, cx| input.set_value("iiii and MMMM", w, cx));
        })
        .unwrap();
    draw(cx, "font-commit");
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Notebook(_)));
    draw(cx, "font-notebook");
    set(cx, "notebook.output.fontSize", json!(20));
    set(cx, "notebook.output.fontFamily", json!(OTHER));
    set(cx, "notebook.markup.fontSize", json!(24));
    set(cx, "notebook.markup.fontFamily", json!("Georgia"));
    draw(cx, "font-notebook-chosen");

    // Web pages of extensions follow the editor.
    let page = |app: &Workbench, text: &str| {
        let line = app
            .output
            .iter()
            .rev()
            .find(|line| line.contains("Page font"));
        line.is_some_and(|line| line.contains(text))
    };
    view.downgrade()
        .update_in(cx, |app, _, _| {
            app.send(json!({"type":"command","id":"fonts.page","args":[]}));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| page(app, &format!("{usual} 13px")));
    set(cx, "editor.fontFamily", json!(format!("'{OTHER}', serif")));
    set(cx, "editor.fontSize", json!(17));
    wait_for!(|app: &Workbench, _: &App| page(app, ", serif 17px"));

    // Families are typed in Settings.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_settings(Some("font family"), w, cx)
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "font-settings");
    println!(
        "Verified fonts, weights, ligatures, sizes and letter spacing in editors, code lenses, terminals, the console and notebooks, and zooming with the wheel."
    );
}
