//! The Process Explorer. It stops only a process that this check started.
use super::*;
use crate::workbench::developer::{
    processes::{self, Row},
    tool::Kind,
};
use gpui::AsyncApp;
use std::process::{Child, Command, Stdio};

/// A shell in a shell. Both wait for input until this process closes it.
fn waiting() -> Child {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd.exe");
        command.args(["/d", "/k", "cmd.exe /d /k title inner"]);
        command
    } else {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "/bin/cat -u; read x"]);
        command
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window.
        command.creation_flags(0x0800_0000);
    }
    command.stdin(Stdio::piped());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    command.spawn().unwrap()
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, id: u32| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.select_tool_row(Kind::Processes, &id.to_string(), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let selected = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tool_page(Kind::Processes).unwrap().selected.clone()
        })
    };
    let row = |cx: &mut AsyncApp, id: u32| -> Option<Row> {
        view.read_with(cx, |app, cx| {
            app.process_rows(cx).into_iter().find(|row| row.id == id)
        })
    };
    let has = |app: &Workbench, id: u32| {
        let mut list = app.developer.processes.list.iter();
        list.any(|process| process.id == id)
    };

    cx.update(answers::install);
    let own = std::process::id();
    let mut outer = waiting();
    let outer_id = outer.id();
    let mut shell = None;
    run(cx, "terminalNew");
    wait_for!(|app: &Workbench, cx: &App| {
        shell = app.active_terminal().and_then(|t| t.read(cx).pid());
        shell.is_some()
    });
    let shell = shell.unwrap();
    run(cx, processes::OPEN);
    let mut inner = None;
    wait_for!(|app: &Workbench, _: &App| {
        let list = &app.developer.processes.list;
        inner = list.iter().find(|p| p.parent == outer_id).map(|p| p.id);
        inner.is_some() && has(app, shell)
    });
    let inner = inner.unwrap();

    // The tree starts with the app, and well-known processes have names.
    view.read_with(cx, |app, cx| {
        let rows = app.process_rows(cx);
        assert_eq!((rows[0].id, rows[0].depth), (own, 0));
        assert_eq!(rows[0].name, "Code GPUI");
        let host = rows.iter().find(|row| row.name == "extension-host");
        assert_eq!(host.unwrap().depth, 1);
        let shell = rows.iter().find(|row| row.id == shell).unwrap();
        assert!(shell.name.starts_with("terminal: "), "{}", shell.name);
        let list = &app.developer.processes.list;
        assert!(list[0].memory > 10 << 20);
        assert_eq!(app.developer.processes.error, None);
    });
    assert_eq!(row(cx, outer_id).unwrap().depth, 1);
    assert_eq!(row(cx, inner).unwrap().depth, 2);
    // The second look can say how busy they are.
    wait_for!(|app: &Workbench, _: &App| app.developer.processes.list[0].load > 0.);

    // Left closes the part below, or goes to the parent.
    select(cx, inner);
    press(cx, "left");
    assert_eq!(selected(cx), outer_id.to_string());
    draw(cx, "processes");
    press(cx, "left");
    assert_eq!(row(cx, outer_id).unwrap().open, Some(false));
    assert!(row(cx, inner).is_none());
    press(cx, "right");
    press(cx, "right");
    assert_eq!(selected(cx), inner.to_string());
    let copy = if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    };
    press(cx, copy);
    let copied = cx.update(|cx| clipboard::get(cx).and_then(|item| item.text()));
    let copied = copied.unwrap();
    assert!(copied.starts_with("Process Name\tCPU (%)\tMemory (MB)\tPID\n"));
    assert!(copied.ends_with(&format!("\t{inner}")), "{copied}");

    // It never stops the app, and nothing without a yes.
    select(cx, own);
    press(cx, "alt-e");
    view.read_with(cx, |app, _| {
        let (_, text) = app.toast.as_ref().unwrap();
        assert_eq!(text, "This is Code GPUI itself. Close its window.");
    });
    view.update(cx, |app, _| app.toast = None);
    let question = {
        let name: String = row(cx, inner).unwrap().name.chars().take(60).collect();
        format!("Kill the process {name} ({inner})?")
    };
    for (button, stops) in [("Cancel", false), ("Kill Process", true)] {
        cx.update(|cx| answers::expect(cx, &question, button));
        select(cx, inner);
        press(cx, "alt-e");
        if stops {
            wait_for!(|app: &Workbench, _: &App| !has(app, inner));
        } else {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            assert!(view.read_with(cx, |app, _| has(app, inner)));
        }
    }
    assert!(cx.update(|cx| answers::done(cx)));
    assert!(outer.try_wait().unwrap().is_none(), "Only the inner one");
    drop(outer.stdin.take());
    outer.wait().unwrap();
    wait_for!(|app: &Workbench, _: &App| !has(app, outer_id));

    // It looks only while somebody can see it.
    assert!(view.read_with(cx, |app, _| app.developer.processes.watching()));
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| !app.developer.processes.watching());
    println!(
        "Verified the tree of processes with names, CPU and memory, its keys and copies, and the question before a process stops."
    );
}
