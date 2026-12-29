//! Hovers with the mouse and the keyboard, what they say and offer, the
//! lightbulb, the commands for code actions, and long inlay hints.
use super::*;
use completions::layout::Frame;
use gpui::{AsyncApp, Modifiers, MouseMoveEvent, PlatformInput, point};
use hovers::{Fixes, Says};

const TEXT: &str = "say word deep slow
oops many
    oops
 lone

 x
word end
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("library");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("a.tale"), TEXT.to_owned() + &"\n".repeat(60)).unwrap();
    fs::write(base.join("b.tale"), "word\nthe definition of word\n").unwrap();
    let long = "word ".to_owned() + &"a".repeat(10_000) + "\n";
    fs::write(base.join("long.tale"), long).unwrap();
    let extension = root.with_file_name("telling-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"library","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"languages":[{"id":"tale","extensions":[".tale"]}]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r##"
const vscode = require('vscode');
const { commands, languages, window, workspace, CodeAction, CodeActionKind: Kind, Diagnostic, DiagnosticSeverity,
  DiagnosticRelatedInformation, Hover, InlayHint, Location, MarkdownString, Position, Range, Uri, VerboseHover,
  WorkspaceEdit } = vscode;
const long = Array.from({ length: 60 }, (_, n) => `${n + 1}. Page *${n + 1}*`).join('\n');
const wide = '```js\nword(' + Array.from({ length: 60 }, (_, n) => 'argument' + n).join(', ') + ')\n```';
const action = (doc, title, kind, text, more) => {
  const result = new CodeAction(title, kind);
  result.edit = new WorkspaceEdit();
  result.edit.insert(doc.uri, new Position(doc.lineCount - 1, 0), text + '\n');
  return Object.assign(result, more);
};
exports.activate = context => {
  const problems = languages.createDiagnosticCollection('tale');
  const other = Uri.joinPath(workspace.workspaceFolders[0].uri, 'b.tale');
  const at = (doc, position) => doc.getWordRangeAtPosition(position);
  const check = doc => {
    if (doc.languageId !== 'tale' || !doc.getText().includes('oops many')) return;
    const found = (line, from, to, text, severity) =>
      Object.assign(new Diagnostic(new Range(line, from, line, to), text, severity), { source: 'reader' });
    const oops = found(1, 0, 4, 'This word is wrong.\nTry another one.', DiagnosticSeverity.Error);
    oops.code = { value: 'R1', target: Uri.parse('https://example.org/R1') };
    oops.relatedInformation = [new DiagnosticRelatedInformation(new Location(other, new Position(1, 4)), 'It is right here')];
    const lone = found(3, 1, 5, 'Alone', DiagnosticSeverity.Warning);
    lone.code = 7;
    problems.set(doc.uri, [found(1, 0, 4, 'Also odd', DiagnosticSeverity.Information), oops, lone]);
  };
  context.subscriptions.push(
    problems,
    workspace.onDidOpenTextDocument(check), workspace.onDidChangeTextDocument(event => check(event.document)),
    commands.registerCommand('tale.told', () => window.showInformationMessage('told')),
    languages.registerHoverProvider('tale', {
      async provideHover(doc, position, token, context) {
        const word = doc.getText(at(doc, position));
        const text = new MarkdownString(`# Word\n\nA **bold** word, \`code\` and a [command](command:tale.told).\n\n${wide}\n\n${long}`);
        text.isTrusted = true;
        if (word === 'word') return new Hover(text);
        if (word === 'say') return new Hover(['first', 'second']);
        if (word === 'slow') {
          await new Promise(done => setTimeout(done, 1500));
          return new Hover('finally');
        }
        if (word !== 'deep') return;
        const before = context?.previousHover?.contents[0];
        const level = before ? Number((before.value ?? before).at(-1)) + (context.verbosityDelta ?? 0) : 0;
        return new VerboseHover('level ' + level, at(doc, position), level < 2, level > 0);
      },
    }),
    languages.registerDefinitionProvider('tale', {
      provideDefinition: (doc, position) =>
        doc.getText(at(doc, position)) === 'word' ? new Location(other, new Range(1, 0, 1, 26)) : undefined,
    }),
    languages.registerInlayHintsProvider('tale', {
      provideInlayHints: doc => doc.getText().startsWith('say')
        ? [new InlayHint(new Position(5, 2), 'a rather long hint'), new InlayHint(new Position(5, 2), 'more of it')] : [],
    }),
    languages.registerCodeActionsProvider('tale', {
      provideCodeActions(doc, range) {
        const word = doc.getText(at(doc, range.start));
        if (word === 'many') return [
          action(doc, 'Extract it', Kind.RefactorExtract, 'extracted'),
          action(doc, 'Inline it', Kind.RefactorInline, 'inlined'),
          action(doc, 'Sort everything', Kind.SourceOrganizeImports, 'sorted'),
        ];
        if (word === 'oops') return [
          action(doc, 'Say something else', Kind.QuickFix, 'other'),
          action(doc, 'Say sorry', Kind.QuickFix, 'sorry', { isPreferred: true }),
        ];
        if (word === 'deep') return [action(doc, 'Dig', Kind.RefactorRewrite, 'dug')];
      },
    }, { providedCodeActionKinds: [Kind.QuickFix, Kind.Refactor, Kind.SourceOrganizeImports] }),
  );
  workspace.textDocuments.forEach(check);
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

/// What the visible hover says, one text for each part.
pub(super) fn says(app: &Workbench) -> Vec<String> {
    let parts = app.hovers.card.iter().flat_map(|card| &card.parts);
    let text = parts.flat_map(|part| match &part.says {
        Says::Color(_) => vec![],
        Says::Problem(problem) => vec![problem.message.clone()],
        Says::Texts { hover, .. } => hover.contents.iter().map(|t| t.value.clone()).collect(),
        Says::Loading => vec!["Loading...".to_owned()],
    });
    text.collect()
}

fn frame(app: &Workbench) -> Frame {
    app.hovers.card.as_ref().unwrap().frame.get().unwrap()
}

fn text(app: &Workbench) -> &str {
    &app.tabs[app.active].doc().unwrap().text
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..120 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                rest(cx, 40).await;
            }
            let output = view.read_with(cx, |app, _| (says(app), app.output.clone()));
            assert!(
                view.read_with(cx, $condition),
                "{}: {output:?}",
                stringify!($condition)
            );
        }};
    }
    async fn rest(cx: &mut AsyncApp, time: u64) {
        let time = Duration::from_millis(time);
        cx.background_executor().timer(time).await;
    }
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &str, args: Value| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.native_command(id, &args, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let keys = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        draw(cx, "");
    };
    let editor = |app: &Workbench| app.tabs[app.active].doc().unwrap().editor.clone();
    // The middle of a letter, which counts lines and columns from zero.
    let place = |cx: &mut AsyncApp, line: usize, character: usize| -> (f32, f32) {
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            let editor = editor(app);
            let state = editor.read(cx);
            let start = Pos { line, character }.byte(state.text());
            let bounds = state.range_to_bounds(&(start..start + 1)).unwrap();
            let height = state.line_height().unwrap();
            (
                bounds.center().x.into(),
                (bounds.top() + height / 2.).into(),
            )
        })
    };
    let mouse_with = |cx: &mut AsyncApp, (x, y): (f32, f32), modifiers: Modifiers| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let event = MouseMoveEvent {
                    position: point(px(x), px(y)),
                    pressed_button: None,
                    modifiers,
                };
                w.dispatch_event(PlatformInput::MouseMove(event), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let mouse = |cx: &mut AsyncApp, at: (f32, f32)| mouse_with(cx, at, Modifiers::default());
    let cursor = |cx: &mut AsyncApp, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.dismiss(w, cx);
                app.focus_editor(w, cx);
                let editor = editor(app);
                editor.update(cx, |state, cx| {
                    let at = Pos { line, character }.byte(state.text());
                    state.set_selected_range(at..at, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let shown = |app: &Workbench, _: &App| app.hovers.card.is_some();
    let hidden = |app: &Workbench, _: &App| app.hovers.card.is_none();
    let focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.hovers.has_keyboard(w, cx))
            .unwrap()
    };
    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("fixture.library") && app.active_path().is_some()
    );
    wait_for!(|app: &Workbench, _: &App| app.problems.len() == 3
        && app.code_actions.features.editor_has_hover_provider);

    // The mouse waits, stays, and goes away.
    let (word, away) = (place(cx, 0, 5), place(cx, 20, 0));
    let away = (away.0 + 300., away.1);
    mouse(cx, word);
    rest(cx, 80).await;
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    wait_for!(|app: &Workbench, _: &App| says(app).concat().contains("A **bold** word"));
    draw(cx, "hover-mouse");
    let card = view.read_with(cx, |app, cx| {
        let card = frame(app);
        // The first line has no room above it.
        assert!(card.y > word.1, "{card:?} {word:?}");
        assert!(
            card.x < word.0 && card.w <= 800. && card.h > 100.,
            "{card:?}"
        );
        assert_eq!(app.hovers.marked(&editor(app)), Some(4..8));
        assert!(editor(app).read(cx).hover_popover().is_none());
        card
    });
    mouse(cx, (card.x + 40., card.y + 30.));
    rest(cx, 500).await;
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_some()));
    let left = std::time::Instant::now();
    mouse(cx, away);
    rest(cx, 60).await;
    let is_there = view.read_with(cx, |app, _| app.hovers.card.is_some());
    // On a busy computer the rest can take longer than the hover stays.
    assert!(is_there || left.elapsed() > Duration::from_millis(250));
    wait_for!(hidden);
    set(cx, "editor.hover.sticky", json!(false));
    mouse(cx, word);
    wait_for!(shown);
    mouse(cx, away);
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    set(cx, "editor.hover.sticky", json!(true));
    set(cx, "editor.hover.delay", json!(1000));
    mouse(cx, word);
    rest(cx, 600).await;
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    wait_for!(shown);
    set(cx, "editor.hover.delay", json!(100));
    let outside = (away.0, away.1);
    click(cx, outside.0, outside.1);
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));

    // Never, or only with a key.
    set(cx, "editor.hover.enabled", json!("off"));
    mouse(cx, word);
    rest(cx, 400).await;
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    set(cx, "editor.hover.enabled", json!("onKeyboardModifier"));
    mouse(cx, away);
    mouse(cx, word);
    rest(cx, 400).await;
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    let held = view.read_with(cx, |_, cx| keystroke("cmd-k", cx).modifiers);
    mouse_with(cx, (word.0 + 1., word.1), held);
    wait_for!(shown);
    mouse(cx, away);
    wait_for!(hidden);
    set(cx, "editor.hover.enabled", json!("on"));

    // The keyboard shows, enters, scrolls and leaves a hover.
    cursor(cx, 0, 5);
    keys(cx, &["cmd-k", "cmd-i"]);
    wait_for!(shown);
    assert!(!focused(cx));
    keys(cx, &["cmd-k", "cmd-i"]);
    draw(cx, "hover-focused");
    assert!(focused(cx));
    let scroll = |cx: &mut AsyncApp| -> (f32, f32) {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let at = app.hovers.card.as_ref().unwrap().scroll.offset();
            (-f32::from(at.x), -f32::from(at.y))
        })
    };
    keys(cx, &["down"]);
    let line = scroll(cx).1;
    assert!(line > 10. && line < 40., "{line}");
    keys(cx, &["pagedown"]);
    let page = scroll(cx).1;
    assert!(page > line + 100., "{page}");
    keys(cx, &["pageup"]);
    assert!((scroll(cx).1 - line).abs() < 1.);
    keys(cx, &["end"]);
    let end = scroll(cx).1;
    draw(cx, "hover-end");
    assert!(end > page);
    keys(cx, &["up", "ctrl-up"]);
    assert_eq!(scroll(cx).1, 0.);
    command(cx, "editor.action.goToBottomHover", Value::Null);
    assert!((scroll(cx).1 - end).abs() < 1.);
    command(cx, "editor.action.goToTopHover", Value::Null);
    keys(cx, &["escape"]);
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    assert!(!focused(cx));
    // The editor has the keyboard again.
    keys(cx, &["right"]);
    view.read_with(cx, |app, cx| {
        assert_eq!(editor(app).read(cx).cursor(), 6);
        assert!(text(app).starts_with(TEXT));
    });
    command(
        cx,
        "editor.action.showHover",
        json!({"focus":"noAutoFocus"}),
    );
    wait_for!(shown);
    command(
        cx,
        "editor.action.showHover",
        json!({"focus":"noAutoFocus"}),
    );
    assert!(!focused(cx));
    keys(cx, &["right"]);
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    command(
        cx,
        "editor.action.showHover",
        json!({"focus":"autoFocusImmediately"}),
    );
    wait_for!(shown);
    draw(cx, "");
    assert!(focused(cx));
    command(cx, "editor.action.hideHover", Value::Null);
    draw(cx, "");
    assert!(!focused(cx));
    command(cx, "editor.action.showDefinitionPreviewHover", Value::Null);
    wait_for!(|app: &Workbench, _: &App| says(app).concat().contains("the definition of word"));
    draw(cx, "hover-definition");
    keys(cx, &["escape"]);

    // Above or below its line.
    cursor(cx, 6, 1);
    let line = place(cx, 6, 1).1;
    keys(cx, &["cmd-k", "cmd-i"]);
    wait_for!(shown);
    set(cx, "editor.hover.above", json!(false));
    view.read_with(cx, |app, _| assert!(frame(app).y > line));
    draw(cx, "hover-below");
    set(cx, "editor.hover.above", json!(true));
    keys(cx, &["left"]);

    // Short texts have a small hover, which can say more or less.
    let spot = place(cx, 0, 1);
    mouse(cx, spot);
    wait_for!(|app: &Workbench, _: &App| says(app) == ["first", "second"]);
    draw(cx, "hover-small");
    view.read_with(cx, |app, _| assert!(frame(app).w < 200.));
    let spot = place(cx, 0, 10);
    mouse(cx, spot);
    wait_for!(|app: &Workbench, _: &App| says(app) == ["level 0"]);
    draw(cx, "hover-level");
    let card = view.read_with(cx, |app, _| frame(app));
    click(cx, card.x + 13., card.y + 13.);
    wait_for!(|app: &Workbench, _: &App| says(app) == ["level 1"]);
    command(cx, "editor.action.increaseHoverVerbosityLevel", Value::Null);
    wait_for!(|app: &Workbench, _: &App| says(app) == ["level 2"]);
    command(
        cx,
        "editor.action.decreaseHoverVerbosityLevel",
        json!({"index":0}),
    );
    wait_for!(|app: &Workbench, _: &App| says(app) == ["level 1"]);
    // The click gave the hover the keyboard, and so it stays.
    mouse(cx, away);
    rest(cx, 400).await;
    assert!(focused(cx));
    keys(cx, &["escape"]);
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    let spot = place(cx, 0, 15);
    mouse(cx, spot);
    wait_for!(|app: &Workbench, _: &App| says(app) == ["Loading..."]);
    draw(cx, "hover-loading");
    wait_for!(|app: &Workbench, _: &App| says(app) == ["finally"]);

    // Problems, and what to do about them.
    let oops = place(cx, 1, 2);
    mouse(cx, oops);
    wait_for!(|app: &Workbench, _: &App| {
        let card = app.hovers.card.as_ref();
        card.is_some_and(|card| card.fixes == Fixes::Some) && says(app).len() == 2
    });
    draw(cx, "hover-problem");
    view.read_with(cx, |app, cx| {
        assert!(says(app)[0].starts_with("This word is wrong."));
        assert_eq!(says(app)[1], "Also odd");
        assert!(editor(app).read(cx).diagnostic_popover().is_none());
    });
    let status = |cx: &mut AsyncApp, x: f32| {
        let card = view.read_with(cx, |app, _| frame(app));
        click(cx, card.x + x, card.y + card.h - 12.);
        draw(cx, "");
    };
    status(cx, 150.);
    wait_for!(|app: &Workbench, _: &App| app.action_list.titles().len() == 2);
    draw(cx, "hover-fixes");
    view.read_with(cx, |app, _| {
        assert_eq!(app.action_list.titles()[0], "Say sorry");
        assert!(app.hovers.card.is_none());
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app).ends_with("sorry\n"));
    mouse(cx, away);
    let spot = place(cx, 3, 2);
    mouse(cx, spot);
    wait_for!(|app: &Workbench, _: &App| {
        let card = app.hovers.card.as_ref();
        card.is_some_and(|card| card.fixes == Fixes::None) && says(app) == ["Alone"]
    });
    draw(cx, "hover-no-fix");
    status(cx, 40.);
    wait_for!(|app: &Workbench, _: &App| app.bottom_visible && app.bottom == Bottom::Problems);
    view.read_with(cx, |app, _| {
        let panel = &app.problem_view;
        let chosen = panel.tree.selected.and_then(|row| panel.tree.marker(row));
        assert_eq!(app.problems[chosen.unwrap()].message, "Alone");
    });
    draw(cx, "hover-view-problem");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("panel"), w, cx))
        .unwrap();

    // Commands for code actions.
    let last = |app: &Workbench| text(app).lines().last().unwrap_or_default().to_owned();
    cursor(cx, 1, 1);
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-alt-."
        } else {
            "alt-shift-."
        },
    );
    wait_for!(|app: &Workbench, _: &App| text(app).matches("sorry\n").count() == 2);
    cursor(cx, 1, 6);
    key(cx, "ctrl-shift-r");
    wait_for!(|app: &Workbench, _: &App| app.action_list.titles().len() == 2);
    draw(cx, "refactor");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| last(app) == "extracted");
    key(cx, "alt-shift-o");
    wait_for!(|app: &Workbench, _: &App| last(app) == "sorted");
    let args = json!({"kind":"refactor.inline","apply":"first"});
    command(cx, "editor.action.codeAction", args);
    wait_for!(|app: &Workbench, _: &App| last(app) == "inlined");

    // The lightbulb finds a free place, and opens the list.
    let bulb = |app: &Workbench| {
        let bulb = app.code_actions.bulb.as_ref()?;
        Some((bulb.preferred, app.code_actions.place.get()?))
    };
    let find = |app: &Workbench, _: &App| bulb(app).is_some();
    let none = |app: &Workbench, _: &App| app.code_actions.bulb.is_none();
    cursor(cx, 4, 0);
    wait_for!(none);
    cursor(cx, 2, 5);
    wait_for!(|app: &Workbench, _: &App| bulb(app).is_some_and(|(preferred, _)| preferred));
    draw(cx, "lightbulb");
    let row = place(cx, 2, 5).1;
    let (_, there) = view.read_with(cx, |app, _| bulb(app).unwrap());
    assert!((f32::from(there.center().y) - row).abs() < 3., "{there:?}");
    click(cx, there.center().x.into(), there.center().y.into());
    wait_for!(|app: &Workbench, _: &App| app.action_list.titles().len() == 2);
    draw(cx, "lightbulb-list");
    cursor(cx, 1, 6);
    wait_for!(|app: &Workbench, _: &App| bulb(app).is_some_and(|(preferred, _)| !preferred));
    draw(cx, "lightbulb-plain");
    set(cx, "editor.lightbulb.enabled", json!("off"));
    wait_for!(none);
    set(cx, "editor.lightbulb.enabled", json!("on"));
    wait_for!(find);
    set(cx, "editor.lightbulb.enabled", json!("onCode"));
    // The first two lines have no free place.
    cursor(cx, 0, 10);
    let start = place(cx, 0, 0);
    wait_for!(|app: &Workbench, _: &App| bulb(app).is_some_and(|(_, at)| {
        let center = at.center();
        f32::from(center.x) < start.0 && (f32::from(center.y) - start.1).abs() < 3.
    }));
    draw(cx, "lightbulb-gutter");
    // A breakpoint on this line needs the place there. One below it doesn't.
    let toggle = |cx: &mut AsyncApp, line| {
        view.update(cx, |app, cx| {
            let path = app.active_path().unwrap().to_owned();
            app.toggle_point(path, line, cx);
        });
    };
    let in_gutter = |app: &Workbench| {
        let (_, at) = bulb(app)?;
        Some(f32::from(at.center().x) < start.0)
    };
    toggle(cx, 1);
    wait_for!(|app: &Workbench, _: &App| in_gutter(app) == Some(false));
    draw(cx, "lightbulb-breakpoint");
    toggle(cx, 1);
    wait_for!(|app: &Workbench, _: &App| in_gutter(app) == Some(true));
    toggle(cx, 2);
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| in_gutter(app)), Some(true));
    toggle(cx, 2);
    // So does a picture of an extension.
    let picture = json!({"gutter": {"picture": "none"}});
    let kind = json!({"kind": "register", "key": "bulb", "whole": false, "dark": picture, "light": picture});
    let decorate = |cx: &mut AsyncApp, update: Value| {
        view.update(cx, |app, cx| {
            app.decorate(serde_json::from_value(update).unwrap(), cx)
        });
    };
    decorate(cx, kind);
    for (row, is_free) in [(0, false), (1, true)] {
        let (path, version) = view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].text().unwrap();
            (doc.key().unwrap().to_owned(), doc.version)
        });
        decorate(
            cx,
            json!({"kind": "set", "key": "bulb", "path": path, "version": version, "ranges": [[row, 0, row, 1]]}),
        );
        wait_for!(|app: &Workbench, _: &App| in_gutter(app) == Some(is_free));
    }
    decorate(cx, json!({"kind": "dispose", "key": "bulb"}));

    // Long hints are cut off, and can have space around them.
    let hints = |app: &Workbench| -> Vec<String> {
        let hints = app.layers.shown_inlays.get(&editor(app).entity_id());
        let label = |hint: &lsp_types::InlayHint| match &hint.label {
            lsp_types::InlayHintLabel::String(text) => text.clone(),
            lsp_types::InlayHintLabel::LabelParts(parts) => {
                parts.iter().map(|part| part.value.as_str()).collect()
            }
        };
        hints.into_iter().flatten().map(label).collect()
    };
    wait_for!(|app: &Workbench, _: &App| hints(app) == ["a rather long hint", "more of it"]);
    set(cx, "editor.inlayHints.maximumLength", json!(10));
    set(cx, "editor.inlayHints.padding", json!(true));
    wait_for!(|app: &Workbench, _: &App| hints(app).concat().contains('…'));
    draw(cx, "inlay-hints-short");

    // A problem leads to a related place.
    let oops = place(cx, 1, 2);
    mouse(cx, oops);
    wait_for!(|app: &Workbench, _: &App| says(app).len() == 2);
    let card = view.read_with(cx, |app, _| frame(app));
    click(cx, card.x + 72., card.y + 62.);
    wait_for!(|app: &Workbench, cx: &App| {
        let there = app
            .active_path()
            .is_some_and(|path| path.ends_with("b.tale"));
        there && editor(app).read(cx).cursor() == "word\nthe ".len()
    });

    // The note about a very long line shows until the user has read it.
    let path = view.read_with(cx, |app, _| {
        app.active_path().unwrap().with_file_name("long.tale")
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&path, Some(Pos::default()), w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.active_path()
            .is_some_and(|path| path.ends_with("long.tale"))
    });
    cursor(cx, 0, 1);
    keys(cx, &["cmd-k", "cmd-i"]);
    let noted = |app: &Workbench| says(app).concat().contains("Tokenization is skipped");
    wait_for!(|app: &Workbench, _: &App| noted(app) && says(app).concat().contains("bold"));
    draw(cx, "hover-long-line");
    let named = |app: &Workbench| {
        says(app)
            .concat()
            .contains("editor.maxTokenizationLineLength")
    };
    assert!(!view.read_with(cx, |app, _| named(app)));
    // The setting has the word for grammars of extensions.
    set(cx, "editor.maxTokenizationLineLength", json!(5000));
    keys(cx, &["right", "cmd-k", "cmd-i"]);
    wait_for!(|app: &Workbench, _: &App| named(app));
    draw(cx, "hover-long-line-setting");
    command(cx, "editor.action.hideLongLineWarningHover", Value::Null);
    keys(cx, &["right", "cmd-k", "cmd-i"]);
    wait_for!(|app: &Workbench, _: &App| !noted(app) && says(app).concat().contains("bold"));
    println!(
        "Verified hovers with the mouse, the keyboard and commands, their settings, problems, fixes and levels, the lightbulb, code action commands and long inlay hints."
    );
}
