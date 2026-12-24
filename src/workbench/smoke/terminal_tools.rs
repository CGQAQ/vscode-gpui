//! Sizes of a terminal that don't follow its place, copies with colors,
//! recordings, and several terminals of the list at once.
use super::{terminals::profiles, *};
use crate::terminal::integration;
use crate::workbench::clipboard;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, ScrollDelta,
    ScrollEvent,
};
use terminals::signs;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("tools");
    fs::create_dir_all(&base).unwrap();
    let profile = root.with_file_name("terminal-tools-profile");
    let home = profile.join("home");
    fs::create_dir_all(&home).unwrap();
    integration::SCRIPTS
        .set(terminal_suggest_probe::scripts(&home))
        .unwrap();
    let env = json!({ "HOME": home, "HISTFILE": home.join("history") });
    #[cfg(windows)]
    let shell = json!({
        "path": PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        "args": ["-NoLogo", "-NoProfile"], "env": env,
    });
    #[cfg(unix)]
    let shell = json!({ "path": "/bin/bash", "env": env });
    let settings = json!({
        (profiles::key("defaultProfile")): "Own",
        (profiles::key("profiles")): { "Own": shell },
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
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
    let run = |cx: &mut AsyncApp, name: &'static str| {
        let id = COMMANDS.iter().map(|(id, _, _)| *id);
        let mut id = id.filter(|id| id.strip_prefix("workbench.action.terminal.") == Some(name));
        let id = id.next().unwrap_or(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let answer = |cx: &mut AsyncApp, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
        key(cx, "enter");
        draw(cx, "");
    };
    let term = |app: &Workbench| app.active_terminal().unwrap().clone();
    let ready = |app: &Workbench, cx: &App| {
        let term = term(app).read(cx);
        term.typed_text().is_some_and(|text| text.is_empty()) && term.running().is_none()
    };
    let type_in = |cx: &mut AsyncApp, text: &str| {
        view.update(cx, |app, cx| {
            term(app).update(cx, |term, cx| term.run_text(text, true, false, cx));
        });
    };
    let says = |app: &Workbench, cx: &App, text: &str| term(app).read(cx).contents().contains(text);
    let copied = |cx: &mut AsyncApp| cx.update(|cx| clipboard::get(cx).unwrap().text().unwrap());

    // The size that the shell sees.
    let size = if cfg!(windows) {
        "$s = $Host.UI.RawUI.WindowSize; echo \"$($s.Width) by $($s.Height)\""
    } else {
        "echo \"$(tput cols) by $(tput lines)\""
    };
    run(cx, "terminalNew");
    wait_for!(ready);
    let usual = view.read_with(cx, |app, cx| term(app).read(cx).area());
    run(cx, "setDimensions");
    answer(cx, "wide");
    // A wrong answer asks again.
    let asks = |app: &Workbench| matches!(app.picker, Some(Picker::Terminal(_)));
    assert!(view.read_with(cx, |app, _| asks(app)));
    answer(cx, "200");
    assert!(view.read_with(cx, |app, _| asks(app)));
    answer(cx, "30");
    assert!(view.read_with(cx, |app, _| app.picker.is_none()));
    draw(cx, "");
    type_in(cx, size);
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "200 by 30") && ready(app, cx));
    let long = format!("echo ('{}' * 19)", "0123456789");
    let long = if cfg!(windows) {
        long
    } else {
        format!("echo {}", "0123456789".repeat(19))
    };
    type_in(cx, &long);
    wait_for!(
        |app: &Workbench, cx: &App| says(app, cx, &"0123456789".repeat(19)) && ready(app, cx)
    );
    draw(cx, "terminal-tools-wide");
    let area = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| term(app).read(cx).area());
    assert!(area(cx).size.width > usual.size.width);
    // What someone types stays in view.
    let used = view.read_with(cx, |app, cx| {
        let text = term(app).read(cx).contents();
        text.trim_end().lines().last().unwrap().chars().count()
    });
    let words = format!("echo {}", "x".repeat(180 - used));
    view.update(cx, |app, cx| {
        term(app).update(cx, |term, cx| {
            term.run_text(&words, false, false, cx);
        });
    });
    wait_for!(|app: &Workbench, cx: &App| {
        term(app).read(cx).typed_text() == Some(words.clone())
    });
    draw(cx, "");
    let end = area(cx).left();
    assert!(end < usual.left());

    // The wheel moves the columns, and typing goes back to the cursor.
    let wheel = |cx: &mut AsyncApp, x: f32, y: f32| {
        let event = ScrollEvent {
            position: usual.center(),
            delta: ScrollDelta::Pixels(gpui::point(px(x), px(y))),
            ..Default::default()
        };
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(PlatformInput::Scroll(event), cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    wheel(cx, 5000., 0.);
    assert_eq!(area(cx).left(), usual.left());
    draw(cx, "terminal-tools-aside");
    wheel(cx, -30., 0.);
    assert_eq!(area(cx).left(), usual.left() - px(30.));
    let letter = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            term(app).update(cx, |term, cx| term.run_text("y", false, false, cx));
        });
    };
    letter(cx);
    wait_for!(|app: &Workbench, cx: &App| {
        term(app).read(cx).typed_text() == Some(format!("{words}y"))
    });
    wait_for!(|app: &Workbench, cx: &App| term(app).read(cx).area().left() < end);
    type_in(cx, "");
    wait_for!(ready);
    run(cx, "setDimensions");
    answer(cx, "");
    answer(cx, "");
    draw(cx, "");
    let back = view.read_with(cx, |app, cx| term(app).read(cx).area());
    assert_eq!(back.size, usual.size);

    // As wide as the longest line, and back.
    run(cx, "clear");
    type_in(cx, &long);
    wait_for!(
        |app: &Workbench, cx: &App| says(app, cx, "\n01234567890123456789") && ready(app, cx)
    );
    run(cx, "sizeToContentWidth");
    let fixed = |app: &Workbench, cx: &App| term(app).read(cx).fixed_size().0;
    assert_eq!(view.read_with(cx, fixed), Some(190));
    draw(cx, "terminal-tools-joined-lines");
    type_in(cx, size);
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "190 by ") && ready(app, cx));
    draw(cx, "terminal-tools-content");
    run(cx, "sizeToContentWidth");
    assert_eq!(view.read_with(cx, fixed), None);
    draw(cx, "");

    // Copies with colors.
    run(cx, "clear");
    let colors = if cfg!(windows) {
        "Write-Host -ForegroundColor Red '<alarm>'"
    } else {
        "printf '\\e[91m<alarm>\\e[m\\n'"
    };
    type_in(cx, colors);
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "\n<alarm>") && ready(app, cx));
    let hidden = |app: &Workbench, cx: &App| {
        app.terminal_command_hidden("workbench.action.terminal.copySelectionAsHtml", cx)
    };
    assert!(view.read_with(cx, hidden));
    run(cx, "selectAll");
    assert!(!view.read_with(cx, hidden));
    run(cx, "copySelectionAsHtml");
    let page = copied(cx);
    assert!(page.starts_with("<pre><div style=\"color: #000000;"));
    let alarm = ";\">&lt;alarm&gt;</span>";
    assert!(page.contains(alarm));
    let id = view.read_with(cx, |app, _| app.current_terminal_id().unwrap());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let term = term(app);
            term.update(cx, |term, _| term.choose_last_command());
            app.sign_action(&signs::SignAction(id, signs::Choice::CopyHtml), w, cx);
        })
        .unwrap();
    let output = copied(cx);
    assert!(output.contains(alarm) && output.len() < page.len());

    // A recording ends by itself.
    run(cx, "recordSession");
    wait_for!(ready);
    type_in(cx, "echo tape");
    draw(cx, "terminal-tools-record");
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "\ntape") && ready(app, cx));
    wait_for!(|app: &Workbench, _: &App| !app.terminals.records());
    let events: Vec<Value> = serde_json::from_str(&copied(cx)).unwrap();
    let has = |kind: &str, text: &str| {
        let mut events = events.iter().filter(|event| event["type"] == kind);
        events.any(|event| event["data"].as_str().unwrap_or_default().contains(text))
    };
    assert_eq!(events[0]["type"], "resize");
    assert!(has("sendText", "echo tape\r") && has("output", "tape"));
    assert!(has("promptInputChange", "|"));

    // Several rows of the list.
    run(cx, "terminalNew");
    wait_for!(ready);
    let ids = |app: &Workbench| app.terminal_ids();
    let all = view.read_with(cx, |app, _| ids(app));
    assert_eq!(all.len(), 3);
    let bounds = view.read_with(cx, |app, _| app.terminal_list_area());
    let click = |cx: &mut AsyncApp, row: usize, mods: Modifiers| {
        let at = bounds.origin + gpui::point(px(40.), px(22. * row as f32 + 11.));
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let down = MouseDownEvent {
                        button: MouseButton::Left,
                        position: at,
                        modifiers: mods,
                        click_count: 1,
                        first_mouse: false,
                    };
                    w.dispatch_event(PlatformInput::MouseDown(down), cx);
                    let up = MouseUpEvent {
                        button: MouseButton::Left,
                        position: at,
                        modifiers: mods,
                        click_count: 1,
                    };
                    w.dispatch_event(PlatformInput::MouseUp(up), cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let held = cx.update(|cx| Modifiers::secondary_key(cx));
    let chosen = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.chosen_terminals());
    click(cx, 0, Modifiers::default());
    assert!(chosen(cx).is_empty());
    click(cx, 2, held);
    assert_eq!(chosen(cx), [all[0], all[2]]);
    draw(cx, "terminal-tools-chosen");
    run(cx, "changeColorActiveTab");
    answer(cx, "Green");
    let colored = |app: &Workbench| app.terminal_colors();
    let green = Some("terminal.ansiGreen".to_owned());
    assert_eq!(
        view.read_with(cx, |app, _| colored(app)),
        [green.clone(), None, green]
    );
    run(cx, "joinActiveTab");
    assert_eq!(
        view.read_with(cx, |app, _| ids(app)),
        [all[0], all[2], all[1]]
    );
    draw(cx, "terminal-tools-joined");
    click(cx, 1, Modifiers::default());
    click(cx, 2, Modifiers::shift());
    assert_eq!(chosen(cx), [all[2], all[1]]);
    run(cx, "killActiveTab");
    assert_eq!(view.read_with(cx, |app, _| ids(app)), [all[0]]);

    // Where a panel without a list goes.
    let switch = |cx: &mut AsyncApp, to: &str| {
        let (id, to) = ("workbench.action.terminal.switchTerminal", json!(to));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.run_terminal_command(id, &to, w, cx))
            .unwrap();
        draw(cx, "");
    };
    switch(cx, "New Own");
    let now = view.read_with(cx, |app, _| ids(app));
    assert_eq!(now.len(), 2);
    switch(cx, "1: powershell");
    let current = view.read_with(cx, |app, _| app.current_terminal_id());
    assert_eq!(current, Some(all[0]));
    run(cx, "killAll");
    println!(
        "Verified terminals with a fixed size and as wide as their content, copies with colors, a recording, and commands for several terminals of the list."
    );
}
