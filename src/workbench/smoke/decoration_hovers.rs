//! What extensions say in hovers over their decorations: the order of all
//! parts, icons, pictures, links, and hovers over texts beside the letters.
use super::*;
use gpui::{AsyncApp, Modifiers, MouseMoveEvent, PlatformInput, point};
use hovers_probe::says;

const TEXT: &str = "say word deep
whole line
last line
";
const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="30" fill="#3fb950"/></svg>"##;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("said");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("a.tale"), TEXT.to_owned() + &"\n".repeat(40)).unwrap();
    let extension = root.with_file_name("saying-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(extension.join("face.svg"), PICTURE).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"sayings","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"languages":[{"id":"tale","extensions":[".tale"]}]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r##"
const { commands, languages, window, workspace, Diagnostic, Hover, MarkdownString, Position, Range, Uri } = require('vscode');
const rich = (text, more) => Object.assign(new MarkdownString(text, true), { isTrusted: true }, more);
exports.activate = context => {
  const problems = languages.createDiagnosticCollection('tale');
  const type = options => window.createTextEditorDecorationType(options);
  const box = type({ backgroundColor: '#264f78' });
  const other = type({ border: '1px solid #ffa657' });
  const whole = type({ isWholeLine: true, backgroundColor: '#23863655' });
  const note = type({ after: { contentText: 'Ann, today', margin: '0 0 0 4em', color: '#8b949e' } });
  const baseUri = Uri.joinPath(context.extensionUri, '/');
  const show = editor => {
    if (editor?.document.languageId !== 'tale') return;
    const word = new Range(0, 4, 0, 8);
    problems.set(editor.document.uri, [new Diagnostic(word, 'Odd')]);
    editor.setDecorations(other, [{ range: word, hoverMessage: [
      rich('$(git-commit) by **Ann** ![face](face.svg|width=32,height=32) and [$(edit) others](command:sayings.told), not \\$(edit)', { baseUri }),
      '*second*', '  ',
    ] }]);
    editor.setDecorations(box, [
      { range: new Range(0, 0, 0, 13), hoverMessage: 'from *a* wide range' },
      { range: new Range(0, 9, 0, 13), hoverMessage: rich('[$(edit) Ask Ann about it](command:sayings.told?%22Ann%22)') },
    ]);
    editor.setDecorations(whole, [{ range: new Range(1, 0, 1, 1), hoverMessage: 'the whole line' }]);
    editor.setDecorations(note, [{ range: new Range(2, 9, 2, 9), hoverMessage: 'who changed it' }]);
  };
  context.subscriptions.push(
    problems, window.onDidChangeActiveTextEditor(show),
    commands.registerCommand('sayings.told', name => window.showInformationMessage('told ' + name)),
    languages.registerHoverProvider('tale', {
      provideHover(doc, position) {
        const word = doc.getText(doc.getWordRangeAtPosition(position));
        if (word === 'word') return new Hover('from a provider');
        const { range } = doc.lineAt(position);
        if (position.line === 2 && position.isEqual(range.end)) return new Hover('at the end');
      },
    }),
  );
  show(window.activeTextEditor);
};
"##,
    )
    .unwrap();
    let file = base.join("a.tale");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.sayings")
        && app.decorations.active_layers() == 4
        && app.problems.len() == 1);
    draw(cx, "");
    let editor = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    let mouse = |cx: &mut AsyncApp, (x, y): (f32, f32)| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let event = MouseMoveEvent {
                    position: point(px(x), px(y)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                };
                w.dispatch_event(PlatformInput::MouseMove(event), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // The middle of a letter, which counts lines and columns from zero.
    let place = |cx: &mut AsyncApp, line: usize, character: usize| -> (f32, f32) {
        editor.read_with(cx, |state, _| {
            let at = Pos { line, character }.byte(state.text());
            let place = state.range_to_bounds(&(at..at)).unwrap();
            let height = state.line_height().unwrap();
            let x = place.left() + height * 0.15;
            (x.into(), (place.top() + height / 2.).into())
        })
    };
    let away = place(cx, 12, 0);
    let away = (away.0 + 300., away.1);

    // Problems, then providers, then the decorations as they begin.
    let word = place(cx, 0, 5);
    mouse(cx, word);
    wait_for!(|app: &Workbench, _: &App| says(app).len() == 5);
    let said = view.read_with(cx, |app, _| says(app));
    assert_eq!(said[..3], ["Odd", "from a provider", "from *a* wide range"]);
    assert!(said[3].contains("](icon:git-commit/"), "{said:?}");
    assert!(said[3].contains(r#"<img src="face.svg""#), "{said:?}");
    assert_eq!(said[4], "*second*");
    rest(cx, 300).await;
    draw(cx, "decoration-hovers-word");

    // A link starts the command of the extension.
    mouse(cx, away);
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
    let deep = place(cx, 0, 10);
    mouse(cx, deep);
    wait_for!(|app: &Workbench, _: &App| says(app).len() == 2);
    draw(cx, "decoration-hovers-link");
    let frame = view.read_with(cx, |app, _| app.hovers.card.as_ref().unwrap().frame.get());
    let frame = frame.unwrap();
    let line = editor.read_with(cx, |state, _| f32::from(state.line_height().unwrap()));
    click(cx, frame.x + 70., frame.y + frame.h - 4. - line / 2.);
    wait_for!(|app: &Workbench, _: &App| {
        let mut shown = app.notices.list.items().iter();
        shown.any(|notice| notice.text.shown.contains("told Ann"))
    });

    // The card stays after a click in it, until someone clicks elsewhere.
    click(cx, away.0, away.1);
    mouse(cx, away);
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
    // A whole line speaks everywhere, and a text beside it does, too.
    let whole = place(cx, 1, 6);
    mouse(cx, whole);
    wait_for!(|app: &Workbench, _: &App| says(app) == ["the whole line"]);
    mouse(cx, away);
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
    let end = place(cx, 2, 9);
    mouse(cx, (end.0 + line * 5., end.1));
    wait_for!(|app: &Workbench, _: &App| says(app) == ["at the end", "who changed it"]);
    draw(cx, "decoration-hovers-beside");
    println!(
        "Verified hovers over decorations: their order, icons, pictures, commands in links, whole lines and texts beside them."
    );
}

async fn rest(cx: &mut AsyncApp, time: u64) {
    let time = Duration::from_millis(time);
    cx.background_executor().timer(time).await;
}
