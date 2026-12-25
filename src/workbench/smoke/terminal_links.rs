//! What a click on the output of a terminal opens: files with a line, folders,
//! addresses, text that a program made a link, and words. Also the list of all
//! links.
use super::{terminal_suggest_probe::scripts, terminals::profiles, *};
use crate::terminal::integration;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    point,
};

const OUTPUT: &str = "\
src/lib.rs:3:5 is a file, src/none.rs:1 is not\n\
see ./src and https://example.com/a?b=c.\n\
\x1b]8;;https://example.com/hidden\x1b\\behind\x1b]8;;\x1b\\ \x1b]8;;foo:bar\x1b\\strange\x1b]8;;\x1b\\\n\
two words.txt\n\
zebra giraffe\n\
src/lib.rs\n\
4:2 below its name\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("links");
    fs::create_dir_all(base.join("src/deep")).unwrap();
    let lines: String = (1..=20).map(|n| format!("// line {n}\n")).collect();
    fs::write(base.join("src/lib.rs"), lines).unwrap();
    fs::write(base.join("src/deep/zebra"), "found\n").unwrap();
    fs::write(base.join("two words.txt"), "words\n").unwrap();
    fs::write(base.join("output.txt"), OUTPUT).unwrap();
    let profile = root.with_file_name("terminal-links-profile");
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
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![],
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
    cx.update(answers::install);
    let agree = |cx: &mut AsyncApp| {
        cx.update(|cx| answers::expect(cx, sites::QUESTION, "Open"));
    };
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
    let show = if cfg!(windows) {
        "Get-Content output.txt"
    } else {
        "cat output.txt"
    };
    term.update(cx, |term, cx| term.run_text(show, true, false, cx));
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).commands().len() == 1 && ready(cx));
    draw(cx, "");

    let place = |cx: &mut AsyncApp, text: &str| {
        term.read_with(cx, |term, _| {
            let (row, col) = term.cell_of(text).unwrap();
            let (area, cell) = (term.area(), term.cell());
            let x = area.left() + cell.width * (f32::from(col) + 1.5);
            point(x, area.top() + cell.height * (f32::from(row) + 0.5))
        })
    };
    let hover = |cx: &mut AsyncApp, text: &str, modifiers: Modifiers| {
        let event = MouseMoveEvent {
            position: place(cx, text),
            modifiers,
            pressed_button: None,
        };
        send(cx, vec![PlatformInput::MouseMove(event)]);
    };
    let held = cx.update(|cx| Modifiers::secondary_key(cx));
    let hint = |text: &str| {
        let key = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        Some(Some(format!("{text} ({key} + click)")))
    };
    let link = |cx: &App| term.read(cx).link_hint(cx);
    let shown = |cx: &App| term.read(cx).shows_link_hint(cx);
    let click = async |cx: &mut AsyncApp, text: &str| {
        hover(cx, text, held);
        wait_until!(view, cx, |_: &Workbench, cx: &App| link(cx).is_some());
        let (button, position) = (MouseButton::Left, place(cx, text));
        let down = MouseDownEvent {
            button,
            position,
            modifiers: held,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            button,
            position,
            modifiers: held,
            click_count: 1,
        };
        send(
            cx,
            vec![PlatformInput::MouseDown(down), PlatformInput::MouseUp(up)],
        );
    };
    let at = |app: &Workbench, cx: &App| {
        let doc = app.tabs.get(app.active).and_then(Tab::text)?;
        let name = name(doc.path.as_deref()?);
        let cursor = doc.editor.read(cx).cursor_position();
        Some((name, cursor.line + 1, cursor.character + 1))
    };
    let opened = |name: &str, line: u32, column: u32| Some((name.to_owned(), line, column));
    let toast = |app: &Workbench| app.toast.as_ref().map(|(_, text)| text.clone());

    // Only a file that exists is a link. It opens at its line.
    hover(cx, "src/lib.rs:3", Modifiers::none());
    // The hint comes without another move of the mouse.
    wait_for!(|_: &Workbench, cx: &App| link(cx) == hint("Open file in editor"));
    assert!(!cx.update(|cx| shown(cx)));
    wait_for!(|_: &Workbench, cx: &App| shown(cx));
    draw(cx, "terminal-links-file");
    click(cx, "src/lib.rs:3").await;
    wait_for!(|app: &Workbench, cx: &App| at(app, cx) == opened("lib.rs", 3, 5));
    // Nothing is said about words before the key is held.
    hover(cx, "none.rs", Modifiers::none());
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    assert_eq!(cx.update(|cx| link(cx)), None);
    hover(cx, "none.rs", held);
    assert_eq!(cx.update(|cx| link(cx)), Some(None));
    draw(cx, "terminal-links-word");

    // A name with a blank, and a place below the name of its file.
    click(cx, "two words").await;
    wait_for!(|app: &Workbench, cx: &App| at(app, cx) == opened("two words.txt", 1, 1));
    click(cx, "4:2 below").await;
    wait_for!(|app: &Workbench, cx: &App| at(app, cx) == opened("lib.rs", 4, 2));

    // A folder of the workspace is shown in the explorer.
    hover(cx, "./src", Modifiers::none());
    wait_for!(|_: &Workbench, cx: &App| link(cx) == hint("Focus folder in explorer"));
    click(cx, "./src").await;
    let focused = view
        .downgrade()
        .update_in(cx, |app, w, _| app.explorer.focus.is_focused(w));
    assert!(focused.unwrap());

    // Addresses, also those that nobody sees. No hint stays from one link to
    // the next.
    hover(cx, "https://example", Modifiers::none());
    wait_for!(|_: &Workbench, cx: &App| shown(cx));
    hover(cx, "behind", Modifiers::none());
    assert!(!cx.update(|cx| shown(cx)));
    agree(cx);
    click(cx, "https://example").await;
    let page = "Open link: https://example.com/a?b=c";
    wait_for!(|app: &Workbench, _: &App| toast(app).as_deref() == Some(page));
    hover(cx, "behind", Modifiers::none());
    assert_eq!(cx.update(|cx| link(cx)), hint("https://example.com/hidden"));
    wait_for!(|_: &Workbench, cx: &App| shown(cx));
    draw(cx, "terminal-links-hidden");
    agree(cx);
    click(cx, "behind").await;
    let page = "Open link: https://example.com/hidden";
    wait_for!(|app: &Workbench, _: &App| toast(app).as_deref() == Some(page));
    click(cx, "strange").await;
    let question = view.read_with(cx, |app, _| toast(app)).unwrap();
    assert!(question.ends_with("allow opening links with the scheme foo?"));
    set(cx, "allowedLinkSchemes", json!(["foo"]));
    click(cx, "strange").await;
    let page = "Open link: foo:bar";
    assert_eq!(
        view.read_with(cx, |app, _| toast(app)).as_deref(),
        Some(page)
    );

    // A word opens the only file with its name. All others are searched for.
    click(cx, "zebra").await;
    wait_for!(|app: &Workbench, cx: &App| at(app, cx) == opened("zebra", 1, 1));
    click(cx, "giraffe").await;
    wait_for!(|app: &Workbench, cx: &App| {
        matches!(app.picker, Some(Picker::Files)) && app.query.read(cx).value() == "giraffe"
    });
    key(cx, "escape");

    // The list shows where each link is, and goes back in the end.
    let print = "x\r\n".repeat(60);
    term.update(cx, |term, _| term.print(&print));
    draw(cx, "");
    let rows = |app: &Workbench| {
        let names = app.choices.iter().map(|row| row.title.clone());
        names.collect::<Vec<_>>()
    };
    let listed = |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Terminal(_)));
    run(cx, "workbench.action.terminal.openDetectedLink");
    wait_for!(listed);
    draw(cx, "terminal-links-list");
    let names = view.read_with(cx, |app, _| rows(app));
    assert_eq!(
        names[..3],
        ["strange", "behind", "https://example.com/a?b=c"]
    );
    assert!(names.contains(&"lib.rs:3:5".to_owned()));
    assert!(names.contains(&"giraffe".to_owned()));
    assert!(term.read_with(cx, |term, _| term.scrolled()) > 20);
    key(cx, "escape");
    draw(cx, "");
    assert_eq!(term.read_with(cx, |term, _| term.scrolled()), 0);
    run(cx, "workbench.action.terminal.openDetectedLink");
    wait_for!(listed);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query
                .update(cx, |query, cx| query.set_value("two words", w, cx));
            app.filter(cx);
        })
        .unwrap();
    draw(cx, "");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| at(app, cx) == opened("two words.txt", 1, 1));
    run(cx, "workbench.action.terminal.openFileLink");
    wait_for!(|app: &Workbench, cx: &App| at(app, cx) == opened("lib.rs", 4, 2));
    view.update(cx, |app, _| app.toast = None);
    run(cx, "workbench.action.terminal.openUrlLink");
    wait_for!(|app: &Workbench, _: &App| toast(app).is_some());

    // Without links to files, a path is a word.
    set(cx, "enableFileLinks", json!("off"));
    run(cx, "workbench.action.terminal.clear");
    term.update(cx, |term, _| term.print("src/lib.rs:7 "));
    hover(cx, "src/lib.rs:7", held);
    wait_for!(|_: &Workbench, cx: &App| link(cx) == Some(None));
    click(cx, "src/lib.rs:7").await;
    wait_for!(|app: &Workbench, cx: &App| at(app, cx) == opened("lib.rs", 7, 1));

    // The line under the mouse grows, and the link in it stays one.
    hover(cx, "src/lib.rs:7", held);
    wait_for!(|_: &Workbench, cx: &App| link(cx) == Some(None));
    term.update(cx, |term, cx| term.write_more("and more", cx));
    assert_eq!(cx.update(|cx| link(cx)), None);
    wait_for!(|_: &Workbench, cx: &App| link(cx) == Some(None));
    println!(
        "Verified links to files, folders, addresses, hidden addresses and words in terminals, and the list of them."
    );
}
