//! Terminals of a window for "another computer". Their program prints on which
//! side it runs, so a shell of this computer would show up at once.
use super::*;
use crate::{
    remote,
    workbench::{distant::Reach, notices::model::Owner, terminals::profiles},
};
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    point,
};

/// The folder as the window knows it, and where it really is.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let real = there.join("files");
    let path = real.to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+managed", &path).unwrap(), real)
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    fs::create_dir_all(there.join("deep")).unwrap();
    fs::write(there.join("notes.txt"), "one\ntwo\nthree\n").unwrap();
    // The window has its own file with this name.
    fs::write(root.join("notes.txt"), "here\n").unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let node = std::env::var("CODE_GPUI_NODE").expect("a program that both sides have");
    let shell = |name: &str| json!({"path": node, "args": [fixture.join("shell.mjs"), name]});
    // Both sides have the same system here, and so the same names of settings.
    let settings = json!({
        (profiles::key("defaultProfile")): "First",
        (profiles::key("profiles")): { "First": shell("first"), "Second": shell("second") },
        (profiles::key("env")): { "OWN": "from settings" },
    });
    let profile = root.with_file_name("remote-terminals-profile");
    fs::create_dir_all(&profile).unwrap();
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![fixture],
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
    let (folder, there) = &folder();
    let count = terminals::sessions::probe::count;
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let term = |app: &Workbench| app.active_terminal().cloned();
    let shows = |app: &Workbench, cx: &App| {
        term(app).map_or(String::new(), |term| term.read(cx).contents())
    };
    macro_rules! wait_text {
        ($text:expr) => {{
            let text: &str = $text;
            for _ in 0..375 {
                if view.read_with(cx, |app, cx| shows(app, cx).contains(text)) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            let all = view.read_with(cx, shows);
            assert!(all.contains(text), "{text}\n{all}");
        }};
    }
    let type_in = |cx: &mut AsyncApp, text: &str| {
        view.update(cx, |app, cx| {
            term(app).unwrap().update(cx, |term, cx| {
                term.run_text(text, true, false, cx);
            });
        });
    };
    let connected = |app: &Workbench, _: &App| app.distant.reach() == Reach::Here;
    let press = |cx: &mut AsyncApp, label: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let id = app.notices.list.owned(Owner::Connection).unwrap();
                let buttons = &app.notices.list.get(id).unwrap().buttons;
                let ix = buttons.iter().position(|button| button.label == label);
                app.press_notice(id, ix.unwrap(), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };

    wait_for!(connected);
    wait_for!(|app: &Workbench, cx: &App| {
        answers::done(cx) && !app.trust.prompting && app.is_trusted() && app.is_settled()
    });
    view.update(cx, |app, cx| {
        app.bottom_height = 420.;
        cx.notify();
    });

    // The profile of the user, with a program and a folder over there.
    run(cx, "terminalNew");
    wait_text!("there ");
    wait_text!(" first");
    // A program names its drive in upper case, and the window in lower case.
    let shown = |path: &Path| {
        let text = path.display().to_string();
        text[..1].to_uppercase() + &text[1..]
    };
    let own = shown(there);
    for (question, answer) in [
        ("folder", format!("in {own}")),
        ("env OWN", "OWN=from settings".into()),
        ("env TERM_PROGRAM", "TERM_PROGRAM=vscode".into()),
    ] {
        type_in(cx, question);
        wait_text!(&answer);
    }
    view.read_with(cx, |app, cx| {
        let term = term(app).unwrap();
        let term = term.read(cx);
        assert_eq!(count(app), 1);
        assert!(term.is_far() && term.number().is_some());
        // This computer may have another process with that number.
        assert_eq!(term.pid(), None);
    });

    // A name in the output is a file over there.
    type_in(cx, "print see notes.txt:2:2 or nothing.txt:1");
    wait_text!("\nsee notes.txt:2:2");
    draw(cx, "");
    let shell = view.read_with(cx, |app, _| term(app).unwrap());
    let place = |cx: &mut AsyncApp, text: &str| {
        shell.read_with(cx, |term, _| {
            let (row, col) = term.cell_of(text).unwrap();
            let (area, cell) = (term.area(), term.cell());
            let x = area.left() + cell.width * (f32::from(col) + 1.5);
            point(x, area.top() + cell.height * (f32::from(row) + 0.5))
        })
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
    let modifiers = cx.update(|cx| Modifiers::secondary_key(cx));
    let position = place(cx, "notes.txt:2:2 or");
    let over = MouseMoveEvent {
        position,
        modifiers,
        pressed_button: None,
    };
    send(cx, vec![PlatformInput::MouseMove(over)]);
    wait_for!(|_: &Workbench, cx: &App| shell.read(cx).link_hint(cx).is_some());
    draw(cx, "remote-terminals");
    let button = MouseButton::Left;
    let down = MouseDownEvent {
        button,
        position,
        modifiers,
        click_count: 1,
        ..Default::default()
    };
    let up = MouseUpEvent {
        button,
        position,
        modifiers,
        click_count: 1,
    };
    let click = vec![PlatformInput::MouseDown(down), PlatformInput::MouseUp(up)];
    send(cx, click);
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.is_some_and(|doc| {
            doc.path.as_deref() == Some(&*folder.join("notes.txt"))
                && doc.text == "one\ntwo\nthree\n"
        })
    });

    // Another profile starts in another folder.
    run(cx, "terminalProfile");
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::TerminalProfile(_))));
    draw(cx, "remote-terminals-profiles");
    for letter in ["s", "e", "c", "o", "n", "d", "enter"] {
        key(cx, letter);
    }
    wait_text!(" second");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.shell_at(&folder.join("deep"), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| count(app) == 3 && shows(app, cx).contains(" first"));
    type_in(cx, "folder");
    let deep = shown(&there.join("deep"));
    wait_text!(&format!("in {deep}"));

    // A terminal goes on while the connection is gone.
    type_in(cx, "later while it was gone");
    view.read_with(cx, |app, _| app.execute("remote-test.cut"));
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Again);
    let counts = |app: &Workbench, _: &App| {
        let note = app.notices.list.owned(Owner::Connection);
        let note = note.and_then(|id| app.notices.list.get(id));
        note.is_some_and(|note| note.text.raw.starts_with("Attempting to reconnect in "))
    };
    wait_for!(counts);
    view.read_with(cx, |app, _| app.execute("remote-test.mend"));
    wait_for!(counts);
    press(cx, "Reconnect Now");
    wait_for!(connected);
    wait_text!("\nwhile it was gone");

    // Another connection finds it again, with what it has printed.
    let go_on = view.read_with(cx, |app, _| app.distant.crash());
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Lost);
    view.update(cx, |app, _| go_on(&mut app.distant));
    let before = view.read_with(cx, |app, _| count(app));
    run(cx, "terminalNew");
    view.read_with(cx, |app, _| {
        let mut all = app.notices.list.items().iter();
        let text = "This window isn't connected to Test: managed.";
        assert!(all.any(|notice| notice.text.raw == text));
        assert_eq!(count(app), before);
    });
    press(cx, "Retry");
    wait_for!(connected);
    type_in(cx, "print still here");
    wait_text!("\nstill here");
    wait_text!(&format!("in {deep}"));

    // Another server doesn't know its programs. The terminal says so, and it
    // can start again.
    view.read_with(cx, |app, _| app.execute("remote-test.restart"));
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Lost);
    press(cx, "Retry");
    wait_for!(connected);
    wait_text!("\nstill here\n\nThe program of this terminal ended while the connection was gone.");
    draw(cx, "remote-terminals-ended");
    run(cx, "workbench.action.terminal.relaunch");
    wait_for!(|app: &Workbench, cx: &App| !shows(app, cx).contains("still here"));
    type_in(cx, "folder");
    wait_text!(&format!("in {deep}"));
    type_in(cx, "exit 0");
    wait_for!(move |app: &Workbench, _: &App| count(app) == before - 1);

    // Only its own command opens a shell of this computer. Extensions can't
    // reach it, and one beside it is here, too.
    let before = view.read_with(cx, |app, _| count(app));
    run(cx, terminals::profiles::local::NEW);
    wait_for!(|app: &Workbench, _: &App| count(app) == before + 1);
    wait_text!("NOT on the connected remote machine");
    let is_local = |app: &Workbench, cx: &App| {
        let id = app.current_terminal_id().unwrap();
        let term = term(app).unwrap();
        let (term, home) = (term.read(cx), std::env::home_dir());
        !term.is_far()
            && term.pid().is_some()
            && term.first_folder() == home.as_deref()
            && app.is_local_shell(id)
            && app.shell_detail().starts_with("Local")
            && app.guards_local_shell("workbench.action.terminal.sendSequence")
            && !app.guards_local_shell("workbench.action.terminal.new")
    };
    wait_for!(is_local);
    draw(cx, "remote-terminals-local");
    // Letters that show at once are for slow lines.
    view.update(cx, |app, cx| {
        let key = "terminal.integrated.localEchoEnabled";
        app.write_preference(false, key, json!("auto"), cx).unwrap();
    });
    draw(cx, "");
    let echoes = |app: &Workbench, cx: &App| term(app).unwrap().read(cx).has_echo();
    view.read_with(cx, |app, cx| assert!(!echoes(app, cx)));
    run(cx, "workbench.action.terminal.split");
    wait_for!(|app: &Workbench, _: &App| count(app) == before + 2);
    wait_for!(is_local);
    for _ in 0..2 {
        run(cx, "workbench.action.terminal.kill");
    }
    wait_for!(|app: &Workbench, _: &App| count(app) == before);
    run(cx, "terminalNew");
    wait_for!(|app: &Workbench, cx: &App| {
        count(app) == before + 1 && shows(app, cx).contains("there ")
    });
    wait_for!(echoes);
    println!(
        "Verified terminals of another computer: its shells and folders, links to files there, a profile, a connection that comes back or is new, a server that forgot them, and a shell of this computer only with the command for it."
    );
}
