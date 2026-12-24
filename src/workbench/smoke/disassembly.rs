//! The instructions of a paused program and the bytes of its values.
use super::{debug::list::Row, *};
use developer::tool::Kind;
use gpui::AsyncApp;
use host::debug::Status;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("disassembly");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let program = base.join("demo.machine");
    let start = "set a 5\nadd a 2\nset b 1\nprint a\n";
    fs::write(&program, format!("{start}{}", "nop\n".repeat(400))).unwrap();
    fs::write(
        base.join(".vscode/launch.json"),
        json!({"version":"0.2.0", "configurations":[
            {"name":"Demo", "type":"machine", "request":"launch", "program":program, "stopOnEntry":true}
        ]})
        .to_string(),
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![program.into()],
        extensions: vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/machine-debug")],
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
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // A pause at an instruction, with the view at it.
    let paused = |at: u64| {
        move |app: &Workbench, _: &App| {
            app.debug.status == Status::Paused
                && app.debug.frame_addresses()[0] == Some(at)
                && app
                    .debug
                    .disassembly
                    .entries
                    .iter()
                    .any(|e| e.address == at)
        }
    };
    let selected = |app: &Workbench| {
        let page = app.tool_page(Kind::Disassembly).unwrap();
        page.selected.parse::<u64>().unwrap()
    };
    wait_for!(|app: &Workbench, _: &App| {
        app.host.is_some() && app.debug.languages.as_deref() == Some(&["machine".to_owned()])
    });
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| {
        !app.debug.offers("debug.action.openDisassemblyView")
    }));
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.is_some() && app.choices.iter().any(|item| item.title == "Demo")
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.status == Status::Paused && app.debug.supports_disassembly
    });
    // The program starts in the editor. The command shows its instructions.
    assert!(view.read_with(cx, |app, _| !app.in_disassembly()));
    command(cx, "debug.action.openDisassemblyView");
    wait_for!(paused(0x1000));
    for _ in 0..3 {
        draw(cx, "");
    }
    draw(cx, "disassembly");
    view.downgrade()
        .update_in(cx, |app, w, _| {
            assert!(app.in_disassembly());
            assert_eq!(selected(app), 0x1000);
            assert!(
                app.tool_page(Kind::Disassembly)
                    .unwrap()
                    .focus
                    .is_focused(w)
            );
            let lines = app.debug.disassembly.lines(true);
            let sources = lines
                .iter()
                .filter(|line| matches!(line, debug::disassembly::Line::Source { .. }));
            assert!(sources.count() > 100);
        })
        .unwrap();

    // Steps go through instructions, and F9 is for the selected one.
    key(cx, "f10");
    wait_for!(paused(0x1004));
    assert!(view.read_with(cx, |app, _| app.in_disassembly() && selected(app) == 0x1000));
    for _ in 0..3 {
        key(cx, "down");
    }
    key(cx, "f9");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug
            .instructions
            .first()
            .is_some_and(|point| point.verified == Some(true) && point.address == "0x100c")
    });
    draw(cx, "disassembly-step");
    key(cx, "f5");
    wait_for!(paused(0x100c));
    command(cx, "editor.debug.action.copyAddress");
    let copied = view.read_with(cx, |app, cx| app.clipboard_text(cx));
    assert_eq!(copied.as_deref(), Some("0x100c"));

    // Another frame is somewhere else.
    view.read_with(cx, |app, _| app.select_debug_frame(2));
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.frame_addresses() == [Some(0x100c), Some(0xf08)]
    });
    for _ in 0..3 {
        draw(cx, "");
    }
    draw(cx, "disassembly-frame");
    view.read_with(cx, |app, _| app.select_debug_frame(1));
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.frame_addresses() == [Some(0x100c); 2] && app.debug.supports_disassembly
    });

    // Without the code there are fewer rows, and more come at both ends.
    command(cx, "debug.action.toggleDisassemblyViewSourceCode");
    wait_for!(|app: &Workbench, _: &App| !app.shows_source());
    draw(cx, "disassembly-only");
    let ends = |app: &Workbench| {
        let entries = &app.debug.disassembly.entries;
        [entries[0].address, entries[entries.len() - 1].address]
    };
    let [first, last] = view.read_with(cx, |app, _| ends(app));
    key(cx, "end");
    draw(cx, "");
    draw(cx, "");
    wait_for!(move |app: &Workbench, _: &App| ends(app)[1] > last);
    key(cx, "home");
    draw(cx, "");
    draw(cx, "");
    wait_for!(move |app: &Workbench, _: &App| ends(app)[0] < first);
    draw(cx, "");
    // What the user looked at did not move.
    let top = view.read_with(cx, |app, _| {
        let page = app.tool_page(Kind::Disassembly).unwrap();
        let scroll = page.scroll.0.borrow().base_handle.offset().y;
        let height = app.metrics(None, "").height;
        let at = (-f32::from(scroll) / height).round() as usize;
        app.debug.disassembly.entries[at].address
    });
    assert_eq!(top, first);
    command(cx, "debug.action.toggleDisassemblyViewSourceCode");
    wait_for!(|app: &Workbench, _: &App| app.shows_source());

    // A breakpoint at an instruction opens the view again.
    let id = view.read_with(cx, |app, _| app.debug.instructions[0].id.clone());
    command(cx, "debug.view");
    view.update(cx, |app, cx| {
        let is_known = app.debug.rows().contains(&Row::Instruction(id.clone()));
        assert!(is_known);
        app.toggle_instruction(0x101c, cx);
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.instructions.len() == 2
            && app
                .debug
                .instructions
                .iter()
                .all(|p| p.verified == Some(true))
    });
    draw(cx, "instruction-breakpoints");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.choose_point(Row::Instruction(id), w, cx);
            app.activate(0, w, cx);
            assert!(!app.in_disassembly());
        })
        .unwrap();
    key(cx, "f5");
    wait_for!(paused(0x101c));
    assert!(view.read_with(cx, |app, _| app.in_disassembly()));

    // The bytes of a value.
    let has_value = |name: &'static str, value: &'static str| {
        move |app: &Workbench, _: &App| {
            let words = app.debug.variables.get(&1);
            let mut words = words.into_iter().flatten();
            words.any(|item| item.name == name && item.value == value)
        }
    };
    wait_for!(has_value("a", "7"));
    command(cx, "workbench.debug.action.focusVariablesView");
    key(cx, "down");
    draw(cx, "");
    command(cx, "workbench.debug.viewlet.action.viewMemory");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.memory.bytes.get(..5) == Some(&[7, 0, 0, 0, 1].map(Some))
    });
    for _ in 0..3 {
        draw(cx, "");
    }
    draw(cx, "memory");
    key(cx, "1");
    draw(cx, "memory-digit");
    key(cx, "0");
    wait_for!(has_value("a", "16"));
    assert!(view.read_with(cx, |app, _| app.debug.memory.selected() == (1..2)));
    // The debugger changes values, and the bytes follow.
    view.read_with(cx, |app, _| {
        app.send(
            json!({"type":"debug","action":"setValue","context":app.debug.context,
            "parent":1,"name":"b","value":"258"}),
        );
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.memory.bytes.get(4..6) == Some(&[2, 1].map(Some))
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.memory_action(&debug::memory::MemoryAction::GoTo, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query.update(cx, |q, cx| q.replace_all("0x2027", w, cx));
        })
        .unwrap();
    draw(cx, "");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.memory.place(0) <= 0x2020
            && app.debug.memory.bytes.len() > 64
            && app.debug.memory.place(app.debug.memory.head()) == 0x2027
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let at = app.debug.memory.head();
            app.select_byte(at, true, false, w, cx);
        })
        .unwrap();
    for _ in 0..4 {
        key(cx, "shift-right");
    }
    command(cx, "workbench.action.closeSidebar");
    draw(cx, "memory-text");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.memory_action(&debug::memory::MemoryAction::Copy, w, cx);
            assert_eq!(app.clipboard_text(cx).as_deref(), Some("machi"));
        })
        .unwrap();

    // The end of the program leaves both to read, without its places.
    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.status == Status::Idle && !app.debug.supports_memory
    });
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(app.debug.frame_addresses(), [None; 2]);
        assert!(!app.debug.disassembly.entries.is_empty());
        assert_eq!(app.debug.instructions.len(), 2);
    });
    println!(
        "Verified instructions with their code, steps and breakpoints at them, and bytes of values that can be changed."
    );
}
