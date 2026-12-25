//! Variables, Watch and Call Stack with the keyboard: values that open again
//! after a step, that change, and that are copied.
use super::{
    debug::{stack::StackRow, values::Pane},
    *,
};
use gpui::{AnyWindowHandle, AsyncApp, MouseMoveEvent, PlatformInput, point};
use host::debug::Status;

fn rows(app: &Workbench, pane: Pane) -> Vec<String> {
    let rows = app.debug.shown_values(pane).into_iter();
    rows.map(|row| format!("{}={}", row.trail.join("."), row.item.value))
        .collect()
}

fn chosen(app: &Workbench, pane: Pane) -> String {
    let chosen = app.debug.tree(pane).list.chosen.as_ref();
    chosen.map(|trail| trail.join(".")).unwrap_or_default()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("counting");
    fs::write(base.join("notes.txt"), "count \n").unwrap();
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, id: &'static str| {
        key(cx, id);
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&base.join(name), Some(Pos { line, character }), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(matches!(&app.picker, Some(Picker::Debug(_))));
                app.query.update(cx, |q, cx| q.set_value(text, w, cx));
            })
            .unwrap();
        press(cx, "enter");
    };
    let forget_copy = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| app.copy_text(String::new(), cx));
    };
    let at = |cx: &mut AsyncApp, pane| view.read_with(cx, |app, _| chosen(app, pane));
    let has = |pane, row: &'static str| {
        move |app: &Workbench, _: &App| rows(app, pane).iter().any(|r| r == row)
    };
    let copied = |text: &'static str| {
        move |app: &Workbench, cx: &App| app.clipboard_text(cx).as_deref() == Some(text)
    };
    let (edit, remove) = if cfg!(target_os = "macos") {
        ("enter", "cmd-backspace")
    } else {
        ("f2", "delete")
    };

    open(cx, "demo.counter", 0, 0);
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active].doc().unwrap().language() == "counter"
    });
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        let mut choices = app.choices.iter();
        choices.any(|item| item.title == "Debug Counter")
    });
    key(cx, "enter");
    wait_for!(has(Pane::Variables, "Locals.count=0"));

    // The keys walk through the values and open them.
    command(cx, "workbench.debug.action.focusVariablesView");
    assert_eq!(at(cx, Pane::Variables), "Locals");
    press(cx, "down");
    press(cx, "down");
    assert_eq!(at(cx, Pane::Variables), "Locals.program");
    press(cx, "right");
    wait_for!(has(Pane::Variables, "Locals.program.next=(...)"));
    press(cx, "right");
    assert_eq!(at(cx, Pane::Variables), "Locals.program.line");
    press(cx, "end");
    assert_eq!(at(cx, Pane::Variables), "Locals.program.next");
    draw(cx, "debug-values");
    view.read_with(cx, |app, _| app.show_lazy(2, 1));
    wait_for!(has(Pane::Variables, "Locals.program.next=add 2"));
    view.update(cx, |app, cx| {
        app.write_preference(false, "debug.showVariableTypes", json!(true), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    draw(cx, "debug-value-types");

    // The search looks at names and values, and hides the other rows.
    for name in ["f3", "a", "d", "d"] {
        press(cx, name);
    }
    assert_eq!(at(cx, Pane::Variables), "Locals.program.next");
    draw(cx, "debug-values-search");
    command(cx, tree_find::MODE);
    assert_eq!(
        view.read_with(cx, |app, _| rows(app, Pane::Variables)),
        ["Locals=", "Locals.program={…}", "Locals.program.next=add 2"]
    );
    draw(cx, "debug-values-filter");
    press(cx, "escape");
    assert_eq!(
        view.read_with(cx, |app, _| rows(app, Pane::Variables))
            .len(),
        5
    );

    // Copies and Watch take the name of a value in the program.
    command(cx, "debug.copyEvaluatePath");
    assert!(view.read_with(cx, copied("program.next")));
    command(cx, "debug.addToWatchExpressions");
    wait_for!(has(Pane::Watch, "program.next=add 2"));
    press(cx, "left");
    assert_eq!(at(cx, Pane::Variables), "Locals.program");
    press(cx, "cmd-c");
    wait_for!(copied("{\n  \"line\": 1,\n  \"next\": \"add 2\"\n}"));

    // A change loads all values anew. What was open opens again.
    press(cx, "up");
    press(cx, edit);
    write(cx, "40");
    wait_for!(has(Pane::Variables, "Locals.count=40"));
    wait_for!(has(Pane::Variables, "Locals.program.line=1"));
    assert_eq!(at(cx, Pane::Variables), "Locals.count");
    key(cx, "f10");
    wait_for!(has(Pane::Variables, "Locals.count=42"));
    wait_for!(has(Pane::Variables, "Locals.program.line=2"));
    command(cx, "workbench.debug.action.focusVariablesView");
    press(cx, "home");
    press(cx, "left");
    assert_eq!(
        view.read_with(cx, |app, _| rows(app, Pane::Variables)),
        ["Locals="]
    );
    key(cx, "f10");
    wait_for!(has(Pane::Watch, "program.next=print"));
    assert_eq!(
        view.read_with(cx, |app, _| rows(app, Pane::Variables)),
        ["Locals="]
    );
    command(cx, "workbench.debug.action.focusVariablesView");
    press(cx, "right");
    wait_for!(has(Pane::Variables, "Locals.program.line=3"));
    command(cx, "variables.collapse");
    assert_eq!(
        view.read_with(cx, |app, _| rows(app, Pane::Variables)),
        ["Locals="]
    );

    // Text of the editor goes to Watch. The extension knows what `add` means.
    open(cx, "demo.counter", 1, 1);
    command(cx, "editor.debug.action.selectionToWatch");
    wait_for!(has(Pane::Watch, "count=47"));
    open(cx, "demo.counter", 1, 0);
    for _ in 0..3 {
        press(cx, "shift-right");
    }
    command(cx, "editor.debug.action.selectionToWatch");
    wait_for!(|app: &Workbench, _: &App| app.debug.watches.last().is_some_and(|row| row.failed));
    command(cx, "workbench.debug.action.focusWatchView");
    assert_eq!(at(cx, Pane::Watch), "add");
    // A pointer over the row of `count` shows its buttons.
    handle
        .update(cx, |_, w, cx| {
            let event = MouseMoveEvent {
                position: point(px(120.), px(218.)),
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseMove(event), cx);
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "debug-watch");
    press(cx, remove);
    assert_eq!(at(cx, Pane::Watch), "count");
    press(cx, edit);
    write(cx, "program");
    wait_for!(has(Pane::Watch, "program={…}"));
    assert_eq!(at(cx, Pane::Watch), "program");
    command(cx, "workbench.debug.action.focusWatchView");
    press(cx, "enter");
    wait_for!(has(Pane::Watch, "program.line=3"));
    press(cx, "cmd-alt-c");
    assert!(view.read_with(cx, copied("program")));
    command(cx, "workbench.debug.viewlet.action.copyAllWatchExpressions");
    assert!(view.read_with(cx, copied("program.next: print\nprogram: {…}")));
    // A step keeps the open value of Watch too.
    key(cx, "f10");
    wait_for!(has(Pane::Watch, "program.line=4"));
    command(cx, "watch.collapse");
    assert_eq!(view.read_with(cx, |app, _| rows(app, Pane::Watch)).len(), 2);

    // A line of an editor is evaluated, and the editor keeps the focus.
    open(cx, "notes.txt", 0, 2);
    let lines = view.read_with(cx, |app, _| app.repl.output().len());
    command(cx, "editor.debug.action.selectionToRepl");
    wait_for!(|app: &Workbench, _: &App| app.repl.output().len() > lines
        && app.repl.output().back().is_some_and(|line| line == "47"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap();
            assert!(editor.read(cx).focus_handle(cx).is_focused(w));
        })
        .unwrap();

    // The call stack as text.
    forget_copy(cx);
    command(cx, "workbench.debug.action.focusCallStackView");
    view.read_with(cx, |app, _| {
        assert_eq!(app.debug.stack.chosen, Some(StackRow::Frame(7)));
    });
    for name in ["f3", "d", "e", "m", "o"] {
        press(cx, name);
    }
    draw(cx, "debug-stack-search");
    press(cx, "escape");
    command(cx, "debug.copyStackTrace");
    let text = view.read_with(cx, |app, cx| app.clipboard_text(cx).unwrap());
    assert!(
        text.starts_with("main (") && text.ends_with("demo.counter:4)"),
        "{text}"
    );
    draw(cx, "debug-stack-row");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active]
            .path()
            .is_some_and(|path| path.ends_with("demo.counter"))
    });
    command(cx, "debug.watchClear");
    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    println!(
        "Verified Variables, Watch and Call Stack with keys, values that stay open after a step, copies, and text from the editor."
    );
}
