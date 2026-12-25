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

async fn split_state(view: &Entity<Workbench>, cx: &mut AsyncApp, args: Value) -> Value {
    let state = run_test(view, cx, "test.layoutSplit", args).await;
    assert_eq!(state["ok"], true, "{state}");
    assert_eq!(state["documents"], 1, "{state}");
    assert_eq!(state["shared"], true, "{state}");
    assert_eq!(state["active"], state["focused"], "{state}");
    state
}

fn group_editor(app: &Workbench, group: usize) -> &Entity<EditorState> {
    app.tabs[app.groups.selected(group).unwrap()]
        .editor()
        .expect("Expected a text editor")
}

const SELECTIONS: &str = "test.layoutSelectionSource";

async fn expect_selection(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    column: usize,
    kind: &str,
    expected: &[[usize; 4]],
) -> Value {
    // Check GPUI and the public API independently. A drag can produce several
    // changes, all of which must belong to the same editor and input source.
    let native = |a: &Workbench, cx: &App| {
        let editor = group_editor(a, column - 1).read(cx);
        let (first, rest) = document::selections(editor);
        std::iter::once(first)
            .chain(rest)
            .map(|(from, to)| [from.line, from.character, to.line, to.character])
            .collect::<Vec<_>>()
    };
    assert_eq!(
        view.read_with(cx, native),
        expected,
        "{kind} in column {column}"
    );
    let report = run_test(view, cx, SELECTIONS, json!([])).await;
    let editor = &report["views"][column - 1];
    assert_eq!(editor["selections"], json!(expected), "{report}");
    let changes = report["changes"].as_array().unwrap();
    assert!(!changes.is_empty(), "Missing {kind} event in {report}");
    for event in changes {
        assert_eq!(event["kind"], kind, "{report}");
        assert_eq!(event["column"], column, "{report}");
        assert_eq!(event["editor"], editor["editor"], "{report}");
    }
    assert_eq!(changes.last().unwrap()["selections"], editor["selections"]);
    report
}

pub(super) async fn selection_source(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let point = |cx: &mut AsyncApp, line, character| {
        draw(cx, "");
        view.read_with(cx, |a, cx| {
            let editor = group_editor(a, 0).read(cx);
            let offset = Pos { line, character }.byte(editor.text());
            let p = editor.range_to_bounds(&(offset..offset)).unwrap().center();
            (f32::from(p.x), f32::from(p.y))
        })
    };
    let initial = run_test(view, cx, SELECTIONS, json!([])).await;
    let left = &initial["views"][0]["editor"];
    let (x, y) = point(cx, 0, 2);
    click(cx, x, y);
    expect_selection(view, cx, 1, "Mouse", &[[0, 2, 0, 2]]).await;
    key(cx, "right");
    expect_selection(view, cx, 1, "Keyboard", &[[0, 3, 0, 3]]).await;
    key(cx, "z");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[a.active].dirty());
    expect_selection(view, cx, 1, "Keyboard", &[[0, 4, 0, 4]]).await;
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    run_test(view, cx, SELECTIONS, json!([])).await;
    let (x, y) = point(cx, 0, 1);
    let (end_x, end_y) = point(cx, 0, 9);
    drag(cx, x, y, end_x, end_y);
    expect_selection(view, cx, 1, "Mouse", &[[0, 1, 0, 9]]).await;
    draw(cx, "selection-source-drag");

    // Reverse-select the emoji via the extension, then add a cursor using
    // a workbench command. The next mouse click must regain its own source.
    split_state(view, cx, json!(["select", 1, 0, 8, 0, 6])).await;
    expect_selection(view, cx, 1, "Command", &[[0, 8, 0, 6]]).await;
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd("editor.action.insertCursorBelow"), w, cx);
        })
        .unwrap();
    expect_selection(view, cx, 1, "Command", &[[1, 8, 1, 6], [0, 8, 0, 6]]).await;
    let (x, y) = point(cx, 0, 4);
    click(cx, x, y);
    expect_selection(view, cx, 1, "Mouse", &[[0, 4, 0, 4]]).await;
    key(cx, "left");
    expect_selection(view, cx, 1, "Keyboard", &[[0, 3, 0, 3]]).await;

    key(cx, "cmd-\\");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 2);
    let split = run_test(view, cx, SELECTIONS, json!([])).await;
    let right = &split["views"][1]["editor"];
    assert_eq!(split["views"][0]["editor"], *left);
    assert_ne!(right, left);
    split_state(view, cx, json!(["select", 1, 1, 2, 1, 5])).await;
    let background = expect_selection(view, cx, 1, "Command", &[[1, 2, 1, 5]]).await;
    assert_eq!(background["focused"], 2);
    assert_eq!(background["views"][0]["editor"], *left);
    key(cx, "right");
    let keyboard = expect_selection(view, cx, 2, "Keyboard", &[[0, 4, 0, 4]]).await;
    assert_eq!(keyboard["views"][1]["editor"], *right);
    assert_eq!(keyboard["views"][0], background["views"][0]);
    let (x, y) = point(cx, 1, 8);
    click(cx, x, y);
    let focused = expect_selection(view, cx, 1, "Mouse", &[[1, 8, 1, 8]]).await;
    assert_eq!(focused["focused"], 1);
    assert_eq!(focused["views"][0]["editor"], *left);
    assert_eq!(focused["views"][1], keyboard["views"][1]);
    draw(cx, "selection-source-split");
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 1);

    let provider = run_test(view, cx, SELECTIONS, json!(["virtual"])).await;
    assert_eq!(
        provider["views"][0]["scheme"], "layout-viewport",
        "{provider}"
    );
    let (x, y) = point(cx, 0, 2);
    click(cx, x, y);
    expect_selection(view, cx, 1, "Mouse", &[[0, 2, 0, 2]]).await;
    key(cx, "right");
    expect_selection(view, cx, 1, "Keyboard", &[[0, 3, 0, 3]]).await;
    split_state(view, cx, json!(["select", 1, 2, 4, 2, 7])).await;
    let selected = expect_selection(view, cx, 1, "Command", &[[2, 4, 2, 7]]).await;
    assert_eq!(
        selected["views"][0]["editor"],
        provider["views"][0]["editor"]
    );
    println!(
        "Verified mouse, keyboard and command selection events in local, split and virtual text editors."
    );
}

const VIEWPORTS: &str = "test.layoutVisibleRanges";

async fn motion(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    commands: Value,
) -> Vec<Vec<[usize; 4]>> {
    let report = run_test(view, cx, "test.layoutMotion", commands).await;
    assert!(report.get("error").is_none(), "{report}");
    let steps: Vec<Vec<[usize; 4]>> = serde_json::from_value(report["steps"].clone()).unwrap();
    view.read_with(cx, |a, cx| {
        assert_eq!(report["focused"], a.groups.focused() + 1);
        let editor = group_editor(a, a.groups.focused()).read(cx);
        let (first, rest) = document::selections(editor);
        let native = std::iter::once(first)
            .chain(rest)
            .map(|(from, to)| [from.line, from.character, to.line, to.character])
            .collect::<Vec<_>>();
        assert_eq!(steps.last(), Some(&native), "{report}");
        assert!(!a.tabs[a.active].dirty());
    });
    steps
}

async fn check_motion(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    expected: &[(Value, [usize; 4])],
) {
    let commands = Value::Array(expected.iter().map(|(id, _)| id.clone()).collect());
    let steps = motion(view, cx, commands).await;
    assert_eq!(steps.len(), expected.len());
    for (actual, (command, target)) in steps.iter().zip(expected) {
        assert_eq!(actual.as_slice(), &[*target], "immediately after {command}");
    }
}

async fn word_motion(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    key: &impl Fn(&mut AsyncApp, &'static str),
) {
    if cfg!(target_os = "macos") {
        split_state(view, cx, json!(["select", 1, 22, 19, 22, 19])).await;
        run_test(view, cx, SELECTIONS, json!([])).await;
        for (shortcut, anchor, head) in [
            ("alt-left", 14, 14),
            ("alt-shift-right", 14, 24),
            ("ctrl-alt-left", 20, 20),
            ("ctrl-alt-right", 24, 24),
        ] {
            key(cx, shortcut);
            expect_selection(view, cx, 1, "Keyboard", &[[22, anchor, 22, head]]).await;
        }
    }

    // In "foo.bar ++ baz" a single dot is a stop for WordStart but
    // WordLeft can skip it. Accessibility skips both punctuation runs.
    split_state(view, cx, json!(["select", 1, 20, 0, 20, 0])).await;
    let word = |anchor, head| [20, anchor, 20, head];
    check_motion(
        view,
        cx,
        &[
            (json!("cursorWordRight"), word(3, 3)),
            (json!("cursorWordRightSelect"), word(3, 7)),
            (json!("cursorWordLeft"), word(4, 4)),
            (json!("cursorWordLeftSelect"), word(4, 0)),
            (json!("cursorWordStartRight"), word(3, 3)),
            (json!("cursorWordStartRightSelect"), word(3, 4)),
            (json!("cursorWordStartLeft"), word(3, 3)),
            (json!("cursorWordStartLeftSelect"), word(3, 0)),
            (json!("cursorWordEndRight"), word(3, 3)),
            (json!("cursorWordEndRightSelect"), word(3, 7)),
            (json!("cursorWordEndLeft"), word(4, 4)),
            (json!("cursorWordEndLeftSelect"), word(4, 3)),
            (json!("cursorWordAccessibilityRight"), word(4, 4)),
            (json!("cursorWordAccessibilityRightSelect"), word(4, 11)),
            (json!("cursorWordAccessibilityLeft"), word(4, 4)),
            (json!("cursorWordAccessibilityLeftSelect"), word(4, 0)),
        ],
    )
    .await;

    // An explicitly empty language override keeps foo.bar together.
    let previous = view.update(cx, |app, _| {
        let language = app.tabs[app.active].doc().unwrap().language();
        let settings = json!({format!("[{language}]"): {"editor.wordSeparators": ""}});
        std::mem::replace(&mut app.settings.workspace, settings)
    });
    check_motion(
        view,
        cx,
        &[
            (json!("cursorLineStart"), word(0, 0)),
            (json!("cursorWordRight"), word(7, 7)),
            (json!("cursorWordAccessibilityLeft"), word(4, 4)),
        ],
    )
    .await;
    run_test(view, cx, SELECTIONS, json!([])).await;
    key(
        cx,
        if cfg!(target_os = "macos") {
            "alt-left"
        } else {
            "ctrl-left"
        },
    );
    expect_selection(view, cx, 1, "Keyboard", &[word(0, 0)]).await;
    view.update(cx, |app, _| app.settings.workspace = previous);

    // Multiple carets stop at the dot on the same leftward movement.
    split_state(view, cx, json!(["select", 1, 20, 4, 20, 4])).await;
    let multi = motion(
        view,
        cx,
        json!([
            "editor.action.insertCursorBelow",
            "cursorWordLeftSelect",
            "cursorWordRight",
            "removeSecondaryCursors"
        ]),
    )
    .await;
    assert_eq!(multi[1], [[21, 4, 21, 3], word(4, 3)]);
    assert_eq!(multi[2], [[21, 7, 21, 7], word(7, 7)]);

    split_state(view, cx, json!(["select", 1, 22, 0, 22, 0])).await;
    let part = |anchor, head| [22, anchor, 22, head];
    check_motion(
        view,
        cx,
        &[
            (json!("cursorWordPartRight"), part(4, 4)),
            (json!("cursorWordPartRightSelect"), part(4, 11)),
            (json!("cursorWordPartLeft"), part(4, 4)),
            (json!("cursorWordPartLeftSelect"), part(4, 0)),
            (json!("cursorLineEnd"), part(24, 24)),
            (json!("cursorWordPartStartLeft"), part(20, 20)),
            (json!("cursorWordPartStartLeftSelect"), part(20, 14)),
            (json!("cursorWordPartRight"), part(19, 19)),
        ],
    )
    .await;
}

pub(super) async fn cursor_motion(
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
    let at = |line, column| [line, column, line, column];
    let to = |direction: &str| json!(["cursorMove", {"to": direction}]);

    // A contributed shortcut must retain its arguments and keyboard origin.
    run_test(view, cx, SELECTIONS, json!([])).await;
    draw(cx, "");
    key(cx, "ctrl-shift-9");
    expect_selection(view, cx, 1, "Keyboard", &[[0, 0, 3, 0]]).await;
    word_motion(view, cx, &key).await;
    check_motion(view, cx, &[(json!("cursorTop"), at(0, 0))]).await;

    // The first line has both a combining sequence and a surrogate pair.
    // Each selection is captured by the extension as executeCommand resolves.
    check_motion(
        view,
        cx,
        &[
            (json!("cursorLeft"), at(0, 0)),
            (json!("cursorRight"), at(0, 1)),
            (json!("cursorRight"), at(0, 3)),
            (json!("cursorRightSelect"), [0, 3, 0, 5]),
            (json!("cursorRight"), at(0, 5)),
            (json!("cursorLeftSelect"), [0, 5, 0, 3]),
            (json!("cursorLeft"), at(0, 3)),
            (json!("cursorLeft"), at(0, 1)),
            (to("unknown"), at(0, 1)),
            (json!("cursorTop"), at(0, 0)),
            (json!("cursorRightSelect"), [0, 0, 0, 1]),
            (
                json!(["cursorMove", {"to":"up","by":"foldedLine"}]),
                [0, 0, 0, 1],
            ),
        ],
    )
    .await;
    // Reset the preferred column with a click on the very same offset.
    split_state(view, cx, json!(["select", 1, 1, 8, 1, 8])).await;
    check_motion(view, cx, &[(json!("cursorDown"), at(2, 1))]).await;
    draw(cx, "");
    let point = view.read_with(cx, |app, cx| {
        let state = group_editor(app, 0).read(cx);
        state
            .range_to_bounds(&state.selected_range())
            .unwrap()
            .center()
    });
    click(cx, point.x.into(), point.y.into());
    check_motion(view, cx, &[(json!("cursorDown"), at(3, 1))]).await;
    split_state(view, cx, json!(["select", 1, 1, 8, 1, 8])).await;
    check_motion(
        view,
        cx,
        &[
            (json!("cursorDown"), at(2, 1)),
            (json!("cursorDown"), at(3, 8)),
            (json!("cursorUpSelect"), [3, 8, 2, 1]),
            (json!("cursorUpSelect"), [3, 8, 1, 8]),
            (json!("cursorDownSelect"), [3, 8, 2, 1]),
            (json!("cursorDownSelect"), at(3, 8)),
            (json!("cursorUp"), at(2, 1)),
            (json!("cursorLineStart"), at(2, 0)),
            (json!(["cursorEnd", {"sticky": true}]), at(2, 1)),
            (json!("cursorDown"), at(3, 16)),
            (json!("cursorUp"), at(2, 1)),
            (json!("cursorUp"), at(1, 12)),
        ],
    )
    .await;
    check_motion(
        view,
        cx,
        &[
            (json!("cursorHome"), at(1, 2)),
            (json!("cursorHomeSelect"), [1, 2, 1, 0]),
            (json!("cursorLineEndSelect"), [1, 2, 1, 12]),
            (json!("cursorLineStart"), at(1, 0)),
            (json!("cursorEndSelect"), [1, 0, 1, 12]),
            (json!("cursorLineStartSelect"), at(1, 0)),
            (json!("cursorLineEnd"), at(1, 12)),
            (to("wrappedLineLastNonWhitespaceCharacter"), at(1, 10)),
            (to("wrappedLineFirstNonWhitespaceCharacter"), at(1, 2)),
            (json!("cursorBottomSelect"), [1, 2, 100, 3]),
            (json!("cursorTop"), at(0, 0)),
            (json!("cursorBottom"), at(100, 3)),
            (json!("cursorTopSelect"), [100, 3, 0, 0]),
            (json!("cursorTop"), at(0, 0)),
        ],
    )
    .await;
    split_state(view, cx, json!(["select", 1, 99, 8, 99, 8])).await;
    check_motion(
        view,
        cx,
        &[
            (json!("cursorDown"), at(100, 3)),
            (json!("cursorDown"), at(100, 3)),
            (json!("cursorUp"), at(99, 3)),
            (json!("cursorTop"), at(0, 0)),
            (json!(["cursorPageDown", {"pageSize":12}]), at(12, 0)),
            (
                json!(["cursorPageDownSelect", {"pageSize":4}]),
                [12, 0, 16, 0],
            ),
            (json!(["cursorPageUpSelect", {"pageSize":4}]), at(12, 0)),
            (json!(["cursorPageUp", {"pageSize":3}]), at(9, 0)),
            (to("nextBlankLine"), at(10, 0)),
            (to("prevBlankLine"), at(5, 0)),
            (
                json!(["cursorMove", {"to":"nextBlankLine","select":true}]),
                [5, 0, 10, 0],
            ),
            (json!("cursorLeft"), at(5, 0)),
            (json!(["cursorMove", {"to":"down","by":"line"}]), at(6, 0)),
        ],
    )
    .await;

    command(cx, "editor.fold");
    wait_until!(view, cx, |a: &Workbench, cx: &App| group_editor(a, 0)
        .read(cx)
        .display_map()
        .is_folded_at(6));
    draw(cx, "cursor-motion-fold");
    check_motion(
        view,
        cx,
        &[
            (
                json!(["cursorMove", {"to":"down","by":"foldedLine"}]),
                at(9, 0),
            ),
            (
                json!(["cursorMove", {"to":"up","by":"foldedLine"}]),
                at(6, 0),
            ),
            (json!("cursorDown"), at(9, 0)),
            (json!("cursorUp"), at(6, 0)),
        ],
    )
    .await;
    command(cx, "editor.unfold");
    draw(cx, "");
    run_test(view, cx, VIEWPORTS, json!([1, 38, true])).await;
    let viewport = read_viewports(view, cx, &draw, "cursor-motion-viewport").await;
    let last = viewport["views"][0]["ranges"][0][2].as_u64().unwrap() as usize;
    let edges = motion(
        view,
        cx,
        json!([
            ["cursorMove", {"to":"viewPortTop","value":3}],
            ["cursorMove", {"to":"viewPortBottom","value":2}],
        ]),
    )
    .await;
    assert_eq!(edges[0], [at(40, 2)]);
    // visibleRanges can include one partially displayed row at the bottom.
    let bottom = edges[1][0][0];
    assert!((last - 2..last).contains(&bottom), "{viewport} {edges:?}");
    assert_eq!(edges[1], [at(bottom, 2)]);

    split_state(view, cx, json!(["select", 1, 12, 4, 12, 4])).await;
    let multi = motion(
        view,
        cx,
        json!([
            "editor.action.insertCursorBelow",
            "cursorRightSelect",
            "cursorLeft",
            "removeSecondaryCursors"
        ]),
    )
    .await;
    assert_eq!(multi[0], [at(13, 4), at(12, 4)]);
    assert_eq!(multi[1], [[13, 4, 13, 5], [12, 4, 12, 5]]);
    assert_eq!(multi[2], multi[0]);
    // The oldest one stays.
    assert_eq!(multi[3], [at(12, 4)]);
    split_state(view, cx, json!(["select", 1, 13, 4, 13, 4])).await;
    key(cx, "cmd-\\");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 2);
    draw(cx, "");
    check_motion(
        view,
        cx,
        &[
            (
                json!(["cursorMove", {"to":"right","by":"character","value":3,"select":true}]),
                [13, 4, 13, 7],
            ),
            (json!("cursorLineStart"), at(13, 0)),
            (json!("cursorLeft"), at(12, 10)),
            (json!("cursorRight"), at(13, 0)),
        ],
    )
    .await;
    let split = split_state(view, cx, json!([])).await;
    assert_eq!(split["active"], 2);
    assert_eq!(split["views"][0]["cursor"], json!([13, 4]));
    assert_eq!(split["views"][1]["cursor"], json!([13, 0]));
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 1);

    let opened = run_test(view, cx, VIEWPORTS, json!(["mixed"])).await;
    assert_eq!(opened["focused"], 1, "{opened}");
    view.read_with(cx, |a, _| {
        assert!(matches!(&a.tabs[a.active], Tab::Virtual(doc) if !doc.writable))
    });
    if view.read_with(cx, |a, _| a.active_wraps()) == Some(false) {
        command(cx, "wrap");
    }
    draw(cx, "");
    draw(cx, "cursor-motion-wrap");
    let wrapped = motion(
        view,
        cx,
        json!([
            "cursorDown", "cursorUp", ["cursorMove", {"to":"down","by":"wrappedLine"}],
            "cursorLineStart", ["cursorMove", {"to":"wrappedLineEnd"}], "cursorLineEnd",
            "cursorTop", "cursorDown", ["cursorMove", {"to":"down","by":"line"}],
        ]),
    )
    .await;
    let next = wrapped[0][0][1];
    assert!((1..30000).contains(&next), "{wrapped:?}");
    assert_eq!(wrapped[0], [at(0, next)]);
    assert_eq!(wrapped[1], [at(0, 0)]);
    assert_eq!(wrapped[2], wrapped[0]);
    assert_eq!(wrapped[3], [at(0, 0)]);
    assert!((1..30000).contains(&wrapped[4][0][1]), "{wrapped:?}");
    assert_eq!(wrapped[5], [at(0, 30000)]);
    assert_eq!(wrapped[6], [at(0, 0)]);
    assert_eq!(wrapped[7], wrapped[0]);
    assert_eq!(wrapped[8], [at(1, 10)]);
    check_motion(
        view,
        cx,
        &[
            (json!("cursorWordLeftSelect"), [1, 10, 1, 8]),
            (json!("cursorWordLeft"), at(1, 4)),
            (json!("cursorWordRight"), at(1, 7)),
            (json!("cursorWordRightSelect"), [1, 7, 1, 10]),
        ],
    )
    .await;
    println!(
        "Verified immediate extension cursor motion, word and subword selection, graphemes, sticky columns, pages, folds, viewport, split and wrapped provider editors."
    );
}

async fn read_viewports(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
    snapshot: &str,
) -> Value {
    // Apply queued scrolling, then read the newly shaped frame.
    draw(cx, "");
    draw(cx, snapshot);
    let state = run_test(view, cx, VIEWPORTS, json!([])).await;
    assert!(state.get("error").is_none(), "{state}");
    for editor in state["views"].as_array().unwrap() {
        let events = &editor["events"];
        if events["count"] != 0 {
            assert_eq!(events["last"], editor["ranges"], "{state}");
            assert_eq!(events["stale"], false, "{state}");
            assert_eq!(events["duplicate"], false, "{state}");
        }
    }
    state
}

pub(super) async fn visible_ranges(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let initial = read_viewports(view, cx, &draw, "visible-ranges").await;
    let first = &initial["views"][0];
    let end = first["ranges"][0][2].as_u64().unwrap();
    let height = view.read_with(cx, |a, cx| {
        let editor = group_editor(a, 0).read(cx);
        f32::from(editor.input_bounds().size.height) / f32::from(editor.line_height().unwrap())
    });
    // "view 😀" ends at UTF-16 offset 7, byte offset 9, character count 6.
    assert_eq!(first["ranges"], json!([[0, 0, end, 7]]), "{initial}");
    assert!(
        (end as f32 + 1. - height).abs() <= 1.,
        "{height} rows, {initial}"
    );

    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    command(cx, "editor.fold");
    wait_until!(view, cx, |a: &Workbench, cx: &App| group_editor(a, 0)
        .read(cx)
        .display_map()
        .is_folded_at(0));
    let folded = read_viewports(view, cx, &draw, "visible-ranges-folded").await;
    let ranges = &folded["views"][0]["ranges"];
    assert_eq!(
        *ranges,
        json!([[0, 0, 0, 7], [5, 0, end + 4, 7]]),
        "{folded}"
    );
    assert_eq!(folded["views"][0]["events"]["last"], *ranges);
    command(cx, "editor.unfold");
    let restored = read_viewports(view, cx, &draw, "").await;
    assert_eq!(restored["views"][0]["ranges"], first["ranges"]);

    key(cx, "cmd-\\");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 2);
    draw(cx, "");
    split_state(view, cx, json!(["select", 2, 2, 1, 2, 3])).await;
    let split = read_viewports(view, cx, &draw, "").await;
    let left = &split["views"][0];
    let right = &split["views"][1];
    assert_eq!(left["editor"], first["editor"]);
    assert_ne!(left["editor"], right["editor"]);
    assert_eq!(left["document"], right["document"]);
    assert_eq!(left["ranges"], first["ranges"]);
    assert_eq!(right["ranges"], first["ranges"]);
    assert_eq!(left["cursor"], json!([0, 0]));
    assert_eq!(right["cursor"], json!([2, 3]));

    // Reveal without assigning the selection or activating the other editor.
    let reveal = run_test(view, cx, VIEWPORTS, json!([1, 95])).await;
    assert!(reveal.get("error").is_none(), "{reveal}");
    let scrolled = read_viewports(view, cx, &draw, "visible-ranges-split").await;
    let moved = &scrolled["views"][0];
    assert_eq!(scrolled["focused"], 2);
    assert_eq!(scrolled["views"][1], *right);
    assert_eq!(moved["editor"], left["editor"]);
    assert_eq!(moved["cursor"], left["cursor"]);
    let start = moved["ranges"][0][0].as_u64().unwrap();
    let last = moved["ranges"][0][2].as_u64().unwrap();
    assert!(
        start > end && start < 95 && last > 95 && last < 149,
        "{scrolled}"
    );
    assert_eq!(moved["ranges"], json!([[start, 0, last, 7]]));
    assert_eq!(moved["events"]["last"], moved["ranges"]);
    assert_eq!(read_viewports(view, cx, &draw, "").await, scrolled);

    command(cx, "workbench.action.toggleMaximizeEditorGroup");
    let maximized = read_viewports(view, cx, &draw, "").await;
    assert_eq!(maximized["views"][0]["ranges"], json!([]));
    command(cx, "workbench.action.toggleMaximizeEditorGroup");
    let restored = read_viewports(view, cx, &draw, "").await;
    assert_eq!(restored["views"][0]["ranges"], moved["ranges"]);

    split_state(view, cx, json!(["close", 1])).await;
    let remaining = read_viewports(view, cx, &draw, "").await;
    assert_eq!(remaining["views"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["views"][0]["editor"], right["editor"]);
    assert_eq!(remaining["views"][0]["ranges"], right["ranges"]);
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs.is_empty());
    let closed = read_viewports(view, cx, &draw, "").await;
    assert_eq!(closed["views"], json!([]));

    // A single virtual line is much taller than the window when wrapped.
    let provider = run_test(view, cx, VIEWPORTS, json!(["provider"])).await;
    assert_eq!(provider["focused"], 1, "{provider}");
    if view.read_with(cx, |app, _| app.active_wraps()) == Some(false) {
        command(cx, "wrap");
    }
    let wrapped = read_viewports(view, cx, &draw, "visible-ranges-wrapped").await;
    let last = wrapped["views"][0]["ranges"][0][3].as_u64().unwrap();
    assert!(last > 0 && last < 30000 && last % 5 != 3, "{wrapped}");
    assert_eq!(wrapped["views"][0]["ranges"], json!([[0, 0, 0, last]]));
    command(cx, "wrap");
    let unwrapped = read_viewports(view, cx, &draw, "").await;
    assert_eq!(
        unwrapped["views"][0]["ranges"],
        json!([[0, 0, 0, 30000]]),
        "{unwrapped}"
    );
    println!(
        "Verified editor visible ranges, folded rows, UTF-16 endpoints, independent split scrolling and viewport change events."
    );
}

/// A comparison has two columns when it has more than 900 pixels.
fn hide_sidebar(view: &Entity<Workbench>, cx: &mut AsyncApp) {
    view.update(cx, |app, cx| {
        app.sidebar_visible = false;
        cx.notify();
    });
}

pub(super) async fn diff_viewport(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    hide_sidebar(view, cx);
    let normal = read_viewports(view, cx, &draw, "").await;
    let opened = run_test(view, cx, "test.layoutDiff", json!([])).await;
    assert_eq!(opened["uri"], "layout-viewport:/after.txt", "{opened}");
    assert_eq!(opened["lines"], 200);
    let range = |state: &Value| {
        let editor = state["views"].as_array().unwrap().last().unwrap();
        assert_eq!(editor["editor"], opened["editor"], "{state}");
        assert_eq!(editor["document"], opened["document"]);
        let ranges = &editor["ranges"];
        let start = ranges[0][0].as_u64().unwrap();
        let end = ranges[0][2].as_u64().unwrap();
        // Each modified line ("row 000 😀") ends at UTF-16 column 10.
        assert_eq!(*ranges, json!([[start, 0, end, 10]]), "{state}");
        (start, end)
    };
    let wide = read_viewports(view, cx, &draw, "diff-viewport-wide").await;
    assert_eq!(wide["views"].as_array().unwrap().len(), 1);
    let (start, wide_end) = range(&wide);
    assert_eq!(start, 0);
    assert!((11..50).contains(&wide_end), "{wide}");

    // A centered reveal must compensate for both the initial replacement
    // and a 45-row deletion before modified line 60.
    run_test(view, cx, VIEWPORTS, json!([1, 146])).await;
    let centered = read_viewports(view, cx, &draw, "diff-viewport-center").await;
    let (start, end) = range(&centered);
    assert!(
        start < 146 && end > 146 && (start + end).abs_diff(292) <= 1,
        "{centered}"
    );
    let editor = &centered["views"][0];
    assert_eq!(editor["events"]["last"], editor["ranges"]);
    assert_eq!(editor["cursor"], wide["views"][0]["cursor"]);
    assert_eq!(read_viewports(view, cx, &draw, "").await, centered);

    run_test(view, cx, VIEWPORTS, json!([1, 57, true])).await;
    let deleted = read_viewports(view, cx, &draw, "diff-viewport-deletions").await;
    assert_eq!(range(&deleted), (57, 59), "{deleted}");
    run_test(view, cx, VIEWPORTS, json!([1, 60, true])).await;
    let after = read_viewports(view, cx, &draw, "").await;
    // With the 15 original rows aligned against 6 modified rows, the top
    // viewport contained 9 fillers. The unchanged region has none.
    assert_eq!(range(&after), (60, 60 + wide_end + 9), "{after}");

    run_test(view, cx, VIEWPORTS, json!([1, 0, true])).await;
    let top = read_viewports(view, cx, &draw, "").await;
    assert_eq!(range(&top), (0, wide_end));
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd("workbench.action.moveEditorToRightGroup"), w, cx);
        })
        .unwrap();
    // The narrow unified list puts all 15 original rows before the
    // insertions, leaving six fewer modified lines than the split layout.
    let narrow = read_viewports(view, cx, &draw, "diff-viewport-unified").await;
    assert_eq!(narrow["focused"], 2, "{narrow}");
    assert_eq!(range(&narrow), (0, wide_end - 6), "{narrow}");
    let notes = &narrow["views"][0];
    assert_eq!(notes["document"], normal["views"][0]["document"]);
    assert_eq!(notes["ranges"], normal["views"][0]["ranges"]);
    run_test(view, cx, VIEWPORTS, json!([2, 5, true])).await;
    let inserted = read_viewports(view, cx, &draw, "diff-viewport-insertions").await;
    assert_eq!(range(&inserted), (5, 5 + wide_end + 9), "{inserted}");
    assert_eq!(inserted["views"][0], *notes);
    assert_eq!(
        inserted["views"][1]["events"]["last"],
        inserted["views"][1]["ranges"]
    );
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs.len() == 1
        && a.diff_uri().is_none());
    let remaining = read_viewports(view, cx, &draw, "").await;
    assert_eq!(remaining["views"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["views"][0]["editor"], notes["editor"]);
    println!(
        "Verified split and unified diff viewports, UTF-16 endpoints, deletion gaps, centered and top reveals and neighboring file isolation."
    );
}

pub(super) async fn diff_document(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    const INSPECT: &str = "test.layoutDiffDocument";
    const FRESH: &str = "fresh disk contents 😀\nsecond line";
    // Only this disposable smoke workspace is written. Neither side of the
    // comparison has been opened as an ordinary editor when vscode.diff runs.
    let file = root.join("local-diff.txt");
    let snapshot = (0..200)
        .map(|line| {
            if line == 146 {
                "snapshot 146 😀".to_string()
            } else {
                format!("row {line:03} 😀")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let encoded = format!("\u{feff}{snapshot}")
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    fs::write(&file, encoded).unwrap();
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let check_snapshot = |state: &Value| {
        assert_eq!(
            state["groups"],
            json!([["notes.txt", "Local comparison"]]),
            "{state}"
        );
        assert_eq!(state["documents"], 1);
        assert_eq!(state["dirty"], false);
        assert_eq!(state["encoding"], "utf16le");
        assert_eq!(state["lines"], 200);
        assert_eq!(state["length"], snapshot.encode_utf16().count());
        assert_eq!(state["first"], "row 000 😀");
        assert_eq!(state["sample"], "snapshot 146 😀");
    };
    hide_sidebar(view, cx);
    // Then the comparison has no editor and keeps its texts.
    view.update(cx, |app, _| app.read_comparisons_only(true));
    let opened = run_test(view, cx, INSPECT, json!(["open"])).await;
    check_snapshot(&opened);
    let diff_id = view.read_with(cx, |a, _| {
        assert!(a.diff_uri().is_some() && a.index(&file).is_none());
        a.tabs[a.active].tab_id()
    });
    let top = read_viewports(view, cx, &draw, "").await;
    assert_eq!(top["views"][0]["editor"], opened["editor"]);
    assert_eq!(top["views"][0]["ranges"][0][0], 0);
    run_test(view, cx, VIEWPORTS, json!([1, 130, true])).await;
    let revealed = read_viewports(view, cx, &draw, "diff-document").await;
    let editor = &revealed["views"][0];
    let end = editor["ranges"][0][2].as_u64().unwrap();
    assert!((147..180).contains(&end), "{revealed}");
    assert_eq!(editor["ranges"], json!([[130, 0, end, 10]]));
    assert_eq!(editor["events"]["last"], editor["ranges"]);

    // The cached comparison is immutable. Showing the document explicitly
    // opens an ordinary editor from the newer disk content.
    fs::write(&file, FRESH).unwrap();
    let cached = run_test(view, cx, INSPECT, json!(["cached"])).await;
    check_snapshot(&cached);
    view.read_with(cx, |a, _| assert!(a.index(&file).is_none()));
    let shown = run_test(view, cx, INSPECT, json!(["show"])).await;
    assert_eq!(
        shown["groups"],
        json!([["notes.txt", "Local comparison", "local-diff.txt"]]),
        "{shown}"
    );
    assert_eq!(shown["documents"], 1);
    assert_eq!(shown["first"], "fresh disk contents 😀");
    assert_eq!(shown["sample"], "second line");
    assert_eq!(shown["encoding"], "utf8");
    assert_eq!(shown["lines"], 2);
    assert_eq!(shown["length"], FRESH.encode_utf16().count());
    view.read_with(cx, |a, _| {
        assert_eq!(a.active_path(), Some(file.as_path()));
        assert_eq!(a.tabs[a.active].doc().unwrap().text.as_ref(), FRESH);
    });
    draw(cx, "diff-document-editable");
    key(cx, "q");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[a.active].dirty());
    let edited = run_test(view, cx, INSPECT, json!([])).await;
    assert_eq!(edited["dirty"], true, "{edited}");
    assert_eq!(edited["length"], FRESH.encode_utf16().count() + 1);
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| !a.tabs[a.active].dirty());
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.diff_uri().is_some()
        && a.tabs[a.active].tab_id() == diff_id
        && a.index(&file).is_none());
    let restored = run_test(view, cx, INSPECT, json!(["cached"])).await;
    check_snapshot(&restored);
    run_test(view, cx, VIEWPORTS, json!([1, 86, true])).await;
    let again = read_viewports(view, cx, &draw, "diff-document-restored").await;
    assert_eq!(again["views"][0]["editor"], restored["editor"]);
    assert_eq!(again["views"][0]["ranges"], json!([[86, 0, end - 44, 10]]));
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs.len() == 1);
    let closed = run_test(view, cx, INSPECT, json!(["closed"])).await;
    assert_eq!(closed["documents"], 0, "{closed}");
    assert_eq!(fs::read_to_string(file).unwrap(), FRESH);
    println!(
        "Verified local comparison snapshots, viewport reveals, fresh editable tabs, undo, snapshot restoration and release."
    );
}

pub(super) async fn split_editor(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let original = view.read_with(cx, |a, _| a.tabs[a.active].doc().unwrap().text.clone());
    let before = split_state(view, cx, json!([])).await;
    let document = &before["views"][0]["document"];
    key(cx, "cmd-\\");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 2
        && a.groups.focused() == 1
        && a.tabs.len() == 2);
    draw(cx, "split-views");
    view.read_with(cx, |a, _| {
        assert_ne!(
            group_editor(a, 0).entity_id(),
            group_editor(a, 1).entity_id()
        );
        assert!(a.tabs.iter().all(|tab| tab.title() == "notes.txt"));
    });
    let split = split_state(view, cx, json!([])).await;
    let views = &split["views"];
    assert_eq!(split["active"], 2);
    assert_eq!(views[0]["document"], *document);
    assert_eq!(views[0]["editor"], before["views"][0]["editor"]);
    assert_ne!(views[0]["editor"], views[1]["editor"]);
    let check_views = |state: &Value, active: usize| {
        assert_eq!(state["active"], active, "{state}");
        for i in 0..2 {
            assert_eq!(state["views"][i]["editor"], views[i]["editor"]);
            assert_eq!(state["views"][i]["document"], *document);
        }
    };

    // Paint different ranges with one shared decoration type. Keep the
    // original tab ID for a clear after the underlying editor entities swap.
    const MARK: &str = "smoke.split";
    let marks = |a: &Workbench, _: &App| {
        [0, 1].map(|group| a.decorations.ranges(group_editor(a, group), MARK))
    };
    let (path, right_tab) = view.update(cx, |a, cx| {
        let doc = a.tabs[a.active].doc().unwrap();
        let path = doc.path.clone().unwrap();
        let version = doc.version;
        let tabs = [0, 1].map(|group| a.tabs[a.groups.selected(group).unwrap()].tab_id());
        a.decorate(
            serde_json::from_value(json!({
                "kind": "register", "key": MARK, "whole": false,
                "dark": {"background": "#3794ff40"}, "light": {"background": "#3794ff40"}
            }))
            .unwrap(),
            cx,
        );
        for (id, range) in tabs.iter().zip([[0, 0, 0, 5], [0, 6, 0, 8]]) {
            a.decorate(
                decorations::Update::Set {
                    tab_id: Some(id.clone()),
                    key: MARK.into(),
                    path: path.clone(),
                    version,
                    size: None,
                    ranges: vec![range],
                    own: vec![],
                    looks: vec![],
                    hovers: vec![],
                    said: vec![],
                },
                cx,
            );
        }
        (path, tabs[1].clone())
    });
    // The right-hand mark covers the emoji, two UTF-16 units and four bytes.
    let painted = [0..5, 6..10].map(|range| vec![range]);
    assert_eq!(view.read_with(cx, marks), painted);

    // Select and reveal a distant row in the inactive editor. Use its own
    // shaped coordinates to click, exercising the normal pointer focus path.
    let selected = split_state(view, cx, json!(["select", 1, 80, 1, 80, 4])).await;
    check_views(&selected, 2);
    draw(cx, ""); // GPUI applies deferred scrolling during layout.
    wait_until!(view, cx, |a: &Workbench, cx: &App| group_editor(a, 0)
        .read(cx)
        .scroll_y_f64()
        < -300.);
    draw(cx, "split-scroll");
    let point = view.read_with(cx, |a, cx| {
        let left = group_editor(a, 0).read(cx);
        let right = group_editor(a, 1).read(cx);
        assert!(right.scroll_y_f64().abs() < 1.);
        assert_eq!(right.cursor_position().line, 0);
        assert_eq!(left.cursor_position().line, 80);
        let offset = Pos {
            line: 75,
            character: 3,
        }
        .byte(left.text());
        left.range_to_bounds(&(offset..offset)).unwrap().center()
    });
    click(cx, f32::from(point.x), f32::from(point.y));
    wait_until!(view, cx, |a: &Workbench, cx: &App| a.groups.focused() == 0
        && group_editor(a, 0).read(cx).cursor_position().line == 75);
    let clicked = split_state(view, cx, json!([])).await;
    check_views(&clicked, 1);
    assert_eq!(clicked["views"][0]["cursor"][0], 75);
    assert_eq!(clicked["views"][1]["cursor"], views[1]["cursor"]);
    assert_eq!(view.read_with(cx, marks), painted);
    view.update(cx, |a, cx| {
        a.decorate(
            decorations::Update::Clear {
                path,
                tab_id: Some(right_tab),
            },
            cx,
        );
    });
    let left_only = [painted[0].clone(), vec![]];
    assert_eq!(view.read_with(cx, marks), left_only);
    key(cx, "q");
    wait_until!(view, cx, |a: &Workbench, cx: &App| {
        let left = group_editor(a, 0).read(cx).value();
        left != original && group_editor(a, 1).read(cx).value() == left
    });
    key(cx, "cmd-2");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.focused() == 1);
    let typed = split_state(view, cx, json!([])).await;
    check_views(&typed, 2);
    assert_eq!(typed["views"][0]["dirty"], true);
    assert_eq!(typed["views"][1]["dirty"], true);
    assert_eq!(view.read_with(cx, marks), left_only);
    view.update(cx, |a, cx| {
        a.decorate(decorations::Update::Dispose { key: MARK.into() }, cx);
        assert!(marks(a, cx).iter().all(Vec::is_empty));
    });
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, cx: &App| (0..2)
        .all(|group| group_editor(a, group).read(cx).value() == original));

    // Replace the emoji through the background TextEditor. Close the other
    // dirty view, then undo from the survivor without a save prompt.
    let selected = split_state(view, cx, json!(["select", 1, 0, 6, 0, 8])).await;
    check_views(&selected, 2);
    wait_until!(view, cx, |a: &Workbench, cx: &App| group_editor(a, 0)
        .read(cx)
        .selected_range()
        == (6..10));
    let edited = split_state(view, cx, json!(["edit", 1, "rust"])).await;
    check_views(&edited, 2);
    let changed = original.replacen('😀', "rust", 1);
    wait_until!(view, cx, |a: &Workbench, cx: &App| (0..2).all(
        |group| group_editor(a, group).read(cx).value().as_ref() == changed.as_str()
    ));
    assert!(
        edited["views"][1]["text"]
            .as_str()
            .unwrap()
            .starts_with("alpha rust beta")
    );
    let protected = split_state(view, cx, json!(["closeAll"])).await;
    check_views(&protected, 2);
    draw(cx, "split-edited");
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 1
        && a.tabs.len() == 1
        && a.tabs[0].dirty());
    let remaining = split_state(view, cx, json!([])).await;
    assert_eq!(remaining["views"][0]["editor"], views[0]["editor"]);
    assert_eq!(remaining["views"][0]["document"], *document);
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[0]
        .doc()
        .unwrap()
        .text
        == original
        && !a.tabs[0].dirty());

    // Revealing an existing file Beside with preserveFocus returns the
    // inactive editor. Explicitly requesting that column reuses the view.
    let shown = split_state(view, cx, json!(["show", -2, 2])).await;
    assert_eq!(shown["active"], 1);
    assert_eq!(shown["views"].as_array().unwrap().len(), 2);
    let reused = split_state(view, cx, json!(["show", 2, 2])).await;
    assert_eq!(reused["views"], shown["views"]);
    let closed = split_state(view, cx, json!(["close", 2])).await;
    assert_eq!(closed["views"].as_array().unwrap().len(), 1);

    let again = split_state(view, cx, json!(["workbench.action.splitEditorRight"])).await;
    assert_eq!(again["views"].as_array().unwrap().len(), 2);
    let third = split_state(view, cx, json!(["workbench.action.splitEditorLeft"])).await;
    assert_eq!(third["views"].as_array().unwrap().len(), 3);
    assert_eq!(third["active"], 2);
    view.downgrade()
        .update_in(cx, |a, w, cx| a.command(&Cmd("group.join"), w, cx))
        .unwrap();
    let merged = split_state(view, cx, json!([])).await;
    assert_eq!(merged["views"].as_array().unwrap().len(), 1);
    assert_eq!(merged["views"][0]["document"], *document);
    assert_eq!(merged["views"][0]["editor"], third["views"][1]["editor"]);
    view.read_with(cx, |a, _| {
        assert_eq!(a.groups.len(), 1);
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(a.tabs[0].doc().unwrap().text, original);
    });
    println!(
        "Verified shared text, independent cursors, scroll and decorations, pointer focus, extension edits, cross-pane undo, dirty close and merge."
    );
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
    command(cx, "new");
    command(cx, "workbench.action.moveEditorToRightGroup");
    let normal = width(cx, "sizing-normal");
    let half = view
        .downgrade()
        .update_in(cx, |a, w, _| a.panel_layout(w).editor[0] / 2.)
        .unwrap();
    // The second group has a one-pixel divider on its left.
    let border = 1.;
    let minimum = groups::Layout::Leaf.minimum()[0];
    let max = request(view, cx, json!([MAXIMIZE])).await;
    assert_eq!(max["groups"], json!([["notes.txt"], ["Untitled-1"]]));
    view.read_with(cx, |a, _| assert!(a.groups.maximized()));
    let wide = width(cx, "sizing-maximized");
    assert!(wide > normal + 400.);
    check(wide, normal + half + border);
    key(cx, "cmd-k");
    key(cx, "cmd-m");
    check(width(cx, ""), normal);
    let resized = request(view, cx, json!([WIDER])).await;
    assert_eq!(
        resized["layout"]["groups"][1]["size"],
        (half + 60.).round() as u32
    );
    check(width(cx, "sizing-wider"), normal + 60.);
    command(cx, MAXIMIZE);
    command(cx, "group.first");
    check(width(cx, ""), normal - 60. + border);
    command(cx, EXPAND);
    let expanded = width(cx, "sizing-expanded");
    check(expanded, normal + half - minimum + border);
    command(cx, "group.second");
    check(width(cx, ""), expanded - border);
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
    let primary = view.read_with(cx, |a, _| a.sidebar_width);
    command(cx, BIGGER);
    view.read_with(cx, |a, _| assert_eq!(a.sidebar_width, primary + 60.));
    command(cx, WIDER);
    view.read_with(cx, |a, _| assert_eq!(a.sidebar_width, primary));
    command(cx, "problems");
    let bottom = view.read_with(cx, |a, _| a.bottom_height);
    command(cx, TALLER);
    view.read_with(cx, |a, _| assert_eq!(a.bottom_height, bottom - 60.));
    command(cx, "secondary");
    draw(cx, "");
    let secondary = view.read_with(cx, |a, _| a.secondary.width);
    command(cx, SMALLER);
    view.read_with(cx, |a, _| assert_eq!(a.secondary.width, secondary - 60.));
    command(cx, "workbench.action.moveEditorToRightGroup");
    command(cx, MAXIMIZE_HIDE);
    draw(cx, "sizing-hide-bars");
    view.read_with(cx, |a, _| {
        assert!(
            a.groups.maximized() && !a.sidebar_visible && !a.secondary.visible && a.bottom_visible
        )
    });
    // Restore precedes all other title actions, including More Actions.
    let (x, y) = view
        .downgrade()
        .update_in(cx, |a, w, cx| {
            let panel = a.panel_layout(w);
            let width = panel.editor[0];
            let actions = a
                .editor_title_actions(width, a.binding_focus(w, cx), cx)
                .len();
            let after = actions + 1 + if a.menu_uri().is_none() { 2 } else { 0 };
            let right = panel.origin[0] + width;
            (
                right - 7. - 11.5 - 26. * after as f32,
                panel.origin[1] + 17.5,
            )
        })
        .unwrap();
    click(cx, x, y);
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
        json!({"focused":2,"editor":null,"groups":[["notes.txt"],[],[]]})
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
    assert_eq!(moved["groups"], json!([["notes.txt"], ["Untitled-1"]]));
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
    // Code - OSS 1.150 has no public TabGroups.move. Drive the native
    // receiver directly and check its snapshots via the real extension.
    let (file, draft) = view.read_with(cx, |a, _| (a.tabs[0].tab_id(), a.tabs[ix].tab_id()));
    let move_tab = |cx: &mut AsyncApp, id: &str, slot, column, preserve| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.move_tab(id, slot, column, preserve, w, cx))
            .unwrap()
    };
    assert!(!move_tab(cx, "closed", 0, 8, false));
    assert!(move_tab(cx, &file, -1, 0, false));
    let order = run_test(view, cx, "test.layoutFocus", json!([])).await;
    assert_eq!(order["groups"], json!([["Untitled-1", "notes.txt"]]));
    view.read_with(cx, |a, _| assert_eq!(a.active, ix));
    assert!(move_tab(cx, &draft, 99, -2, true));
    let side = run_test(view, cx, "test.layoutFocus", json!([])).await;
    assert_eq!(side["groups"], json!([["notes.txt"], ["Untitled-1"]]));
    assert_eq!(side["focused"], 1);
    assert!(side["editor"].as_str().unwrap().ends_with("notes.txt"));
    assert!(move_tab(cx, &draft, 1, 0, false));
    // Merging the split back into its original group must not duplicate
    // the draft or lose the undo history tested below.
    command(cx, "workbench.action.splitEditorRight");
    let linked = view.read_with(cx, |a, _| a.tabs[a.active].tab_id());
    assert_ne!(draft, linked);
    assert!(move_tab(cx, &linked, 1, 0, false));
    view.read_with(cx, |a, _| {
        assert_eq!(a.active, ix);
        assert_eq!(a.groups.len(), 1);
        assert_eq!(a.tabs.len(), 2);
        assert_eq!(a.tabs[ix].tab_id(), draft);
        assert!(a.tabs[ix].dirty());
    });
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
        .update_in(cx, |a, w, cx| a.activate(ix, w, cx))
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

pub(super) async fn copy_editor(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag_with: impl Fn(&mut AsyncApp, f32, f32, f32, f32, gpui::Modifiers),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    let ids = |a: &Workbench, group| {
        a.groups
            .indices(group)
            .iter()
            .map(|&ix| a.tabs[ix].tab_id())
            .collect::<Vec<_>>()
    };
    let original = view.read_with(cx, |a, _| a.tabs[a.active].tab_id());

    // Drag into the middle of an empty group with the platform copy modifier.
    // Near an edge the group would split.
    command(cx, "workbench.action.newGroupRight");
    command(cx, "group.first");
    draw(cx, "");
    let (left, [width, _]) = view
        .downgrade()
        .update_in(cx, |a, w, _| a.editor_area(w))
        .unwrap();
    drag_with(
        cx,
        left + 14.,
        52.,
        left + width * 0.75,
        300.,
        gpui::Modifiers {
            alt: cfg!(target_os = "macos"),
            control: !cfg!(target_os = "macos"),
            ..Default::default()
        },
    );
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.focused() == 1
        && a.tabs.len() == 2);
    let dragged = split_state(view, cx, json!([])).await;
    assert_eq!(dragged["views"].as_array().unwrap().len(), 2);
    draw(cx, "copy-editor-drag");
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 1
        && a.tabs[a.active].tab_id() == original);

    // Custom chords forward their options even when the native command
    // has no default binding. An explicit group copy to the left adds a pane.
    let keymap = settings::profile().unwrap().join("keybindings.json");
    let chord = if cfg!(windows) {
        "ctrl+k ctrl+j"
    } else {
        "cmd+k cmd+j"
    };
    fs::File::create_new(keymap)
        .unwrap()
        .write_all(
            json!([{
                "key":chord, "command":"copyActiveEditor", "args":{"by":"group","to":"left"}
            }])
            .to_string()
            .as_bytes(),
        )
        .unwrap();
    wait_until!(view, cx, |a: &Workbench, cx: &App| a
        .palette_shortcut("copyActiveEditor", "", cx)
        .contains(' '));
    key(cx, "cmd-k");
    key(cx, "cmd-j");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.groups.len() == 2
        && a.groups.focused() == 0
        && a.tabs[a.groups.selected(1).unwrap()].tab_id() == original);
    key(cx, "cmd-w");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs.len() == 1
        && a.tabs[a.active].tab_id() == original);

    // Copy a sticky named tab including its UTF-16 selection. Copying back
    // to an occupied column reuses the original view and its undo history.
    command(cx, "group.pin");
    split_state(view, cx, json!(["select", 1, 0, 4, 0, 6])).await;
    let copied = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["copyActiveEditor", {"by":"group","to":"right"}]),
    )
    .await;
    assert_eq!(
        copied["groups"],
        json!([["notes.txt"], ["notes.txt"]]),
        "{copied}"
    );
    assert_eq!(copied["focused"], 2);
    let pair = split_state(view, cx, json!([])).await;
    for editor in pair["views"].as_array().unwrap() {
        assert_eq!(editor["anchor"], json!([0, 4]));
        assert_eq!(editor["cursor"], json!([0, 6]));
    }
    view.read_with(cx, |a, _| {
        assert!(a.groups.is_pinned(0) && a.groups.is_pinned(1));
        assert_eq!(a.tabs[a.groups.selected(0).unwrap()].tab_id(), original);
    });
    key(cx, "q");
    wait_until!(view, cx, |a: &Workbench, cx: &App| (0..2).all(
        |group| group_editor(a, group).read(cx).value().as_ref() == "abc q  \n"
    ));
    let reused = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["copyActiveEditor", {"by":"group","to":"position","value":1}]),
    )
    .await;
    assert_eq!(reused["focused"], 1);
    assert_eq!(reused["groups"], copied["groups"]);
    let same = split_state(view, cx, json!([])).await;
    for col in 0..2 {
        assert_eq!(same["views"][col]["editor"], pair["views"][col]["editor"]);
    }
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, cx: &App| a
        .tabs
        .iter()
        .all(|tab| !tab.dirty())
        && (0..2).all(
            |g| group_editor(a, g).read(cx).value().as_ref() == "abc 😀  \n"
        ));
    let closed = run_test(view, cx, "test.layoutCloseGroup", json!([2])).await;
    assert_eq!(closed["closed"], true, "{closed}");

    // Build a mixed group of two dirty documents and one clean preview.
    key(cx, "x");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[a.active].dirty());
    key(cx, "cmd-n");
    key(cx, "u");
    key(cx, "cmd-a");
    wait_until!(view, cx, |a: &Workbench, cx: &App| a.tabs[a.active].dirty()
        && group_editor(a, 0).read(cx).selected_range() == (0..1));
    let draft = view
        .downgrade()
        .update_in(cx, |a, w, cx| {
            let draft = a.active;
            let path = a.workspace.root.join("Cargo.toml");
            assert!(a.preview_file(&path, None, w, cx));
            assert!(a.groups.is_preview(a.active));
            draft
        })
        .unwrap();
    let preview = run_test(
        view,
        cx,
        "test.layoutFocus",
        json!(["copyActiveEditor", {"by":"group","to":"down"}]),
    )
    .await;
    assert_eq!(preview["focused"], 2);
    view.read_with(cx, |a, _| {
        assert!(a.groups.layout.root().0);
        assert_eq!(a.groups.preview(0), a.groups.selected(0));
        assert!(!a.groups.is_preview(a.active));
        assert_eq!(a.tabs[a.active].title(), "Cargo.toml");
    });
    let closed = run_test(view, cx, "test.layoutCloseGroup", json!([2])).await;
    assert_eq!(closed["closed"], true, "{closed}");
    view.downgrade()
        .update_in(cx, |a, w, cx| a.activate(draft, w, cx))
        .unwrap();
    let source_ids = view.read_with(cx, |a, _| ids(a, 0));
    let labels = json!(["notes.txt", "Untitled-1", "Cargo.toml"]);
    for (direction, target, stacked) in [
        ("Left", 0, false),
        ("Right", 1, false),
        ("Up", 0, true),
        ("Down", 1, true),
    ] {
        let command = format!("workbench.action.duplicateActiveEditorGroup{direction}");
        let duplicated = run_test(view, cx, "test.layoutFocus", json!([command])).await;
        assert_eq!(
            duplicated["focused"],
            target + 1,
            "{direction}: {duplicated}"
        );
        assert_eq!(
            duplicated["groups"],
            json!([labels, labels]),
            "{duplicated}"
        );
        draw(cx, &format!("copy-group-{direction}"));
        view.read_with(cx, |a, cx| {
            let source = 1 - target;
            assert_eq!(a.groups.layout.root().0, stacked);
            assert_eq!(a.groups.focused(), target);
            assert_eq!(ids(a, source), source_ids);
            let history = |group| {
                a.groups
                    .recent_editors(group)
                    .iter()
                    .map(|&ix| a.tabs[ix].title())
                    .collect::<Vec<_>>()
            };
            assert_eq!(history(source), history(target));
            for group in [source, target] {
                let order = a.groups.indices(group);
                assert_eq!(a.groups.pinned_count(group), 1);
                assert_eq!(a.groups.selected(group), Some(order[1]));
                assert_eq!(a.groups.preview(group), Some(order[2]));
                assert!(a.tabs[order[0]].dirty() && a.tabs[order[1]].dirty());
                assert!(!a.tabs[order[2]].dirty());
                let editor = group_editor(a, group).read(cx);
                assert_eq!(editor.value().as_ref(), "u");
                assert_eq!(editor.selected_range(), 0..1);
            }
            for (&old, &new) in a
                .groups
                .indices(source)
                .iter()
                .zip(a.groups.indices(target))
            {
                assert_ne!(a.tabs[old].tab_id(), a.tabs[new].tab_id());
                assert!(a.model_index(old).is_some());
                assert_eq!(a.model_index(old), a.model_index(new));
            }
        });
        // Replacing a duplicated preview only retires the copy. Keep the
        // original view, including its path and preview flag, in the source.
        if direction == "Down" {
            view.downgrade()
                .update_in(cx, |a, w, cx| {
                    let path = a.workspace.root.join("src/main.rs");
                    assert!(a.preview_file(&path, None, w, cx));
                    assert_eq!(a.groups.indices(target).len(), 3);
                    assert_eq!(a.tabs[a.groups.preview(target).unwrap()].title(), "main.rs");
                    assert_eq!(
                        a.tabs[a.groups.preview(1 - target).unwrap()].title(),
                        "Cargo.toml"
                    );
                    assert_eq!(ids(a, 1 - target), source_ids);
                })
                .unwrap();
        }
        let closed = run_test(view, cx, "test.layoutCloseGroup", json!([target + 1])).await;
        assert_eq!(closed["closed"], true, "{closed}");
        assert_eq!(closed["groups"], json!([labels]));
        view.read_with(cx, |a, _| {
            assert_eq!(ids(a, 0), source_ids);
            assert_eq!(a.active, a.groups.indices(0)[1]);
        });
    }
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| !a.tabs[a.active].dirty()
        && a.tabs[a.groups.indices(0)[0]].dirty());
    println!(
        "Verified modifier drag, custom copy chord, sticky tabs, preview replacement, group duplication, close order and shared undo."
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
