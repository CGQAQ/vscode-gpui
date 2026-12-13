//! Drive the secondary side bar against trusted offline model extensions.
use super::*;
use gpui::AsyncApp;

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let prompt = |cx: &mut AsyncApp, value: &'static str| {
        view.downgrade()
            .update_in(cx, |a, w, cx| {
                assert!(a.chat.input.focus_handle(cx).is_focused(w));
                a.chat.input.update(cx, |q, cx| q.set_value(value, w, cx));
            })
            .unwrap();
    };
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap();
    };
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("code-gpui.offline-text"));
    assert!(view.read_with(cx, |a, _| a.chat.models.is_empty()));
    key(
        cx,
        if cfg!(windows) {
            "ctrl-alt-i"
        } else {
            "cmd-alt-i"
        },
    );
    wait_until!(view, cx, |a: &Workbench, _: &App| a.secondary.chat
        && a.chat.models.len() == 2);
    draw(cx, "chat-empty");
    prompt(cx, "Hello world");
    key(cx, "enter");
    assert!(view.read_with(cx, |a, _| a.chat.menu == Some(chat::Menu::Models)));
    draw(cx, "chat-select");
    if view.read_with(cx, |a, _| a.chat.models[0].id != "gpui-text/counter") {
        key(cx, "down");
    }
    key(cx, "enter");
    assert!(view.read_with(cx, |a, _| a.chat.current.turns.is_empty()
        && a.chat.model().unwrap().id == "gpui-text/counter"));
    key(cx, "enter");
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .back()
        .is_some_and(
            |t| !t.running && t.response == "2 words · 11 characters · 1 line"
        ));
    prompt(cx, "Hello world again");
    key(cx, "enter");
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .back()
        .is_some_and(
            |t| !t.running && t.response.ends_with("1 more word than before.")
        ));
    draw(cx, "");
    wait_until!(view, cx, |a: &Workbench, cx: &App| a
        .chat
        .current
        .turns
        .back()
        .unwrap()
        .markdown
        .read(cx)
        .rendered_text()
        .as_str()
        .contains("1 more word"));
    draw(cx, "chat-conversation");
    key(cx, "a");
    key(cx, "shift-enter");
    key(cx, "b");
    assert_eq!(
        view.read_with(cx, |a, cx| a.chat.input.read(cx).value())
            .as_ref(),
        "a\nb"
    );
    command(cx, "workbench.action.chat.newChat");
    prompt(cx, "Hi");
    draw(cx, "");
    click(cx, 1149., 707.);
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .back()
        .is_some_and(
            |t| !t.running && t.response == "1 word · 2 characters · 1 line"
        ));
    command(cx, "workbench.action.chat.openChatHistory");
    draw(cx, "chat-history");
    key(cx, "enter");
    view.read_with(cx, |a, cx| {
        assert_eq!(a.chat.current.turns.len(), 2);
        assert_eq!(a.chat.input.read(cx).value().as_ref(), "a\nb");
    });
    draw(cx, "");
    click(cx, 1160., 52.);
    wait_until!(view, cx, |a: &Workbench, _: &App| !a.secondary.visible);
    command(cx, "secondary");
    assert!(view.read_with(cx, |a, _| a.secondary.chat
        && a.chat.current.turns.len() == 2));
    command(cx, "workbench.action.chat.newChat");
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .participants
        .iter()
        .any(|p| p.name == "stats"));
    for character in ["@", "s", "t", "a"] {
        key(cx, character);
    }
    wait_until!(view, cx, |a: &Workbench, _: &App| a.chat.menu
        == Some(chat::Menu::Suggestions));
    draw(cx, "chat-mentions");
    key(cx, "tab");
    assert_eq!(
        view.read_with(cx, |a, cx| a.chat.input.read(cx).value())
            .as_ref(),
        "@stats "
    );
    key(cx, "/");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.chat.suggestions.len()
        == 2);
    draw(cx, "chat-commands");
    key(cx, "enter");
    assert_eq!(
        view.read_with(cx, |a, cx| a.chat.input.read(cx).value())
            .as_ref(),
        "@stats /count "
    );
    prompt(cx, "@stats /count red green red");
    key(cx, "enter");
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .back()
        .is_some_and(|t| !t.running
            && t.buttons.len() == 1
            && t.followups.len() == 1));
    view.read_with(cx, |a, _| {
        let t = a.chat.current.turns.back().unwrap();
        assert_eq!(t.response, "3 words · 13 characters · 1 line");
        assert_eq!(t.status.as_deref(), Some("Counting text locally"));
        assert_eq!(t.buttons[0].title, "Show count");
        assert_eq!(t.followups[0].title, "Most frequent words");
    });
    draw(cx, "");
    draw(cx, "chat-participant");
    click(cx, 850., 197.);
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|line| line == "3 words · 13 characters · 1 line"));
    click(cx, 1096., 140.);
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .output
        .iter()
        .any(|line| line == "You marked /count helpful."));
    // A follow-up is independent of attachments waiting in the composer.
    view.update(cx, |a, cx| {
        a.toast = None;
        let doc = a.tabs[a.active].doc().unwrap();
        assert_eq!(doc.text.as_ref(), "abc 😀  \n");
        doc.editor.update(cx, |editor, cx| {
            editor.set_selected_range_with_direction(4..8, true, cx)
        });
    });
    command(cx, "workbench.action.chat.attachSelection");
    draw(cx, "");
    click(cx, 880., 226.);
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .back()
        .is_some_and(|t| !t.running && t.response == "red × 2 · green × 1"));
    draw(cx, "");
    draw(cx, "chat-followup");
    view.read_with(cx, |a, _| {
        assert!(a.chat.current.turns.back().unwrap().attachments.is_empty());
        assert_eq!(a.chat.current.attachments.len(), 1);
    });
    command(cx, "workbench.action.chat.newChat");
    assert!(view.read_with(cx, |a, _| a.chat.current.attachments.is_empty()));
    command(cx, "workbench.action.chat.openChatHistory");
    key(cx, "enter");
    assert!(view.read_with(cx, |a, _| a.chat.current.attachments.len() == 1));
    command(cx, "workbench.action.chat.newChat");
    // Use the paperclip, the keyboard picker and the palette command.
    draw(cx, "chat-context-button");
    click(cx, 830., 707.);
    assert!(view.read_with(cx, |a, _| a.chat.menu == Some(chat::Menu::Context)));
    draw(cx, "chat-context-picker");
    key(cx, "down");
    key(cx, "enter");
    command(cx, "workbench.action.chat.attachSelection");
    command(cx, "workbench.action.chat.attachFile");
    view.read_with(cx, |a, _| {
        let items = &a.chat.current.attachments;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label(), "notes.txt:1");
        assert_eq!(
            json!(items[0])["range"],
            json!({"start":{"line":0,"character":4},"end":{"line":0,"character":6}})
        );
        assert_eq!(items[1].label(), "notes.txt");
    });
    prompt(cx, "private draft");
    key(cx, "enter");
    view.update(cx, |a, cx| {
        assert!(a.chat.current.turns.is_empty());
        assert_eq!(a.chat.input.read(cx).value().as_ref(), "private draft");
        assert_eq!(a.chat.current.attachments.len(), 2);
        assert!(a.toast.take().unwrap().1.contains("participant"));
    });
    prompt(cx, "@stats /count");
    draw(cx, "chat-attachments");
    key(cx, "enter");
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .back()
        .is_some_and(|t| !t.running));
    view.read_with(cx, |a, _| {
        let turn = a.chat.current.turns.back().unwrap();
        assert_eq!(turn.error, None);
        assert_eq!(turn.response, "1 word · 10 characters · 3 lines");
        assert_eq!(turn.attachments.len(), 2);
        assert!(turn.followups.is_empty());
        assert!(a.chat.current.attachments.is_empty());
    });
    draw(cx, "");
    draw(cx, "chat-attachments-sent");
    command(cx, "workbench.action.chat.attachSelection");
    view.downgrade()
        .update_in(cx, |a, w, cx| a.focus_editor(w, cx))
        .unwrap();
    key(cx, "x");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[a.active]
        .doc()
        .unwrap()
        .dirty());
    command(cx, "workbench.action.chat.open");
    prompt(cx, "@stats /count");
    key(cx, "enter");
    view.update(cx, |a, cx| {
        assert_eq!(a.chat.current.turns.len(), 1);
        assert_eq!(a.chat.current.attachments.len(), 1);
        assert_eq!(a.chat.input.read(cx).value().as_ref(), "@stats /count");
        assert!(a.toast.take().unwrap().1.contains("changed or closed"));
    });
    draw(cx, "chat-stale");
    click(cx, 908., 595.);
    assert!(view.read_with(cx, |a, _| a.chat.current.attachments.is_empty()));
    // A caret reattaches the current line, including the unsaved edit.
    command(cx, "workbench.action.chat.attachSelection");
    key(cx, "enter");
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .len()
        == 2
        && a.chat.current.running().is_none());
    view.read_with(cx, |a, _| {
        let turn = a.chat.current.turns.back().unwrap();
        assert_eq!(turn.error, None);
        assert_eq!(turn.response, "2 words · 8 characters · 2 lines");
    });
    command(cx, "workbench.action.chat.newChat");
    view.read_with(cx, |a, _| {
        assert_eq!(a.chat.tools.len(), 1);
        assert_eq!(a.chat.tools[0].name, "markers");
    });
    for character in ["@", "s", "t", "a", "tab", "#", "m"] {
        key(cx, character);
    }
    assert!(view.read_with(cx, |a, _| a.chat.menu == Some(chat::Menu::Suggestions)));
    draw(cx, "chat-tool-completion");
    key(cx, "tab");
    assert_eq!(
        view.read_with(cx, |a, cx| a.chat.input.read(cx).value())
            .as_ref(),
        "@stats #markers "
    );
    prompt(cx, "@stats 🔴 #markers TODO tests\nFIXME flaky TODO docs");
    key(cx, "enter");
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .back()
        .is_some_and(|t| !t.running));
    view.read_with(cx, |a, _| {
        let turn = a.chat.current.turns.back().unwrap();
        assert_eq!(turn.error, None);
        assert_eq!(turn.tools.len(), 1);
        assert_eq!(
            turn.response,
            "2 TODOs and 1 FIXME. First marker on line 1."
        );
    });
    command(cx, "workbench.action.chat.attachContext");
    key(cx, "up");
    key(cx, "enter");
    assert!(view.read_with(cx, |a, _| a.chat.menu == Some(chat::Menu::Tools)));
    draw(cx, "chat-tool-picker");
    key(cx, "enter");
    prompt(cx, "@stats Intro\nFIXME this");
    draw(cx, "chat-tool-attached");
    key(cx, "enter");
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .chat
        .current
        .turns
        .len()
        == 2
        && a.chat.current.running().is_none());
    view.read_with(cx, |a, _| {
        let turn = a.chat.current.turns.back().unwrap();
        assert_eq!(turn.error, None);
        assert_eq!(
            turn.response,
            "0 TODOs and 1 FIXME. First marker on line 2."
        );
        assert_eq!(turn.tools[0].id, "gpui_scan_markers");
        assert!(a.chat.current.tools.is_empty());
    });
    draw(cx, "");
    draw(cx, "chat-tool-result");
    println!(
        "Verified #tool completions, prompt offsets, picker and explicit participant tool invocation."
    );
    println!(
        "Verified picker, draft isolation, UTF-16 selection and file references, direct model refusal and stale selection checks."
    );
    println!(
        "Verified @participant and slash completions, contributed buttons, feedback and follow-up history."
    );
    println!(
        "Verified Chat discovery, keyboard selection, streaming, rendered Markdown, isolated history, multiline drafts and sidebar toggling."
    );
}
