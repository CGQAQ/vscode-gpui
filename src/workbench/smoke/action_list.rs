//! The list of code actions with the keys, the mouse, a filter, groups that
//! close, own shortcuts and what can't run.
use super::{pairs_probe::*, *};
use crate::workbench::action_list::Line;
use gpui::{AsyncApp, MouseMoveEvent, PlatformInput, point};

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = pairs_probe::launch(root);
    let base = root.with_file_name("pairs");
    fs::write(base.join("main.js"), "let wrong = other;\nuse(wrong);\n").unwrap();
    let extension = root.with_file_name("actions-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"actions","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, window, CodeAction, CodeActionKind, Diagnostic, Range, WorkspaceEdit } = require('vscode');
exports.activate = context => {
  const { QuickFix, RefactorExtract, RefactorRewrite, RefactorMove, SourceOrganizeImports } = CodeActionKind;
  const word = new Range(0, 4, 0, 9);
  const action = (title, kind, more) => Object.assign(new CodeAction(title, kind), {
    command: { command: 'actions.done', title, arguments: [title] } }, more);
  context.subscriptions.push(
    commands.registerCommand('actions.done', title => window.showInformationMessage(title)),
    languages.registerCodeActionsProvider('javascript', {
      provideCodeActions(doc) {
        const edit = new WorkspaceEdit();
        edit.replace(doc.uri, word, 'right');
        return [
          action('Correct the name', QuickFix, { diagnostics: [new Diagnostic(word, 'Wrong name')], isPreferred: true }),
          action('Ignore this problem', QuickFix),
          action('Extract to constant', RefactorExtract),
          action('Extract to method', RefactorExtract.append('method')),
          action('Use the right word', RefactorRewrite, { edit, command: undefined }),
          action('Move to a new file', RefactorMove, { disabled: { reason: 'Select a function first' } }),
          action('Sort imports', SourceOrganizeImports),
        ];
      },
    }, {
      providedCodeActionKinds: [QuickFix, CodeActionKind.Refactor, SourceOrganizeImports],
      documentation: [{ kind: CodeActionKind.Refactor,
        command: { command: 'actions.done', title: 'Learn about refactorings', arguments: ['page'] } }],
    }));
};
",
    )
    .unwrap();
    launch.extensions.push(extension);
    launch
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for one in keys {
            key(cx, one);
            draw(cx, "");
        }
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                app.command(&Cmd(id), w, cx);
            })
            .unwrap();
    };
    let chosen = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let model = &app.action_list.open.as_ref().unwrap().model;
            match model.chosen {
                Some(Line::Action(ix)) => model.items[ix].label.clone(),
                Some(Line::Group(group)) => format!("[{}]", model.groups[group].title),
                None => String::new(),
            }
        })
    };
    let marked =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.action_marks(editor(app), cx));
    let place = |cx: &mut AsyncApp, line: Line| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let places = app.action_list.places.borrow();
            let bounds = places.iter().find(|(other, _)| *other == line).unwrap().1;
            (f32::from(bounds.center().x), f32::from(bounds.center().y))
        })
    };
    let has_keyboard = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| editor(app).focus_handle(cx).is_focused(w))
            .unwrap()
    };
    let count =
        |count: usize| move |app: &Workbench, _: &App| app.action_list.titles().len() == count;
    let closed = |app: &Workbench, _: &App| app.action_list.open.is_none();
    let told = |text: &'static str| {
        move |app: &Workbench, _: &App| (app.toast.as_ref()).is_some_and(|(_, said)| said == text)
    };
    let file = root.with_file_name("pairs").join("main.js");
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.actions"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let at = Pos {
                line: 0,
                character: 6,
            };
            assert!(app.open_file(&file, Some(at), w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.code_actions.allows(code_actions::REFACTOR));

    // Actions for the whole file are only in the list of all actions.
    press(
        cx,
        &[if cfg!(target_os = "macos") {
            "cmd-."
        } else {
            "ctrl-."
        }],
    );
    wait_for!(count(5));
    press(cx, &["escape"]);
    run(cx, code_actions::ANY);
    wait_for!(count(6));
    draw(cx, "actions-list");

    // The first action is chosen, and the text shows what it is about.
    view.read_with(cx, |app, _| {
        let open = app.action_list.open.as_ref().unwrap();
        let titles: Vec<_> = open
            .model
            .groups
            .iter()
            .map(|group| &*group.title)
            .collect();
        let all = ["Quick Fix", "Extract", "Rewrite", "Move", "Source Action"];
        assert_eq!(titles, all);
        let label = match cfg!(target_os = "macos") {
            true => "⇧⌥O",
            false => "Shift+Alt+O",
        };
        assert_eq!(open.keys[6].as_deref(), Some(label));
        assert_eq!(app.action_list.context().map(|fact| fact.1), [true, false]);
    });
    assert_eq!(chosen(cx), "Correct the name");
    assert_eq!(marked(cx), std::slice::from_ref(&(4..9)));
    press(cx, &["down", "down"]);
    assert_eq!(chosen(cx), "Extract to constant");
    assert!(marked(cx).is_empty());

    // Left closes a group. Its title can be chosen then.
    press(cx, &["left"]);
    assert_eq!(chosen(cx), "[Extract]");
    draw(cx, "actions-closed-group");
    press(cx, &["down"]);
    assert_eq!(chosen(cx), "Use the right word");
    press(cx, &["up", "right"]);
    assert_eq!(chosen(cx), "Extract to constant");
    press(cx, &["left", "space"]);
    assert_eq!(chosen(cx), "Extract to constant");
    let (x, y) = place(cx, Line::Group(0));
    click(cx, x, y);
    wait_for!(count(4));
    assert_eq!(chosen(cx), "Extract to constant");
    let (x, y) = place(cx, Line::Group(0));
    click(cx, x, y);
    wait_for!(count(6));

    // Letters filter, and find words anywhere in a title.
    for letter in ["t", "h", "e", "space", "r"] {
        press(cx, &[letter]);
    }
    draw(cx, "actions-filter");
    view.read_with(cx, |app, cx| {
        let open = app.action_list.open.as_ref().unwrap();
        assert_eq!(open.query.read(cx).value(), "the r");
        assert_eq!(app.action_list.titles(), ["Use the right word"]);
        assert_eq!(app.action_list.context().map(|fact| fact.1), [true, true]);
    });
    press(cx, &["x"]);
    draw(cx, "actions-nothing-found");
    view.read_with(cx, |app, _| assert!(app.action_list.titles().is_empty()));
    press(cx, &["escape"]);
    view.read_with(cx, |app, _| {
        assert_eq!(app.action_list.titles().len(), 6);
    });
    press(cx, &["escape"]);
    view.read_with(cx, |app, _| assert!(app.action_list.open.is_none()));
    assert!(has_keyboard(cx));

    // What can't run says why. The page of the extension is a link.
    run(cx, code_actions::REFACTOR);
    wait_for!(count(3));
    draw(cx, "actions-refactor");
    view.update(cx, |app, cx| app.toggle_disabled_actions(cx));
    wait_for!(count(4));
    draw(cx, "actions-disabled");
    press(cx, &["up"]);
    assert_eq!(chosen(cx), "Use the right word");
    view.update(cx, |app, cx| app.toggle_disabled_actions(cx));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_action_help(0, w, cx))
        .unwrap();
    wait_for!(told("page"));
    assert!(has_keyboard(cx));

    // The mouse chooses a row, and a click runs it. A click elsewhere closes
    // the list.
    run(cx, code_actions::FIX);
    wait_for!(count(5));
    let (x, y) = place(cx, Line::Action(1));
    handle
        .update(cx, |_, w, cx| {
            let event = MouseMoveEvent {
                position: point(px(x), px(y)),
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseMove(event), cx);
        })
        .unwrap();
    assert_eq!(chosen(cx), "Ignore this problem");
    click(cx, x, y);
    wait_for!(told("Ignore this problem"));
    run(cx, code_actions::FIX);
    wait_for!(count(5));
    click(cx, x + 400., y + 200.);
    wait_for!(closed);

    // Own shortcuts for a kind of action are shown, and the commands of the
    // list can have other keys.
    let keymap = settings::profile().unwrap().join("keybindings.json");
    let map = json!([
        {"key": "f9", "command": "editor.action.refactor", "args": {"kind": "refactor.extract.method"}},
        {"key": "f8", "command": "selectNextCodeAction", "when": "codeActionMenuVisible"},
        {"key": "down", "command": "-selectNextCodeAction"},
    ]);
    fs::write(keymap, map.to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_user_keys());
    run(cx, code_actions::FIX);
    wait_for!(count(5));
    view.read_with(cx, |app, _| {
        let open = app.action_list.open.as_ref().unwrap();
        assert_eq!(
            (open.keys[2].as_deref(), open.keys[3].as_deref()),
            (None, Some("F9"))
        );
    });
    press(cx, &["f8", "down"]);
    assert_eq!(chosen(cx), "Ignore this problem");
    draw(cx, "actions-own-keys");

    // The other key shows the changes first.
    press(cx, &["f8", "f8", "f8"]);
    assert_eq!(chosen(cx), "Use the right word");
    press(
        cx,
        &[if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "ctrl-enter"
        }],
    );
    wait_for!(|app: &Workbench, _: &App| app.refactor.live.is_some());
    draw(cx, "actions-preview");
    println!(
        "Verified the list of code actions: keys, groups that close, a filter, disabled actions, pages, the mouse, own shortcuts and a preview."
    );
}
