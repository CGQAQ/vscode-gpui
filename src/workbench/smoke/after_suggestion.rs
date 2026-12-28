//! Grey text of an extension that goes on after the selected suggestion.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::{EditorMode, InputModeKind as _};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("after-suggestion");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("words.txt"), "").unwrap();
    let extension = root.with_file_name("after-suggestion-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"after","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    // Each word of the list has something that goes on after it, except for one.
    fs::write(
        extension.join("extension.cjs"),
        r"
const { languages, CompletionItem, InlineCompletionItem, Range } = require('vscode');
const lines = ['teapot is hot', 'teaspoon of sugar'];
exports.activate = context => context.subscriptions.push(
  languages.registerCompletionItemProvider('plaintext', {
    provideCompletionItems: () => ['team', 'teapot', 'teaspoon'].map(word => new CompletionItem(word)),
  }),
  languages.registerInlineCompletionItemProvider('plaintext', {
    provideInlineCompletionItems(doc, position, { selectedCompletionInfo: selected }) {
      const start = doc.lineAt(position.line).text.slice(0, selected?.range.start.character ?? position.character);
      const text = start + (selected?.text ?? '');
      return lines.filter(line => text && line.startsWith(text) && line !== text)
        .map(line => new InlineCompletionItem(line, new Range(position.with(undefined, 0), position)));
    },
  }));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("words.txt").into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

/// The grey text, from the list or without it.
fn grey(app: &Workbench, cx: &App) -> Option<String> {
    let (id, state) = (editor(app).entity_id(), editor(app).read(cx));
    let listed = app.completion.ghost_text(id, state.cursor());
    let text = listed.or_else(|| app.inline.preview(id, state.cursor()));
    text.filter(|_| EditorMode::has_inline_completion(state))
        .map(str::to_owned)
}

fn selected(app: &Workbench) -> Option<&str> {
    let item = app.completion.focused()?;
    Some(item.data.label.as_str())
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
    // What the list has selected, and the grey text.
    macro_rules! shows {
        ($item:expr, $text:expr) => {
            wait_for!(|app: &Workbench, cx: &App| selected(app) == $item
                && grey(app, cx).as_deref() == $text);
        };
    }
    let press = |cx: &mut AsyncApp, keys: &'static str| {
        for name in keys.split(' ') {
            key(cx, name);
            draw(cx, "");
        }
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.cancel_completion(cx);
                app.cancel_inline(false, cx);
                editor(app).clone().update(cx, |state, cx| {
                    state.focus(w, cx);
                    state.replace_all(text, w, cx);
                    state.set_selections(vec![(text.len()..text.len(), false)], cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let now =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| editor(app).read(cx).text().to_string());
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.after")
        && app.inline.asks()
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("words.txt")));
    run(cx, "workbench.action.focusActiveEditorGroup");

    // Going through the list changes the grey text.
    write(cx, "tea");
    run(cx, "complete");
    shows!(Some("team"), None);
    press(cx, "down");
    shows!(Some("teapot"), Some("pot is hot"));
    draw(cx, "after-suggestion");
    press(cx, "down");
    shows!(Some("teaspoon"), Some("spoon of sugar"));
    press(cx, "down");
    shows!(Some("team"), None);

    // More letters leave less of it.
    press(cx, "down");
    shows!(Some("teapot"), Some("pot is hot"));
    press(cx, "p");
    shows!(Some("teapot"), Some("ot is hot"));

    // The suggestion comes first, and the rest stays grey.
    press(cx, "tab");
    wait_for!(|app: &Workbench, cx: &App| editor(app).read(cx).text().len() == 6);
    shows!(None, Some(" is hot"));
    assert_eq!(now(cx), "teapot");
    draw(cx, "after-suggestion-accepted");
    press(cx, "tab");
    wait_for!(|app: &Workbench, cx: &App| editor(app).read(cx).text().len() > 6);
    assert_eq!(now(cx), "teapot is hot");

    // A list starts with what the grey text has, and leaves that when it closes.
    write(cx, "teas");
    run(cx, "inline.trigger");
    shows!(None, Some("poon of sugar"));
    press(cx, "backspace");
    shows!(None, Some("pot is hot"));
    run(cx, "complete");
    shows!(Some("teapot"), Some("pot is hot"));
    press(cx, "escape");
    shows!(None, Some("pot is hot"));

    println!(
        "Verified grey text of an extension that goes on after the selected suggestion, also while typing, after accepting it and without the list."
    );
}
