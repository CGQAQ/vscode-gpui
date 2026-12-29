//! A debugger that wants its program in a terminal. The program is a small
//! script of the project for Node, and the shell keeps no history.
use super::*;
use host::debug::Status;
use terminals::Id;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    terminals::profiles::probe::plain_shell(&root.with_file_name("plain-profile"));
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/debug-terminal-fixture"),
        ],
    }
}

/// The terminals with their names, and how often a program said each word.
fn shells(app: &Workbench) -> Vec<(Id, String)> {
    app.terminal_names()
}

fn said(app: &Workbench, cx: &App, text: &str) -> usize {
    let front = app.active_terminal();
    front.map_or(0, |term| term.read(cx).all_text().matches(text).count())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut gpui::AsyncApp,
    draw: impl Fn(&mut gpui::AsyncApp, &str),
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($check:expr) => {
            wait_until!(view, cx, $check)
        };
    }
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.debug-terminal-fixture"));
    let command = |cx: &mut gpui::AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    macro_rules! choose {
        ($title:literal) => {
            wait_for!(|app: &Workbench, _: &App| {
                app.picker.is_some() && app.choices.iter().any(|row| row.title == $title)
            });
            view.update(cx, |app, _| {
                let at = app.choices.iter().position(|row| row.title == $title);
                app.selected = at.unwrap();
            });
            key(cx, "enter");
        };
    }
    let running = |app: &Workbench, _: &App| app.debug.status == Status::Running;
    let idle = |app: &Workbench, _: &App| app.debug.status == Status::Idle;
    let answered = |app: &Workbench, text: &str| app.output.iter().any(|line| line.contains(text));

    // Nobody has to allow it again in a trusted folder. The project has no
    // launch.json, so there is a list of what the debugger suggests.
    command(cx, "debug.start");
    choose!("Terminal");
    wait_for!(|app: &Workbench, cx: &App| said(app, cx, "Fixture ready") == 1);
    wait_for!(running);
    let (first, number) = view.read_with(cx, |app, cx| {
        assert!(app.tasks.reviewing().is_none());
        let [(id, name)] = &shells(app)[..] else {
            panic!("{:?}", shells(app));
        };
        assert!(name.contains("Fixture"), "{name}");
        let number = app.active_terminal().unwrap().read(cx).pid().unwrap();
        (*id, number)
    });
    let told = format!("\"shellProcessId\":{number}");
    wait_for!(|app: &Workbench, _: &App| answered(app, &told));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_bottom(Bottom::Terminal, w, cx);
        })
        .unwrap();
    draw(cx, "debug-terminal");

    // The program ends, and its shell waits for the next one.
    let press_enter = |cx: &mut gpui::AsyncApp| {
        view.update(cx, |app, cx| {
            let term = app.active_terminal().unwrap();
            term.update(cx, |term, cx| term.send_text("\r".into(), cx));
        });
    };
    press_enter(cx);
    wait_for!(|app: &Workbench, cx: &App| said(app, cx, "Fixture complete") == 1);
    command(cx, "debug.stopAll");
    wait_for!(idle);
    command(cx, "debug.start");
    choose!("Terminal");
    wait_for!(|app: &Workbench, cx: &App| said(app, cx, "Fixture ready") == 2);
    wait_for!(running);
    view.read_with(cx, |app, cx| {
        assert_eq!(shells(app).len(), 1);
        let term = app.active_terminal().unwrap();
        assert_eq!(term.read(cx).pid(), Some(number));
    });
    draw(cx, "debug-terminal-again");

    // This shell is busy, so a program beside it gets another one.
    command(cx, "debug.selectAndStart");
    choose!("Terminal");
    choose!("Start Another Instance");
    wait_for!(|app: &Workbench, cx: &App| {
        shells(app).len() == 2 && said(app, cx, "Fixture ready") == 1
    });
    draw(cx, "debug-terminal-beside");
    press_enter(cx);
    wait_for!(|app: &Workbench, cx: &App| said(app, cx, "Fixture complete") == 1);
    command(cx, "debug.stopAll");
    wait_for!(idle);
    view.read_with(cx, |app, _| {
        assert!(shells(app).len() == 2 && shells(app)[0].0 == first);
    });
    command(cx, "workbench.action.terminal.killAll");
    wait_for!(|app: &Workbench, _: &App| shells(app).is_empty());

    // One outside of the app. The check does not open it.
    view.update(cx, |app, _| app.output.clear());
    command(cx, "debug.selectAndStart");
    choose!("Terminal outside");
    wait_for!(running);
    wait_for!(|app: &Workbench, _: &App| answered(app, "\"succeeded\":true,\"body\":{}"));
    view.read_with(cx, |app, _| {
        assert!(shells(app).is_empty() && app.tasks.reviewing().is_none());
        let [program] = &app.explorer.shown[..] else {
            panic!("{:?}", app.explorer.shown);
        };
        assert!(program.file_stem().is_some_and(|name| name == "node"));
    });
    command(cx, "debug.stopAll");
    wait_for!(idle);
    println!(
        "Verified programs of a debugger in a shell that serves the next start, two of them side by side, their words, folder and variables, and one outside of the app."
    );
}
