//! A line read with its inlay hints, the commands above a line as a list, and
//! the question whether to serve a screen reader. No sound is played.
use super::*;
use gpui::AsyncApp;
use screen_reader_probe::read;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("line-reading");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("main.steps"), "größe(4)\nplain\n").unwrap();
    let extension = root.with_file_name("line-reading-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"lines","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"languages":[{"id":"steps","extensions":[".steps"]}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, window, CodeLens, InlayHint, InlayHintLabelPart, Position, Range } = require('vscode');
exports.activate = context => {
  const lens = (line, title) => new CodeLens(new Range(line, 0, line, 1), { title, command: 'lines.run', arguments: [title] });
  context.subscriptions.push(
    commands.registerCommand('lines.run', title => { window.showInformationMessage('Ran ' + title); }),
    languages.registerInlayHintsProvider('steps', { provideInlayHints: () => [
      new InlayHint(new Position(0, 8), ' // cm'),
      new InlayHint(new Position(0, 6), [new InlayHintLabelPart('n'), new InlayHintLabelPart(': ')]),
    ] }),
    languages.registerCodeLensProvider('steps', { provideCodeLenses: () => [lens(0, 'Run'), lens(0, 'Debug')] }));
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
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let line = |cx: &mut AsyncApp, line: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let at = Pos { line, character: 0 };
                app.focus_editor(w, cx);
                app.set_selection(app.active, at, at, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let reads = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.reads_line_hints());
    let titles = |app: &Workbench| -> Vec<String> {
        let titles = app.choices.iter().map(|choice| choice.title.clone());
        titles.collect()
    };

    wait_for!(|app: &Workbench, _: &App| {
        let hints = app.layers.shown_inlays.values().flatten().count();
        app.is_loaded("fixture.lines") && app.lenses.has_title("Debug") && hints > 1
    });
    draw(cx, "line-reading");

    // The cursor is on the line, and a reader gets it with the hints.
    line(cx, 0);
    command(cx, "inlayHints.startReadingLineWithHint");
    assert!(reads(cx));
    let found = read(view, cx, &draw).await;
    let text = found.at("gpui_focus").unwrap();
    assert_eq!(text["label"], "größe(n: 4) // cm");
    assert_eq!(text["description"], "Code with Inlay Hint Information");
    key(cx, "escape");
    draw(cx, "");
    assert!(!reads(cx));
    let found = read(view, cx, &draw).await;
    assert_eq!(found.at("gpui_focus").unwrap()["label"], "main.steps");
    // It is over as well when something else gets the keyboard.
    command(cx, "inlayHints.startReadingLineWithHint");
    assert!(reads(cx));
    command(cx, "workbench.action.focusStatusBar");
    draw(cx, "");
    assert!(!reads(cx));

    // The commands above the line. New settings would ask the extension for
    // them again.
    line(cx, 1);
    command(cx, "codelens.showLensesInCurrentLine");
    assert!(view.read_with(cx, |app, _| app.picker.is_none()));
    line(cx, 0);
    command(cx, "codelens.showLensesInCurrentLine");
    assert_eq!(view.read_with(cx, |app, _| titles(app)), ["Run", "Debug"]);
    draw(cx, "line-reading-lenses");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let mut notices = app.notices.list.items().iter();
        app.picker.is_none() && notices.any(|notice| notice.text.raw == "Ran Debug")
    });

    // A line without hints says so.
    set(cx, "editor.accessibilitySupport", json!("on"));
    line(cx, 1);
    view.update(cx, |app, _| app.signals.said());
    command(cx, "inlayHints.startReadingLineWithHint");
    assert!(!reads(cx));
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    let texts = said(cx);
    assert!(
        texts.iter().any(|text| text == "No Inlay Hints"),
        "{texts:?}"
    );
    set(
        cx,
        "accessibility.signals.noInlayHints",
        json!({"sound":"off","announcement":"off"}),
    );
    command(cx, "inlayHints.startReadingLineWithHint");
    let texts = said(cx);
    assert!(!texts.iter().any(|text| text == "No Inlay Hints"));

    // A reader starts, and the app asks once.
    let question = |app: &Workbench| {
        let notices = app.notices.list.items().iter();
        let mut found = notices.filter(|notice| notice.text.raw.contains("Screen reader usage"));
        found.next().map(|notice| notice.id)
    };
    view.read_with(cx, |app, _| assert_eq!(question(app), None));
    set(cx, "editor.accessibilitySupport", json!("auto"));
    view.update(cx, |app, _| app.signals.pretend_reader());
    wait_for!(|app: &Workbench, _: &App| app.reader_optimized());
    wait_for!(|app: &Workbench, _: &App| question(app).is_some());
    draw(cx, "line-reading-question");
    let press = |cx: &mut AsyncApp, button: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.press_notice(question(app).unwrap(), button, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let setting = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.settings.get("editor.accessibilitySupport", "").clone()
        })
    };
    press(cx, 1);
    assert_eq!(setting(cx), "off");
    assert!(!view.read_with(cx, |app, _| app.reader_optimized()));
    set(cx, "editor.accessibilitySupport", json!("auto"));
    draw(cx, "");
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| question(app).is_none()));
    // The status bar asks again, and a change of the setting ends that.
    command(cx, "showEditorScreenReaderNotification");
    assert!(view.read_with(cx, |app, _| question(app).is_some()));
    press(cx, 0);
    assert_eq!(setting(cx), "on");
    command(cx, "showEditorScreenReaderNotification");
    set(cx, "editor.accessibilitySupport", json!("off"));
    assert!(view.read_with(cx, |app, _| question(app).is_none()));
    println!(
        "Verified a line read with its inlay hints, the signal for a line without them, the list of commands above a line and the question about a screen reader."
    );
}
