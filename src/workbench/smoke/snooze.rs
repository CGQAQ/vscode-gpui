//! A break from inline suggestions, a delay for them, their toolbar, and
//! suggestions in the fields of a snippet.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::{EditorMode, InputModeKind};
use std::time::Instant;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("snooze");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.js"), "").unwrap();
    let extension = root.with_file_name("snooze-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"snooze","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { languages, InlineCompletionItem, Range } = require('vscode');
exports.activate = context => context.subscriptions.push(
  languages.registerInlineCompletionItemProvider('javascript', {
    provideInlineCompletionItems(doc, position) {
      const range = new Range(position.translate(0, -Math.min(3, position.character)), position);
      return doc.getText(range) === 'hel' ? [new InlineCompletionItem('hello()', range)] : [];
    },
  }));
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.js").into()],
        extensions: vec![extension],
    }
}

fn doc(app: &Workbench) -> &Document {
    app.tabs[app.active].doc().unwrap()
}

fn ghost(app: &Workbench, cx: &App) -> bool {
    app.inline.shown() && EditorMode::has_inline_completion(doc(app).editor.read(cx))
}

/// The extension host looks for new settings every 350 ms. Then it asks for
/// suggestions again, which takes away the one on the screen.
async fn settled(cx: &mut AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(1_000))
        .await;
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
    wait_for!(|app: &Workbench, _: &App| !app.tabs.is_empty() && app.is_loaded("fixture.snooze"));
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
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
                app.focus_editor(w, cx);
                doc(app).editor.clone().update(cx, |state, cx| {
                    state.replace_all(text, w, cx);
                    state.set_selections(vec![(text.len()..text.len(), false)], cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let quiet = async |cx: &mut AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_millis(600))
            .await;
        draw(cx, "");
        assert!(!view.read_with(cx, ghost));
    };
    let offers = |app: &Workbench, id: &str, cx: &App| {
        let (_, title, _) = COMMANDS.iter().find(|command| command.0 == id).unwrap();
        app.palette_title(id, title, cx).is_some()
    };
    let resume = inline::snooze::RESUME;

    // The extension starts slowly, so the first one is asked for.
    write(cx, "hel");
    wait_for!(|app: &Workbench, _: &App| app.host.is_some());
    run(cx, "inline.trigger");
    wait_for!(ghost);
    key(cx, "escape");
    write(cx, "he");
    key(cx, "l");
    wait_for!(ghost);

    // Five minutes are the usual choice.
    assert!(!view.read_with(cx, |app, cx| offers(app, resume, cx)));
    run(cx, "editor.action.inlineSuggest.snooze");
    draw(cx, "snooze");
    view.read_with(cx, |app, _| {
        assert_eq!(app.choices[app.selected].title, "5 minutes");
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none() && app.snoozes_inline());
    assert!(!view.read_with(cx, ghost));
    assert!(view.read_with(cx, |app, cx| offers(app, resume, cx)));
    write(cx, "he");
    key(cx, "l");
    quiet(cx).await;
    run(cx, "inline.trigger");
    wait_for!(ghost);
    key(cx, "escape");
    run(cx, resume);
    assert!(!view.read_with(cx, |app, cx| app.snoozes_inline()
        || offers(app, resume, cx)));
    write(cx, "he");
    key(cx, "l");
    wait_for!(ghost);

    // A time that the user types.
    run(cx, "editor.action.inlineSuggest.snooze");
    key(cx, "up");
    key(cx, "up");
    view.read_with(cx, |app, _| {
        assert_eq!(app.choices[app.selected].title, "Custom...");
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.picker,
        Some(Picker::Snooze(inline::snooze::Menu::Own))
    ));
    key(cx, "9");
    key(cx, "0");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none() && app.snoozes_inline());
    run(cx, "editor.action.inlineSuggest.snooze");
    view.read_with(cx, |app, _| {
        assert_eq!(app.choices[app.selected].title, "90 minutes");
    });
    key(cx, "escape");
    run(cx, resume);

    // The toolbar stays without the mouse.
    let toolbar = |app: &Workbench, _: &App| app.inline.toolbar_visible();
    write(cx, "he");
    key(cx, "l");
    wait_for!(ghost);
    assert!(!view.read_with(cx, toolbar));
    run(cx, "editor.action.inlineSuggest.toggleAlwaysShowToolbar");
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.settings.user["editor.inlineSuggest.showToolbar"],
            "always"
        );
    });
    write(cx, "he");
    key(cx, "l");
    wait_for!(toolbar);
    run(cx, "editor.action.inlineSuggest.toggleAlwaysShowToolbar");
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.settings.user["editor.inlineSuggest.showToolbar"],
            "onHover"
        );
    });

    // A suggestion can wait. The list of words waits 750 ms for it at most,
    // so a longer delay needs that list turned off.
    for (delay, words) in [(500, true), (900, false)] {
        set(cx, "editor.quickSuggestions", json!(words));
        set(cx, "editor.inlineSuggest.minShowDelay", json!(delay));
        settled(cx).await;
        write(cx, "he");
        let start = Instant::now();
        key(cx, "l");
        wait_for!(ghost);
        assert!(start.elapsed() >= Duration::from_millis(delay));
    }
    set(cx, "editor.quickSuggestions", Value::Null);
    set(cx, "editor.inlineSuggest.minShowDelay", json!(0));
    settled(cx).await;

    // Fields of a snippet have none unless the settings allow it.
    let snippet = |cx: &mut AsyncApp| {
        write(cx, "");
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"editor.action.insertSnippet",
                "args":[{"snippet":"a ${1:x}\nb ${2:y}\n$0"}]}));
        });
    };
    let in_field = |app: &Workbench, _: &App| doc(app).snippet.is_some();
    snippet(cx);
    wait_for!(in_field);
    for letter in ["h", "e", "l"] {
        key(cx, letter);
    }
    quiet(cx).await;
    set(
        cx,
        "editor.inlineSuggest.suppressInSnippetMode",
        json!(false),
    );
    settled(cx).await;
    snippet(cx);
    wait_for!(|app: &Workbench, cx: &App| in_field(app, cx) && doc(app).text == "a x\nb y\n");
    for letter in ["h", "e", "l"] {
        key(cx, letter);
    }
    wait_for!(ghost);
    draw(cx, "snooze-snippet");
    key(cx, "tab");
    wait_for!(|app: &Workbench, cx: &App| {
        doc(app).text == "a hello()\nb y\n" && in_field(app, cx) && !ghost(app, cx)
    });
    key(cx, "tab");
    wait_for!(|app: &Workbench, cx: &App| doc(app).editor.read(cx).selected_text() == "y");
    println!(
        "Verified breaks from inline suggestions with a list and a typed time, their delay and toolbar, and suggestions in snippets."
    );
}
