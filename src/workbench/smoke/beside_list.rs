//! Grey text of an extension beside the list of suggestions, if a setting
//! wants both, and the font of that text.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::{EditorMode, InputModeKind as _};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("beside-list");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("words.txt"), "he").unwrap();
    let extension = root.with_file_name("beside-list-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"beside","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, CompletionItem, CompletionList, InlineCompletionItem } = require('vscode');
let incomplete = false;
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('beside.more', on => { incomplete = on; }),
  languages.registerCompletionItemProvider('plaintext', {
    provideCompletionItems: () =>
      new CompletionList([new CompletionItem('helmet'), new CompletionItem('help')], incomplete),
  }),
  languages.registerInlineCompletionItemProvider('plaintext', {
    provideInlineCompletionItems: doc => ['hello big world', 'hello you']
      .filter(text => text.startsWith(doc.getText()))
      .map(text => new InlineCompletionItem(text)),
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

/// The words of the grey text.
fn grey(app: &Workbench, cx: &App) -> Option<String> {
    let state = editor(app).read(cx);
    let text = app.inline.preview(editor(app).entity_id(), state.cursor());
    let text = text.map(str::to_owned);
    text.filter(|_| EditorMode::has_inline_completion(state))
}

fn listed(app: &Workbench) -> bool {
    app.completion.model().is_some()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    const SETTING: &str = "editor.inlineSuggest.experimental.showOnSuggestConflict";
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let pause = async |cx: &mut AsyncApp, time| {
        cx.background_executor()
            .timer(Duration::from_millis(time))
            .await;
    };
    // The host asks for everything again a moment later.
    let set = |cx: &mut AsyncApp, value: &str| {
        view.update(cx, |app, cx| {
            app.write_preference(false, SETTING, json!(value), cx)
                .unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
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
    let more = |cx: &mut AsyncApp, on: bool| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"beside.more","args":[on]}));
        });
    };
    let now =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| editor(app).read(cx).text().to_string());
    // Grey text first, then the list.
    macro_rules! both {
        () => {
            write(cx, "he");
            run(cx, "inline.trigger");
            wait_for!(|app: &Workbench, cx: &App| grey(app, cx).is_some());
            run(cx, "complete");
            wait_for!(|app: &Workbench, _: &App| listed(app));
            draw(cx, "");
        };
    }
    let seen = |cx: &mut AsyncApp| view.read_with(cx, grey);
    // Another text comes a moment later.
    macro_rules! greys {
        ($text:expr) => {
            wait_for!(|app: &Workbench, cx: &App| grey(app, cx).as_deref() == Some($text));
        };
    }

    wait_for!(|app: &Workbench, cx: &App| app.is_loaded("fixture.beside")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("words.txt"))
        && editor(app).read(cx).text().len() == 2);
    run(cx, "workbench.action.focusActiveEditorGroup");
    // The provider is known.
    pause(cx, 500).await;

    // Without the setting, the list takes its place.
    both!();
    assert_eq!(seen(cx), None);
    set(cx, "always");
    pause(cx, 500).await;
    both!();
    greys!("llo big world");
    draw(cx, "beside-list");
    // Asking once more leaves the list alone.
    run(cx, "inline.trigger");
    greys!("llo big world");
    assert!(view.read_with(cx, |app, _| listed(app)));
    // The keys for grey text work, and the list keeps its own ones.
    key(cx, "alt-]");
    draw(cx, "");
    greys!("llo you");
    key(cx, "alt-[");
    draw(cx, "");
    greys!("llo big world");
    key(cx, "down");
    draw(cx, "");
    greys!("llo big world");
    key(cx, "tab");
    wait_for!(|app: &Workbench, cx: &App| editor(app).read(cx).text().len() > 2);
    assert_eq!(now(cx), "help");
    both!();
    key(cx, "cmd-right");
    wait_for!(|app: &Workbench, cx: &App| editor(app).read(cx).text().len() > 2);
    assert_eq!(now(cx), "hello");
    both!();
    key(cx, "escape");
    draw(cx, "");
    assert!(!view.read_with(cx, |app, _| listed(app)));
    greys!("llo big world");
    key(cx, "escape");
    draw(cx, "");
    assert_eq!(seen(cx), None);

    // It can depend on whether the list can have more.
    set(cx, "whenSuggestListIsIncomplete");
    pause(cx, 500).await;
    both!();
    assert_eq!(seen(cx), None);
    more(cx, true);
    pause(cx, 100).await;
    both!();
    greys!("llo big world");

    // Another font works with the colors of the language and without them.
    let look = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let tint = &app.inline.tint;
            let font = tint.font().map(|font| font.family.clone());
            (app.inline.is_tinted(), tint.is_plain(), font)
        })
    };
    let other = cx.update(|cx| crate::workbench::fonts::find("Georgia", cx).family);
    for (colors, font, expected) in [
        (true, "default", (true, false, None)),
        (false, "default", (false, false, None)),
        (true, "Georgia", (true, false, Some(other.clone()))),
        (false, "Georgia", (true, true, Some(other))),
    ] {
        view.update(cx, |app, cx| {
            for (name, value) in [
                (
                    "editor.inlineSuggest.syntaxHighlightingEnabled",
                    json!(colors),
                ),
                ("editor.inlineSuggest.fontFamily", json!(font)),
            ] {
                app.write_preference(false, name, value, cx).unwrap();
            }
            app.apply_settings(cx);
        });
        draw(cx, "");
        pause(cx, 500).await;
        write(cx, "he");
        run(cx, "inline.trigger");
        greys!("llo big world");
        assert_eq!(look(cx), expected);
        draw(cx, &format!("beside-list-{font}-{colors}"));
    }

    println!(
        "Verified grey text of extensions beside the list of suggestions, its keys and its font."
    );
}
