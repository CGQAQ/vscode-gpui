//! Navigate a single real model through Search, Sticky Scroll and Problems.
//! Both the outline and UTF-16 diagnostics come from Code - OSS extensions.
use super::*;
use gpui::AsyncApp;

const LINE: usize = 50;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let mut launch = problems_probe::launch(root, file);
    launch
        .extensions
        .extend(sticky_probe::launch(root, file).extensions);
    let text = fs::read_to_string(file)
        .unwrap()
        .replace("compute(50)", &format!("{}😀 wrong", "wrapped ".repeat(40)))
        .replace("compute(54)", "target");
    fs::write(file, text).unwrap();
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        json!({
            "editor.stickyScroll.enabled": true,
            "editor.minimap.enabled": true,
            "editor.minimap.maxColumn": 72,
            "editor.minimap.size": "proportional",
            "editor.minimap.scale": 1,
            "editor.foldingStrategy": "indentation"
        })
        .to_string(),
    )
    .unwrap();
    launch
}

// The proportional map uses two points per display row. The rightmost
// three points carry the severity stripe, independently of syntax colors.
fn has_error_stripe(state: &EditorState, snapshot: &str, window_width: f32) -> bool {
    let image = image::open(format!("target/smoke/{snapshot}.png"))
        .unwrap()
        .into_rgb8();
    let scale = image.width() as f32 / window_width;
    let rect = state.input_bounds();
    // This fixture has one editor and no secondary side bar. The minimap
    // ends at the window edge, outside the editor's internal padding.
    let y =
        f32::from(rect.top()) + 2. * state.display_map().buffer_line_to_display_row(LINE) as f32;
    let pixel = |point: f32| (point * scale) as u32;
    let columns = pixel(window_width - 3.)..image.width();
    // Allow for the inset between the top of the pane and its text input.
    let mut rows = pixel(y - 10.)..pixel(y + 5.).min(image.height());
    assert!(
        !columns.is_empty() && !rows.is_empty(),
        "Marker outside the captured viewport"
    );
    rows.any(|row| {
        columns.clone().any(|col| {
            let [r, g, b] = image.get_pixel(col, row).0;
            r.saturating_sub(g.max(b)) > 60
        })
    })
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    file: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let before = fs::read_to_string(file).unwrap();
    let offset = before.find("wrong").unwrap();
    let editor = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    let width = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            f32::from(w.viewport_size().width)
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, cx: &App| app
        .is_loaded("fixture.sticky")
        && app.problems.len() == 4
        && editor
            .read(cx)
            .fold_candidates()
            .iter()
            .any(|r| r.start_line == 6));

    key(cx, "alt-z");
    draw(cx, "");
    editor.update(cx, |s, cx| {
        assert!(s.set_folded(3, true, cx));
        assert!(s.set_folded(6, true, cx));
    });
    draw(cx, "navigation-folded");
    editor.read_with(cx, |s, _| {
        assert!(s.display_map().is_buffer_line_hidden(LINE));
        assert_eq!(
            s.diagnostics().unwrap().for_offset(offset).unwrap().range,
            offset..offset + 5
        );
    });

    key(cx, "cmd-shift-f");
    for ch in ["w", "r", "o", "n", "g"] {
        key(cx, ch);
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.search.searching
        && app.search.matches.len() == 1);
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "alt-enter"
        },
    );
    wait_until!(
        view,
        cx,
        |app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Search(page)) if page.marks.len() == 1)
    );
    draw(cx, "");
    key(cx, "f4");
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        let Tab::Search(page) = &app.tabs[app.active] else {
            unreachable!()
        };
        let state = page.doc.editor.read(cx);
        let place = state.range_to_bounds(&page.marks[0]);
        place.is_some_and(|place| place.right() < state.input_bounds().right())
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let Tab::Search(page) = &app.tabs[app.active] else {
                unreachable!()
            };
            let state = page.doc.editor.read(cx);
            let place = state.range_to_bounds(&page.marks[0]).unwrap();
            app.results_double_clicked(place.origin + gpui::point(px(2.), px(4.)), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.active_path()
        == Some(file));
    draw(cx, "");
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.active_path(), Some(file));
        let state = editor.read(cx);
        assert_eq!(state.selected_range(), offset..offset);
        assert!(state.display_map().is_buffer_line_hidden(4));
        assert!(!state.display_map().is_buffer_line_hidden(LINE));
        assert!(
            state.display_map().buffer_line_to_display_row(LINE + 1)
                > state.display_map().buffer_line_to_display_row(LINE) + 1
        );
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .sticky
        .panes
        .iter()
        .any(|p| p.editor == editor && p.outline.len() == 2));
    draw(cx, "navigation-match");
    let session = view.read_with(cx, |app, cx| {
        let pane = &app.sticky.panes[0];
        let frame = pane.frame.borrow();
        assert_eq!(
            frame.rows.iter().map(|r| r.start).collect::<Vec<_>>(),
            [0, 2]
        );
        let state = editor.read(cx);
        let hit = state.range_to_bounds(&state.selected_range()).unwrap();
        assert!(hit.top() >= frame.rows[1].bounds.bottom());
        assert!(hit.top() < state.input_bounds().bottom());
        assert!(has_error_stripe(state, "navigation-match", width));
        pane.session
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(sticky::FOCUS), w, cx))
        .unwrap();
    key(cx, "up");
    key(cx, "down");
    key(cx, "enter");
    assert_eq!(editor.read_with(cx, |s, _| s.cursor_position().line), 2);

    // Select the error on the wrapped line, not the nearby information
    // message. The provider offers the fix only for this exact text range.
    key(cx, "cmd-shift-m");
    key(cx, "home");
    key(cx, "down");
    view.read_with(cx, |app, _| {
        let tree = &app.problem_view.tree;
        let marker = &app.problems[tree.marker(tree.selected.unwrap()).unwrap()];
        let column = before[..offset]
            .rsplit('\n')
            .next()
            .unwrap()
            .encode_utf16()
            .count();
        assert_eq!(marker.path, file);
        assert_eq!((marker.line, marker.character), (LINE, column));
        assert_eq!((marker.end_line, marker.end_character), (LINE, column + 5));
        assert_eq!(
            marker.model_version_id,
            Some(app.tabs[app.active].doc().unwrap().version)
        );
    });
    key(cx, "cmd-.");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.action_list.titles().first() == Some(&"Correct selected word")
    });
    draw(cx, "");
    editor.read_with(cx, |s, _| assert_eq!(s.selected_text(), "wrong"));
    key(cx, "enter");
    let after = before.replace("wrong", "fixed");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .is_some_and(|d| d.dirty() && d.text.as_ref() == after));
    draw(cx, "");
    editor.read_with(cx, |s, _| assert!(s.diagnostics().unwrap().is_empty()));
    // A new publication for another file must not restore stale decorations.
    view.read_with(cx, |app, _| app.execute("problemsFixture.more"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app.problems.len() == 5);
    draw(cx, "navigation-fixed");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let pane = &app.sticky.panes[0];
            assert_ne!(pane.session, session);
            let state = editor.read(cx);
            assert!(state.diagnostics().unwrap().is_empty());
            assert!(!has_error_stripe(state, "navigation-fixed", width));
            let selection = state.selections();
            app.sticky_goto(session, 0, sticky::Aim::Start, w, cx);
            assert_eq!(editor.read(cx).selections(), selection);
            app.command(&Cmd("problems"), w, cx);
        })
        .unwrap();
    key(cx, "cmd-.");
    view.read_with(cx, |app, _| {
        assert!(app.action_list.open.is_none());
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|(level, text)| level == "warn" && text.contains("out of date"))
        );
        assert_eq!(app.tabs[app.active].doc().unwrap().text.as_ref(), after);
    });
    assert_eq!(fs::read_to_string(file).unwrap(), before);
    println!(
        "Verified folded Search Editor navigation, wrapped Unicode diagnostics, Sticky Scroll, minimap markers, keyboard Quick Fix and stale-state rejection after editing."
    );
}
