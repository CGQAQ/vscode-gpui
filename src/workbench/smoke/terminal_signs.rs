//! What a terminal shows about commands: signs with menus, a bar along the one
//! under the mouse, things to try, and the command above its output. Also the
//! size while it changes, the scroll bar, and letters that are drawings.
use super::{
    terminal_suggest_probe::{letter, scripts},
    terminals::{
        profiles,
        signs::{Choice, SignAction},
    },
    *,
};
use crate::terminal::integration;
use gpui::{
    AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point, px,
};

const SHAPES: &str = "\
┌──┬──┐ ┏━━┳━━┓ ╔══╦══╗ ╭──┬──╮ ╒══╤══╕ ┎┄┄┰┈┈┒\n\
│a │b │ ┃  ┃  ┃ ║  ║  ║ │  │  │ │  │  │ ┃  ┃  ┃\n\
├──┼──┤ ┣━━╋━━┫ ╠══╬══╣ ├──┼──┤ ╞══╪══╡ ┠──╂──┨\n\
└──┴──┘ ┗━━┻━━┛ ╚══╩══╝ ╰──┴──╯ ╘══╧══╛ ┖──┸──┚\n\
▁▂▃▄▅▆▇█▉▊▋▌▍▎▏ ░▒▓ ▖▗▘▙▚▛▜▝▞▟ ⠁⠃⠇⡇⣇⣧⣷⣿ ╱╲╳\n\
\u{e0b0} \u{e0b1} \u{e0b2} \u{e0b3} \u{e0b4} \u{e0b5} \u{e0b6} \u{e0b7} ⅧⅧⅧ| Ⅻ| →|\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("signs");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("shapes.txt"), SHAPES).unwrap();
    fs::write(base.join("run.txt"), "echo from-the-editor\n").unwrap();
    let profile = root.with_file_name("terminal-signs-profile");
    let home = profile.join("home");
    fs::create_dir_all(&home).unwrap();
    integration::SCRIPTS.set(scripts(&home)).unwrap();
    let env = json!({ "HOME": home, "HISTFILE": home.join("history") });
    #[cfg(windows)]
    let shell = json!({
        "path": PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        "args": ["-NoLogo", "-NoProfile"], "env": env,
    });
    #[cfg(unix)]
    let shell = json!({ "path": "/bin/bash", "args": ["--norc"], "env": env });
    let settings = json!({
        (profiles::key("defaultProfile")): "First",
        (profiles::key("profiles")): { "First": shell },
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        files: vec![base.join("run.txt").into()],
        extensions: vec![],
        disable_extensions: false,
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
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            let name = format!("terminal.integrated.{name}");
            app.write_preference(false, &name, value, cx).unwrap();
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
    let send = |cx: &mut AsyncApp, events: Vec<PlatformInput>| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    for event in events {
                        w.dispatch_event(event, cx);
                    }
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, x: f32, y: f32| {
        let position = point(px(x), px(y));
        let event = MouseMoveEvent {
            position,
            ..Default::default()
        };
        send(cx, vec![PlatformInput::MouseMove(event)]);
    };
    let click = |cx: &mut AsyncApp, x: f32, y: f32| {
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        let down = MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        send(
            cx,
            vec![PlatformInput::MouseDown(down), PlatformInput::MouseUp(up)],
        );
    };
    // Terminals are higher than in a new window, so that rows fit.
    view.update(cx, |app, cx| {
        app.bottom_height = 330.;
        cx.notify();
    });
    run(cx, "terminalNew");
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let ready = |cx: &App| {
        let typed = term.read(cx).typed_text();
        typed.is_some_and(|text| text.is_empty()) && term.read(cx).running().is_none()
    };
    wait_for!(|_: &Workbench, cx: &App| ready(cx));
    let count = |cx: &App| term.read(cx).commands().len();
    let write = async |cx: &mut AsyncApp, text: &str| {
        for ch in text.chars() {
            key(cx, letter(ch));
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
        }
        draw(cx, "");
    };
    let execute = async |cx: &mut AsyncApp, text: &str| {
        let before = cx.update(|cx| count(cx));
        term.update(cx, |term, cx| term.run_text(text, true, false, cx));
        wait_until!(view, cx, |_: &Workbench, cx: &App| count(cx) == before + 1
            && ready(cx));
        draw(cx, "");
    };
    // The middle of a row, and of the space beside it.
    let row = |cx: &mut AsyncApp, row: u16| {
        term.read_with(cx, |term, _| {
            let (area, cell) = (term.area(), term.cell());
            let y = area.top() + cell.height * (f32::from(row) + 0.5);
            (f32::from(area.left()), f32::from(y))
        })
    };
    let signs = |cx: &mut AsyncApp| term.read_with(cx, |term, _| term.shown_signs());
    let stuck = |cx: &mut AsyncApp| term.read_with(cx, |term, cx| term.stuck_rows(cx));
    let action = |cx: &mut AsyncApp, choice: Choice| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let id = app.current_terminal_id().unwrap();
                app.sign_action(&SignAction(id, choice), w, cx);
                app.apply_settings(cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let copied =
        |cx: &mut AsyncApp| cx.update(|cx| clipboard::get(cx).and_then(|item| item.text()));

    // Lines, blocks and arrows are drawn, or taken from the font.
    let show = if cfg!(windows) {
        "Get-Content -Encoding UTF8 shapes.txt"
    } else {
        "cat shapes.txt"
    };
    execute(cx, show).await;
    draw(cx, "terminal-signs-drawn");
    set(cx, "customGlyphs", json!(false));
    set(cx, "rescaleOverlappingGlyphs", json!(false));
    draw(cx, "terminal-signs-font");
    set(cx, "customGlyphs", json!(true));
    set(cx, "rescaleOverlappingGlyphs", json!(true));

    // Each command has a sign that tells how it ended.
    let (fail, many) = if cfg!(windows) {
        (
            "cmd /c \"echo no& exit 3\"",
            "1..60 | ForEach-Object { \"line $_\" }",
        )
    } else {
        (
            "sh -c 'echo no; exit 3'",
            "for i in $(seq 60); do echo line $i; done",
        )
    };
    execute(cx, fail).await;
    let shown = signs(cx);
    let states: Vec<_> = shown.iter().map(|(_, state)| *state).collect();
    assert_eq!(states, [Some(true), Some(false), None]);
    let failed = shown[1].0;
    let (x, y) = row(cx, failed + 1);
    hover(cx, x + 60., y);
    assert_eq!(term.read_with(cx, |t, _| t.guided()).as_deref(), Some(fail));
    let (x, y) = row(cx, failed);
    hover(cx, x - 8., y);
    cx.background_executor()
        .timer(Duration::from_millis(900))
        .await;
    draw(cx, "terminal-signs-hover");
    write(cx, "x").await;
    assert_eq!(term.read_with(cx, |term, _| term.guided()), None);
    key(cx, "ctrl-c");
    wait_for!(|_: &Workbench, cx: &App| ready(cx));

    // Its menu copies the parts, and runs it again.
    term.update(cx, |term, _| term.choose_sign(failed));
    for (choice, text) in [
        (Choice::CopyCommand, fail.to_owned()),
        (Choice::CopyOutput, "no\n".into()),
        (Choice::CopyBoth, format!("{fail}\nno\n")),
    ] {
        action(cx, choice);
        assert_eq!(copied(cx).map(|text| text.replace('\r', "")), Some(text));
    }
    let before = cx.update(|cx| count(cx));
    action(cx, Choice::Rerun);
    wait_for!(|_: &Workbench, cx: &App| count(cx) == before + 1 && ready(cx));
    let last = term.read_with(cx, |term, _| term.commands().pop().unwrap());
    // PowerShell only tells that it failed, not with which code.
    assert!(last.text() == fail && last.code.is_some_and(|code| code != 0));

    // Output can invent a command, so a question comes first.
    let invent = if cfg!(windows) {
        "Write-Host -NoNewline \"$([char]27)]633;E;echo invented$([char]7)\""
    } else {
        "printf '\\033]633;E;echo invented\\007'"
    };
    execute(cx, invent).await;
    let last = term.read_with(cx, |term, _| term.commands().pop().unwrap());
    assert!(last.text() == "echo invented" && !last.trusted);
    for (button, runs) in [("No", 0), ("Yes", 1)] {
        let sign = signs(cx).iter().rev().nth(1).unwrap().0;
        term.update(cx, |term, _| term.choose_sign(sign));
        let before = cx.update(|cx| count(cx));
        action(cx, Choice::Rerun);
        draw(cx, "terminal-signs-question");
        let found = view.read_with(cx, |app, _| {
            let note = app.notices.list.toasts().next().unwrap();
            assert_eq!(
                note.text.shown,
                "Do you want to run the command: echo invented"
            );
            let at = note.buttons.iter().position(|item| item.label == button);
            (note.id, at.unwrap())
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| app.press_notice(found.0, found.1, w, cx))
            .unwrap();
        wait_for!(|_: &Workbench, cx: &App| count(cx) == before + runs && ready(cx));
    }
    let last = term.read_with(cx, |term, _| term.commands().pop().unwrap());
    assert!(last.text() == "echo invented" && last.trusted);

    // A command that git does not know has a lamp.
    execute(cx, "git sttatus").await;
    wait_for!(|_: &Workbench, cx: &App| !term.read(cx).fixes().is_empty());
    let fixes = term.read_with(cx, |term, _| term.fixes().to_vec());
    assert_eq!(fixes[0].label(), "Run: git status");
    draw(cx, "terminal-signs-fix");
    let before = cx.update(|cx| count(cx));
    action(cx, Choice::Fix(0));
    wait_for!(|_: &Workbench, cx: &App| count(cx) == before + 1 && ready(cx));
    let last = term.read_with(cx, |term, _| term.commands().pop().unwrap());
    assert_eq!(last.text(), "git status");
    // The window hears of the output a moment later.
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).fixes().is_empty());
    set(cx, "shellIntegration.quickFixEnabled", json!(false));
    execute(cx, "git sttatus").await;
    assert!(term.read_with(cx, |term, _| term.fixes().is_empty()));

    // The command stays in view while its output is read.
    execute(cx, many).await;
    // The prompt can need two rows.
    let kept = stuck(cx);
    assert!((1..=2).contains(&kept));
    draw(cx, "terminal-signs-sticky");
    let lines = term.read_with(cx, |term, _| term.scrolled());
    let area = term.read_with(cx, |term, _| term.area());
    click(cx, f32::from(area.left()) + 90., f32::from(area.top()) + 4.);
    let up = term.read_with(cx, |term, _| term.scrolled());
    assert!(up > lines + 20, "went from {lines} to {up}");
    draw(cx, "terminal-signs-command");
    run(cx, "workbench.action.terminal.scrollToBottom");
    assert_eq!(stuck(cx), kept);
    run(cx, "workbench.action.terminal.toggleStickyScroll");
    assert_eq!(stuck(cx), 0);
    run(cx, "workbench.action.terminal.toggleStickyScroll");
    assert_eq!(stuck(cx), kept);
    set(cx, "stickyScroll.ignoredCommands", json!([many]));
    assert_eq!(stuck(cx), 0);
    set(cx, "stickyScroll.ignoredCommands", json!([]));

    // The scroll bar covers the marks at the right edge.
    let right = f32::from(area.right()) + 8.;
    click(cx, right, f32::from(area.top()) + 30.);
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).scrolled() > 40);
    draw(cx, "terminal-signs-bar");
    run(cx, "workbench.action.terminal.scrollToBottom");

    // Both places of signs can be hidden, in a list that stays open.
    action(cx, Choice::Places);
    let toggle = |cx: &mut AsyncApp, row: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.toggle_choice(row, w, cx));
                app.apply_settings(cx);
            })
            .unwrap();
        draw(cx, "terminal-signs-places");
    };
    toggle(cx, 0);
    let place = |app: &Workbench| {
        let name = "terminal.integrated.shellIntegration.decorationsEnabled";
        app.settings.get(name, "").clone()
    };
    assert_eq!(view.read_with(cx, |app, _| place(app)), "overviewRuler");
    toggle(cx, 1);
    assert_eq!(view.read_with(cx, |app, _| place(app)), "never");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.dismiss(w, cx))
        .unwrap();
    draw(cx, "terminal-signs-none");
    set(cx, "shellIntegration.decorationsEnabled", json!("both"));

    // The size is told while it changes.
    let told = |cx: &App| term.read(cx).told_size();
    wait_for!(|_: &Workbench, cx: &App| told(cx).is_none());
    run(cx, "workbench.action.terminal.resizePaneUp");
    wait_for!(|_: &Workbench, cx: &App| told(cx).is_some());
    draw(cx, "terminal-signs-size");
    wait_for!(|_: &Workbench, cx: &App| told(cx).is_none());
    set(cx, "resizeDimensionsOverlay.enabled", json!(false));
    run(cx, "workbench.action.terminal.resizePaneDown");
    draw(cx, "");
    assert!(cx.update(|cx| told(cx)).is_none());

    // The editor or the terminal has the keyboard after a command of the first.
    for (value, moves) in [("none", false), ("terminal", true)] {
        set(cx, "focusAfterRun", json!(value));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
            .unwrap();
        let before = cx.update(|cx| count(cx));
        run(cx, "workbench.action.terminal.runSelectedText");
        wait_until!(view, cx, |_: &Workbench, cx: &App| count(cx) == before + 1
            && ready(cx));
        let focused = view
            .downgrade()
            .update_in(cx, |_, w, cx| term.focus_handle(cx).is_focused(w))
            .unwrap();
        assert_eq!(focused, moves, "{value}");
    }
    // The third way is its text for a screen reader.
    set(cx, "focusAfterRun", json!("accessible-buffer"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    run(cx, "workbench.action.terminal.runSelectedText");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .accessible_view()
        .is_some());
    draw(cx, "terminal-signs-text");
    println!(
        "Verified signs, menus, fixes, sticky commands and the scroll bar of terminals, their size while it changes, and drawn letters."
    );
}
