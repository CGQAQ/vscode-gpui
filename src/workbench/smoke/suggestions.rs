//! The list of suggestions and its panel, their sizes and places, the keys
//! that accept a suggestion, Tab without a list, and grey text.
use super::*;
use completions::{Details, State};
use gpui::{AsyncApp, Bounds, Pixels};
use gpui_kit::component::input::{EditorMode, InputModeKind};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("kitchen");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("a.recipe"), "\n".repeat(120)).unwrap();
    let extension = root.with_file_name("suggesting-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"kitchen","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "languages":[{"id":"recipe","extensions":[".recipe"]}],
            "snippets":[{"language":"recipe","path":"./recipe.json"}]
        }
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("recipe.json"),
        r#"{ "Dough":{"prefix":"dough","body":["dough(${1:flour}) {","\t$0","}"],"description":"Mix a dough"} }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r##"
const vscode = require('vscode');
const { languages, window, CompletionItem, CompletionItemKind: Kind, CompletionItemTag, MarkdownString, SnippetString,
  SignatureHelp, SignatureInformation } = vscode;
let asked = 0;
const item = (label, kind, extra = {}) => Object.assign(new CompletionItem(label, kind), extra);
const steps = Array.from({ length: 40 }, (_, n) => `${n + 1}. Wait for step *${n + 1}*`).join('\n');
exports.activate = context => {
  context.subscriptions.push(
    languages.registerCompletionItemProvider('recipe', {
      async provideCompletionItems(doc, position) {
        asked++;
        const line = doc.lineAt(position).text;
        if (line.startsWith('wait')) await new Promise(done => setTimeout(done, 3000));
        if (line.includes('.')) return ['flour', 'salt'].map(name => item(name, Kind.Property, { detail: 'grams' }));
        return [
          item({ label: 'bake', detail: '(minutes)', description: 'oven' }, Kind.Method, {
            detail: 'bake(minutes: number): Bread', commitCharacters: ['(', '.'],
            documentation: new MarkdownString('Puts it in the **oven**.\n\n```js\nbake(20)\n```\n\n' + steps),
          }),
          item('basil', Kind.Variable, { detail: 'a much longer text about this herb than fits into the usual list' }),
          item('batter', Kind.Class, { insertText: new SnippetString('batter {\n\t$1\n}') }),
          item('berry', Kind.Color, { documentation: '#aa3366' }),
          item('bread.txt', Kind.File),
          item('bowls', Kind.Folder, { detail: 'asked ' + asked }),
          item('burnt', Kind.Variable, { tags: [CompletionItemTag.Deprecated] }),
        ];
      },
    }, '.'),
    languages.registerSignatureHelpProvider('recipe', {
      provideSignatureHelp: () => Object.assign(new SignatureHelp(), {
        signatures: ['bake(minutes)', 'bake(minutes, degrees)'].map(text => new SignatureInformation(text)),
        activeSignature: 0, activeParameter: 0,
      }),
    }, '('),
  );
  window.showInformationMessage('kitchen ready');
};
"##,
    )
    .unwrap();
    let file = base.join("a.recipe");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

fn selected(app: &Workbench) -> Option<&str> {
    Some(app.completion.focused()?.data.label.as_str())
}

fn open(app: &Workbench) -> bool {
    let shown = |menu: &completions::Menu| menu.state == State::Open;
    app.completion.menu().is_some_and(shown)
}

fn known(app: &Workbench) -> bool {
    app.completion.focused().is_some_and(|item| {
        let details = app.completion.details(item.data.id);
        matches!(details, Some(Details::Known(_)))
    })
}

fn frames(app: &Workbench) -> (Bounds<Pixels>, Option<Bounds<Pixels>>) {
    app.completion.frames.get().unwrap()
}

fn size(app: &Workbench) -> (f32, f32) {
    let (list, _) = frames(app);
    (list.size.width.into(), list.size.height.into())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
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
    let keys = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
    };
    let line = |app: &Workbench, line: usize| {
        let doc = app.tabs[app.active].doc().unwrap();
        doc.text.lines().nth(line).unwrap_or_default().to_owned()
    };
    // An empty line without any list.
    let fresh = |cx: &mut AsyncApp, line: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.cancel_completion(cx);
                app.dismiss_signature(cx);
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |state, cx| {
                    state.replace_all("\n".repeat(120), w, cx);
                    state.set_selected_range(line..line, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let grey = |app: &Workbench, cx: &App| {
        let editor = &app.tabs[app.active].doc().unwrap().editor;
        let text = app
            .completion
            .ghost_text(editor.entity_id(), editor.read(cx).cursor());
        text.map(str::to_owned)
    };
    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("fixture.kitchen") && app.active_path().is_some()
    );

    // More letters narrow the list. Nobody is asked for another one.
    fresh(cx, 3);
    key(cx, "b");
    wait_for!(|app: &Workbench, _: &App| open(app) && suggested(app).len() == 7);
    key(cx, "o");
    view.read_with(cx, |app, _| {
        assert!(open(app));
        let bowls = app.completion.focused().unwrap();
        assert_eq!(bowls.data.label, "bowls");
        assert_eq!(bowls.data.detail.as_deref(), Some("asked 1"));
    });

    // The list, its panel, and why a suggestion is where it is.
    fresh(cx, 3);
    key(cx, "b");
    wait_for!(|app: &Workbench, _: &App| open(app) && suggested(app).len() == 7);
    draw(cx, "suggestion-list");
    view.read_with(cx, |app, _| {
        let names = [
            "bake",
            "basil",
            "batter",
            "berry",
            "bowls",
            "bread.txt",
            "burnt",
        ];
        assert_eq!(suggested(app), names);
        assert_eq!(selected(app), Some("bake"));
        assert!(frames(app).1.is_none());
    });
    key(cx, "ctrl-space");
    wait_for!(|app: &Workbench, _: &App| known(app));
    draw(cx, "");
    draw(cx, "suggestion-details");
    view.read_with(cx, |app, _| {
        let (list, panel) = frames(app);
        let panel = panel.unwrap();
        assert!(panel.left() >= list.right() - px(2.));
        assert!((f32::from(panel.top() - list.top())).abs() < 2.);
    });
    keys(cx, &["ctrl-alt-space", "pagedown", "pagedown"]);
    draw(cx, "suggestion-details-focused");
    view.read_with(cx, |app, _| {
        assert_eq!(selected(app), Some("bake"));
        assert!(app.completion.panel.focused);
        assert!(app.completion.panel.scroll.offset().y < px(-100.));
    });
    keys(cx, &["ctrl-alt-space", "ctrl-/"]);
    draw(cx, "suggestion-explained");
    keys(cx, &["ctrl-/", "down", "down", "down"]);
    wait_for!(|app: &Workbench, _: &App| known(app));
    draw(cx, "suggestion-colour");
    view.read_with(cx, |app, _| assert_eq!(selected(app), Some("berry")));

    // Every edge can be moved, and the size of the list stays.
    let (list, panel) = view.read_with(cx, |app, _| frames(app));
    let panel = panel.unwrap();
    let (x, y) = (panel.right().into(), panel.center().y.into());
    // The window ends before the pointer does.
    drag(cx, x, y, x + 60., y);
    draw(cx, "");
    let panel = view.read_with(cx, |app, _| frames(app).1.unwrap());
    let grown = f32::from(panel.right()) - x;
    assert!((1. ..60.).contains(&grown), "{grown}");
    drag(cx, panel.right().into(), y, x - 80., y);
    draw(cx, "");
    view.read_with(cx, |app, _| {
        let panel = frames(app).1.unwrap();
        assert!((f32::from(panel.right()) - x + 80.).abs() < 2., "{panel:?}");
    });
    let before = view.read_with(cx, |app, _| size(app));
    let (x, y) = (list.right().into(), list.bottom().into());
    drag(cx, x, y, x + 50., y - 45.);
    draw(cx, "suggestion-resized");
    let after = view.read_with(cx, |app, _| size(app));
    assert!(
        (after.0 - before.0 - 50.).abs() < 2.,
        "{before:?} {after:?}"
    );
    assert!(
        (before.1 - after.1 - 45.).abs() < 2.,
        "{before:?} {after:?}"
    );
    keys(cx, &["escape", "backspace", "b"]);
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "");
    view.read_with(cx, |app, _| assert_eq!(size(app), after));
    let (list, _) = view.read_with(cx, |app, _| frames(app));
    click(cx, list.right().into(), list.center().y.into(), 2);
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(size(app), (before.0, after.1));
    });
    command(cx, "editor.action.resetSuggestSize");
    draw(cx, "");
    view.read_with(cx, |app, _| assert_eq!(size(app), before));

    // A bar with keys, a list as wide as its texts, and one above the line.
    key(cx, "ctrl-space");
    set(cx, "editor.suggest.showStatusBar", json!(true));
    set(cx, "editor.suggest.fitWidthToDetails", json!(true));
    draw(cx, "suggestion-status-bar");
    view.read_with(cx, |app, _| {
        assert!(frames(app).1.is_none());
        assert!(size(app).0 > before.0 && size(app).1 > before.1);
    });
    set(cx, "editor.suggest.fitWidthToDetails", json!(false));
    set(cx, "editor.suggest.showStatusBar", json!(false));
    let last = view.read_with(cx, |app, cx| {
        let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
        let bottom = f32::from(editor.text_bounds().unwrap().size.height);
        (bottom / f32::from(editor.line_height().unwrap())) as usize - 3
    });
    fresh(cx, last);
    key(cx, "b");
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "suggestion-above");
    view.read_with(cx, |app, cx| {
        let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
        let line = editor.row_bounds(last).unwrap().top();
        assert!(frames(app).0.bottom() <= line + px(2.));
    });

    // Waiting and finding nothing, which only a command says.
    fresh(cx, 3);
    keys(cx, &["w", "a", "i", "t", "escape", "space", "ctrl-space"]);
    wait_for!(|app: &Workbench, _: &App| app
        .completion
        .menu()
        .is_some_and(|menu| menu.state == State::Loading));
    draw(cx, "suggestion-loading");
    wait_for!(|app: &Workbench, _: &App| open(app));
    fresh(cx, 3);
    keys(cx, &["q", "q"]);
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    view.read_with(cx, |app, _| assert!(app.completion.menu().is_none()));
    key(cx, "ctrl-space");
    wait_for!(|app: &Workbench, _: &App| app
        .completion
        .menu()
        .is_some_and(|menu| menu.state == State::Empty));
    draw(cx, "suggestion-none");

    // Characters that accept, and keys that are faster than the answer.
    fresh(cx, 3);
    keys(cx, &["b", "a"]);
    wait_for!(|app: &Workbench, _: &App| open(app) && selected(app) == Some("bake"));
    key(cx, "(");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "bake()");
    wait_for!(|app: &Workbench, _: &App| app.signatures.visible.is_some());
    draw(cx, "");
    keys(cx, &["down", "down"]);
    view.read_with(cx, |app, _| {
        assert_eq!(app.signatures.visible.as_ref().unwrap().index, 0);
    });
    set(cx, "editor.parameterHints.cycle", json!(false));
    keys(cx, &["down", "down"]);
    view.read_with(cx, |app, _| assert!(app.signatures.visible.is_none()));
    set(cx, "editor.parameterHints.enabled", json!(false));
    set(cx, "editor.acceptSuggestionOnCommitCharacter", json!(false));
    fresh(cx, 3);
    keys(cx, &["b", "a"]);
    wait_for!(|app: &Workbench, _: &App| open(app));
    key(cx, "(");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "ba()");
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    view.read_with(cx, |app, _| assert!(app.signatures.visible.is_none()));
    fresh(cx, 3);
    keys(cx, &["b", "a", "s"]);
    wait_for!(|app: &Workbench, _: &App| open(app) && selected(app) == Some("basil"));
    keys(cx, &["tab", "space", "x", "y"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "basil xy");
    fresh(cx, 3);
    keys(cx, &["b", "a", "t"]);
    wait_for!(|app: &Workbench, _: &App| open(app));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "batter {" && line(app, 5) == "}");
    set(cx, "editor.acceptSuggestionOnEnter", json!("off"));
    fresh(cx, 3);
    keys(cx, &["b", "a", "s"]);
    wait_for!(|app: &Workbench, _: &App| open(app));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "bas" && !open(app));

    // Tab completes words without a list, or only snippets.
    set(cx, "editor.quickSuggestions", json!(false));
    set(cx, "editor.tabCompletion", json!("on"));
    fresh(cx, 3);
    keys(cx, &["b", "a", "tab"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "bake");
    key(cx, "tab");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "basil");
    key(cx, "shift-tab");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "bake");
    view.read_with(cx, |app, _| assert!(app.completion.menu().is_none()));
    set(cx, "editor.tabCompletion", json!("onlySnippets"));
    fresh(cx, 3);
    keys(cx, &["d", "o", "u", "g", "h"]);
    wait_for!(
        |app: &Workbench, cx: &App| app.suggest_context(cx).get("hasSnippetCompletions")
            == Some("true")
    );
    key(cx, "tab");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "dough(flour) {");
    fresh(cx, 3);
    keys(cx, &["b", "a", "tab"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 3).trim_end() == "ba" && line(app, 3).len() > 2);
    set(cx, "editor.tabCompletion", json!("off"));

    // Grey text for the selected row, or instead of the list.
    set(cx, "editor.quickSuggestions", json!(true));
    set(cx, "editor.suggest.preview", json!(true));
    fresh(cx, 3);
    keys(cx, &["b", "a"]);
    wait_for!(|app: &Workbench, cx: &App| open(app) && grey(app, cx).as_deref() == Some("ke"));
    key(cx, "down");
    key(cx, "down");
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
        EditorMode::has_inline_completion(editor)
            && grey(app, cx).as_deref() == Some("tter {\n\t\n}")
    });
    draw(cx, "suggestion-preview");
    key(cx, "escape");
    view.read_with(cx, |app, cx| assert_eq!(grey(app, cx), None));
    set(cx, "editor.suggest.preview", json!(false));
    set(cx, "editor.quickSuggestions", json!("inline"));
    fresh(cx, 3);
    keys(cx, &["b", "a"]);
    wait_for!(|app: &Workbench, cx: &App| grey(app, cx).as_deref() == Some("ke"));
    draw(cx, "suggestion-grey");
    view.read_with(cx, |app, _| assert!(app.completion.menu().is_none()));
    key(cx, "alt-]");
    view.read_with(cx, |app, cx| {
        assert_eq!(grey(app, cx).as_deref(), Some("sil"))
    });
    keys(cx, &["alt-]", "cmd-right"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "batter");
    fresh(cx, 3);
    keys(cx, &["b", "e"]);
    wait_for!(|app: &Workbench, cx: &App| grey(app, cx).as_deref() == Some("rry"));
    key(cx, "tab");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "berry");
    fresh(cx, 3);
    keys(cx, &["b", "e"]);
    wait_for!(|app: &Workbench, cx: &App| grey(app, cx).is_some());
    key(cx, "escape");
    view.read_with(cx, |app, cx| {
        assert_eq!(grey(app, cx), None);
        assert_eq!(line(app, 3), "be");
    });

    // The last choice comes first the next time.
    set(cx, "editor.quickSuggestions", json!(true));
    set(cx, "editor.suggestSelection", json!("recentlyUsed"));
    fresh(cx, 3);
    keys(cx, &["b", "u"]);
    wait_for!(|app: &Workbench, _: &App| open(app) && selected(app) == Some("burnt"));
    key(cx, "tab");
    wait_for!(|app: &Workbench, _: &App| line(app, 3) == "burnt");
    fresh(cx, 3);
    key(cx, "b");
    wait_for!(|app: &Workbench, _: &App| open(app));
    view.read_with(cx, |app, _| assert_eq!(selected(app), Some("burnt")));
    // Settings leave kinds out.
    set(cx, "editor.suggest.showFiles", json!(false));
    set(cx, "editor.suggest.showDeprecated", json!(false));
    let rest = ["bake", "basil", "batter", "berry", "bowls"];
    for _ in 0..20 {
        // The host reads its settings from their file.
        fresh(cx, 3);
        key(cx, "b");
        wait_for!(|app: &Workbench, _: &App| open(app));
        if view.read_with(cx, |app, _| suggested(app) == rest) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(200))
            .await;
    }
    view.read_with(cx, |app, _| assert_eq!(suggested(app), rest));
    println!(
        "Verified suggestion details, sizes, places, keys, commit characters, Tab completion, grey text and memory."
    );
}
