use super::*;
use gpui::AsyncApp;

async fn request(view: &Entity<Workbench>, cx: &mut AsyncApp, args: Value) -> Value {
    run_test(view, cx, "test.layout", args).await
}

async fn run_test(view: &Entity<Workbench>, cx: &mut AsyncApp, id: &str, args: Value) -> Value {
    let count = view.read_with(cx, |a, _| {
        a.send(json!({"type":"command","id":id,"args":args}));
        a.output.len()
    });
    let response = |a: &Workbench, _: &App| {
        a.output.iter().skip(count).find_map(|line| {
            let value = serde_json::from_str::<Value>(line).ok()?;
            (value.get("layout").is_some()
                || (id == "test.layoutSettings" && value.is_array())
                || value.get("focused").is_some()
                || value.get("error").is_some())
            .then_some(value)
        })
    };
    wait_until!(view, cx, |a, app| response(a, app).is_some());
    let value = view.read_with(cx, response).unwrap();
    view.update(cx, |a, _| a.toast = None);
    value
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    let grid = request(
        view,
        cx,
        json!(["workbench.action.editorLayoutTwoByTwoGrid"]),
    )
    .await;
    assert_eq!(grid["groups"], json!([["notes.txt"], [], [], []]), "{grid}");
    assert_eq!(grid["layout"]["groups"][1]["size"], 440);
    draw(cx, "layout-grid");
    let layout =
        json!({"orientation":0,"groups":[{"size":3},{"size":5,"groups":[{"size":1},{"size":2}]}]});
    let set = request(view, cx, json!(["vscode.setEditorLayout", layout])).await;
    assert_eq!(set["groups"], json!([["notes.txt"], [], []]));
    // AppKit can add a pixel to the requested window height.
    let height = view
        .downgrade()
        .update_in(cx, |_, w, _| {
            f32::from(w.viewport_size().height).round() as u32 - 35 - 22
        })
        .unwrap();
    let top = (height + 1) / 3;
    assert_eq!(
        set["layout"],
        json!({"orientation":0,"groups":[{"size":330},{"size":550,"groups":[{"size":top},{"size":height-top}]}]})
    );
    draw(cx, "layout-weighted");
    drag(cx, 630., 155., 660., 155.);
    let now = request(view, cx, json!([])).await;
    assert_eq!(now["layout"]["groups"][0]["size"], 360);
    let bad = request(
        view,
        cx,
        json!(["vscode.setEditorLayout",{"groups":[{},{"size":-1}]}]),
    )
    .await;
    assert!(bad.get("error").is_some());
    assert_eq!(request(view, cx, json!([])).await, now);
    command(cx, "group.third");
    command(cx, "new");
    key(cx, "q");
    command(cx, "group.pin");
    let first = view.read_with(cx, |a, _| a.active);
    let two = request(view, cx, json!(["workbench.action.editorLayoutTwoRows"])).await;
    assert_eq!(two["groups"], json!([["notes.txt"], ["Untitled-1"]]));
    view.read_with(cx, |a, _| {
        assert_eq!(a.groups.focused(), 1);
        assert_eq!(a.active, first);
        assert!(a.groups.is_pinned(first));
        assert!(a.tabs[first].dirty());
    });
    draw(cx, "layout-merged");
    command(cx, "workbench.action.editorLayoutSingle");
    let one = request(view, cx, json!([])).await;
    assert_eq!(one["groups"], json!([["Untitled-1", "notes.txt"]]));
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[first]
        .doc()
        .unwrap()
        .text
        .is_empty());
    println!(
        "Verified editor layout extension calls, measured split sizes, invalid input, empty groups, pinned dirty tabs and undo after merging."
    );
}

pub(super) async fn sizing(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    use group_sizing::*;
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    let width = |cx: &mut AsyncApp, id: &str| {
        draw(cx, "");
        draw(cx, id);
        view.read_with(cx, |a, cx| {
            f32::from(
                a.tabs[a.active]
                    .editor()
                    .unwrap()
                    .read(cx)
                    .input_bounds()
                    .size
                    .width,
            )
        })
    };
    let check = |actual: f32, expected: f32| {
        assert!(
            (actual - expected).abs() < 1.5,
            "{actual} expected {expected}"
        )
    };
    command(cx, "split");
    let normal = width(cx, "sizing-normal");
    let max = request(view, cx, json!([MAXIMIZE])).await;
    assert_eq!(max["groups"], json!([["notes.txt"], ["Untitled-1"]]));
    view.read_with(cx, |a, _| assert!(a.groups.maximized()));
    let wide = width(cx, "sizing-maximized");
    assert!(wide > normal + 400.);
    key(cx, "cmd-k");
    key(cx, "cmd-m");
    check(width(cx, ""), normal);
    let resized = request(view, cx, json!([WIDER])).await;
    assert_eq!(resized["layout"]["groups"][1]["size"], 500);
    check(width(cx, "sizing-wider"), normal + 60.);
    command(cx, MAXIMIZE);
    command(cx, "group.first");
    check(width(cx, ""), normal - 59.);
    command(cx, EXPAND);
    let expanded = width(cx, "sizing-expanded");
    check(expanded, normal + 251.);
    command(cx, "group.second");
    check(width(cx, ""), expanded - 1.);
    key(cx, "cmd-k");
    key(cx, "=");
    check(width(cx, "sizing-even"), normal);
    command(cx, TOGGLE);
    assert!(width(cx, "") > normal + 200.);
    command(cx, TOGGLE);
    check(width(cx, ""), normal);
    command(cx, "group.join");
    command(cx, "explorer");
    draw(cx, "");
    command(cx, BIGGER);
    view.read_with(cx, |a, _| assert_eq!(a.sidebar_width, 312.));
    command(cx, WIDER);
    view.read_with(cx, |a, _| assert_eq!(a.sidebar_width, 252.));
    command(cx, "problems");
    command(cx, TALLER);
    view.read_with(cx, |a, _| assert_eq!(a.bottom_height, 185.));
    command(cx, "secondary");
    draw(cx, "");
    let secondary = view.read_with(cx, |a, _| a.secondary.width);
    command(cx, SMALLER);
    view.read_with(cx, |a, _| assert_eq!(a.secondary.width, secondary - 60.));
    command(cx, "split");
    command(cx, MAXIMIZE_HIDE);
    draw(cx, "sizing-hide-bars");
    view.read_with(cx, |a, _| {
        assert!(
            a.groups.maximized() && !a.sidebar_visible && !a.secondary.visible && a.bottom_visible
        )
    });
    click(cx, 1082., 52.);
    view.read_with(cx, |a, _| assert!(!a.groups.maximized()));
    println!(
        "Verified maximize, restore button, group switching, expand, equal sizes, focused view resizing and extension controls."
    );
}

pub(super) async fn navigation(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    command(cx, "workbench.action.editorLayoutTwoRowsRight");
    draw(cx, "");
    click(cx, 900., 550.);
    wait_until!(view, cx, |a: &Workbench, _: &App| a.active == NO_EDITOR
        && a.groups.focused() == 2);
    draw(cx, "groups-empty-focus");
    let report = run_test(view, cx, "test.layoutFocus", json!([])).await;
    assert_eq!(
        report,
        json!({"focused":3,"editor":null,"groups":[["notes.txt"],[],[]]})
    );
    let left = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["workbench.action.focusLeftGroup"]),
    )
    .await;
    assert_eq!(left["focused"], 1);
    assert!(left["editor"].as_str().unwrap().ends_with("notes.txt"));
    key(cx, "cmd-k");
    key(cx, "cmd-right");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.focused() == 2
        && a.active == NO_EDITOR);
    command(cx, "workbench.action.focusBelowGroupWithoutWrap");
    view.read_with(cx, |a, _| assert_eq!(a.groups.focused(), 2));
    command(cx, "workbench.action.focusBelowGroup");
    view.read_with(cx, |a, _| assert_eq!(a.groups.focused(), 1));
    let preload = run_test(view, cx, "test.layoutFocus", json!(["preload"])).await;
    assert_eq!(
        preload,
        json!({"focused":2,"editor":null,"groups":[["notes.txt","main.rs"],[],[]]})
    );
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 2);
    key(cx, "cmd-2");
    key(cx, "cmd-n");
    key(cx, "q");
    command(cx, "group.pin");
    let ix = view.read_with(cx, |a, _| a.active);
    key(cx, "cmd-k");
    key(cx, "left");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.focused() == 0
        && a.active == ix
        && a.groups.is_pinned(ix));
    draw(cx, "groups-moved");
    let moved = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["workbench.action.moveActiveEditorGroupRight"]),
    )
    .await;
    assert_eq!(
        moved["groups"],
        json!([["notes.txt", "main.rs"], ["Untitled-1"]])
    );
    assert_eq!(moved["focused"], 2);
    view.read_with(cx, |a, _| {
        assert!(a.tabs[ix].dirty() && a.groups.is_pinned(ix))
    });
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[ix]
        .doc()
        .unwrap()
        .text
        .is_empty());
    key(cx, "cmd-3");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 3
        && a.active == NO_EDITOR);
    command(cx, "group.join");
    view.read_with(cx, |a, _| {
        assert!(a.active < a.tabs.len() && a.groups.len() == 1)
    });
    println!(
        "Verified directional focus, wrap, MRU, real empty groups, extension state, background loading, group movement and undo."
    );
}

pub(super) async fn tab_moves(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    assert_eq!(
        run_test(view, cx, "test.layoutSettings", json!([])).await,
        json!([true, "right", "right", true])
    );
    command(cx, "new");
    key(cx, "q");
    let ix = view.read_with(cx, |a, _| a.active);
    let moved = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["workbench.action.moveEditorToRightGroup"]),
    )
    .await;
    assert_eq!(moved["focused"], 2);
    assert_eq!(moved["groups"], json!([["notes.txt"], ["Untitled-1"]]));
    view.update(cx, |a, cx| {
        a.write_preference(true, "workbench.editor.closeEmptyGroups", json!(false), cx)
            .unwrap();
        a.write_preference(
            true,
            "workbench.editor.openSideBySideDirection",
            json!("down"),
            cx,
        )
        .unwrap();
    });
    let returned = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["moveActiveEditor",{"by":"group","to":"position","value":1}]),
    )
    .await;
    assert_eq!(returned["focused"], 1);
    assert_eq!(returned["groups"], json!([["notes.txt", "Untitled-1"], []]));
    if cfg!(target_os = "macos") {
        key(cx, "cmd-k");
        key(cx, "cmd-shift-left");
    } else {
        key(cx, "ctrl-shift-pageup");
    }
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.indices(0)
        == [ix, 0]);
    command(cx, "new");
    let inserted = run_test(view, cx, "test.layoutFocus", json!([])).await;
    assert_eq!(
        inserted["groups"],
        json!([["Untitled-1", "Untitled-2", "notes.txt"], []])
    );
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs.len() == 2);
    view.downgrade()
        .update_in(cx, |a, w, cx| a.activate(ix, false, w, cx))
        .unwrap();
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-ctrl-right"
        } else {
            "ctrl-alt-right"
        },
    );
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.focused() == 1
        && a.active == ix);
    let next = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["workbench.action.moveEditorToNextGroup"]),
    )
    .await;
    assert_eq!(next["groups"], json!([["notes.txt"], [], ["Untitled-1"]]));
    view.read_with(cx, |a, _| {
        assert!(a.tabs[ix].dirty());
        let groups::Layout::Split { children, .. } = &a.groups.layout else {
            panic!()
        };
        assert!(children[1].root().0);
    });
    draw(cx, "tab-moved-down");
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[ix]
        .doc()
        .unwrap()
        .text
        .is_empty());
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs.len() == 1
        && a.active == NO_EDITOR);
    let empty = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["workbench.action.moveEditorToLeftGroup"]),
    )
    .await;
    assert_eq!(
        empty,
        json!({"focused":3,"editor":null,"groups":[["notes.txt"],[],[]]})
    );
    let added = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["workbench.action.newGroupAbove"]),
    )
    .await;
    assert_eq!(
        added,
        json!({"focused":3,"editor":null,"groups":[["notes.txt"],[],[],[]]})
    );
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 3);
    println!(
        "Verified tab moves, insertion order, keyboard shortcuts, retained empty groups, directional creation, undo and extension state."
    );
}

pub(super) async fn recent_close(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    let close_clean = |cx: &mut AsyncApp, title: &str| {
        view.read_with(cx, |a, _| {
            let tab = &a.tabs[a.active];
            assert_eq!(tab.title(), title);
            assert!(!tab.dirty());
        });
        key(cx, "cmd-w");
    };

    // Both middle tabs have notes to the left and the same unsaved draft
    // to the right. Only the live setting should change the close target.
    command(cx, "new");
    command(cx, "new");
    key(cx, "q");
    let draft = view.read_with(cx, |a, _| a.tabs[a.active].editor().unwrap().clone());
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[a.active].dirty());
    command(cx, "next");
    command(cx, "next");
    close_clean(cx, "Untitled-1");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs.len() == 2);
    view.read_with(cx, |a, _| assert_eq!(a.tabs[a.active].title(), "notes.txt"));
    draw(cx, "close-recent");
    view.update(cx, |a, cx| {
        a.write_preference(
            true,
            "workbench.editor.focusRecentEditorAfterClose",
            json!(false),
            cx,
        )
        .unwrap();
    });
    command(cx, "new");
    close_clean(cx, "Untitled-3");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs.len() == 2);
    view.read_with(cx, |a, _| {
        assert!(a.tabs[a.active].editor() == Some(&draft));
        assert!(a.tabs[a.active].dirty());
    });
    draw(cx, "close-adjacent");

    // Group focus still follows history when tab close uses adjacency.
    // Closing the middle pane should return to the previously focused left pane.
    command(cx, "workbench.action.editorLayoutThreeColumns");
    command(cx, "workbench.action.moveEditorToLastGroup");
    command(cx, "group.second");
    command(cx, "new");
    command(cx, "group.first");
    command(cx, "group.second");
    close_clean(cx, "Untitled-4");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 2);
    let focus = run_test(view, cx, "test.layoutFocus", json!([])).await;
    assert_eq!(focus["focused"], 1);
    assert_eq!(focus["groups"], json!([["notes.txt"], ["Untitled-2"]]));
    assert!(focus["editor"].as_str().unwrap().ends_with("notes.txt"));

    // Keeping an empty pane after a tab close must not block an explicit
    // window.tabGroups.close(group) on a populated group.
    view.update(cx, |a, cx| {
        a.write_preference(true, "workbench.editor.closeEmptyGroups", json!(false), cx)
            .unwrap();
    });
    command(cx, "group.third");
    command(cx, "new");
    close_clean(cx, "Untitled-5");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.active == NO_EDITOR);
    view.read_with(cx, |a, _| assert_eq!(a.groups.focused(), 2));
    command(cx, "new");
    view.read_with(cx, |a, _| {
        assert_eq!(a.groups.indices(2), &[a.active]);
        assert!(!a.tabs[a.active].dirty());
    });
    // A stale group membership or dirty sibling must veto the entire batch.
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            let id = a.tabs[a.active].tab_id();
            assert!(!a.close_group_tabs(&[id], &[0], true, w, cx));
        })
        .unwrap();
    let refused = run_test(view, cx, "test.layoutCloseGroup", json!([3, 2])).await;
    assert_eq!(refused["closed"], false);
    assert_eq!(
        refused["groups"],
        json!([["notes.txt"], ["Untitled-2"], ["Untitled-6"]])
    );
    let closed = run_test(view, cx, "test.layoutCloseGroup", json!([3])).await;
    assert_eq!(closed["closed"], true, "{closed}");
    assert_eq!(closed["focused"], focus["focused"]);
    assert_eq!(closed["groups"], focus["groups"]);
    assert_eq!(closed["editor"], focus["editor"]);
    draw(cx, "close-group");
    command(cx, "group.second");
    view.read_with(cx, |a, _| {
        assert!(a.tabs[a.active].editor() == Some(&draft));
        assert_eq!(a.tabs[a.active].doc().unwrap().text.as_ref(), "q");
    });
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    println!(
        "Verified recent and adjacent tab selection, group focus, explicit group close and draft undo."
    );
}
