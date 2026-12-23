//! Real minimap paint and gestures, without an extension host.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::RopeExt;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let mut source = String::new();
    for i in 0..120 {
        source.push_str(&format!("fn square_{i}(n: usize) -> usize {{\n    // Compute the area.\n    let length = n + {i};\n    length * length\n}}\n\n"));
        if i % 14 == 0 {
            source.push_str(&format!("// {}\n", "soft wrap ".repeat(42)));
        }
    }
    fs::write(file, source).unwrap();
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        json!({
            "editor.minimap.enabled":true,
            "editor.minimap.size":"fit",
            "editor.minimap.showSlider":"always",
            "editor.foldingStrategy":"indentation",
        })
        .to_string(),
    )
    .unwrap();
    Launch::from_args([
        "--disable-extensions".into(),
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
    ])
    .unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    let (editor, version, initial) = view.update(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        let state = (
            doc.editor.clone(),
            doc.version,
            doc.editor.read(cx).selections(),
        );
        app.problems.push(host::Problem {
            tags: Vec::new(),
            path: doc.path.clone().unwrap(),
            model_version_id: Some(doc.version),
            line: 181,
            character: 0,
            end_line: 181,
            end_character: 4,
            severity: "error".into(),
            message: "Example diagnostic".into(),
            ..Default::default()
        });
        cx.notify();
        state
    });
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let bounds = |cx: &mut AsyncApp, group| {
        view.read_with(cx, |app, cx| {
            let ix = app.groups.selected(group).unwrap();
            let state = app.tabs[ix].editor().unwrap().read(cx);
            let bounds = state.input_bounds();
            let max = state.content_height_f64() - f64::from(f32::from(bounds.size.height));
            (bounds, -state.scroll_y_f64() / max.max(1.))
        })
    };
    draw(cx, "");
    draw(cx, "minimap");
    let (rect, top) = bounds(cx, 0);
    assert!(top < 0.02, "{top}");
    let right = f32::from(rect.right());
    let y = f32::from(rect.top());
    let height = f32::from(rect.size.height);
    let x = right + 24.;
    // Check text coverage inside the strip, away from slider and markers.
    let image = image::open("target/smoke/minimap.png").unwrap().into_rgb8();
    let scale = image.width() as f32 / 1180.;
    let mut variation = 0;
    for row in (scale * (y + height * 0.35)) as u32..(scale * (y + height * 0.8)) as u32 {
        let sample = |dx: f32| image.get_pixel(((right + dx) * scale) as u32, row);
        if sample(20.) != sample(85.) {
            variation += 1;
        }
    }
    assert!(variation > 10, "No miniature text in the editor strip");
    drag(cx, x, y + 4., x, y + height - 5.);
    draw(cx, "minimap-end");
    assert!(bounds(cx, 0).1 > 0.9);
    click(cx, x, y + height / 2.);
    draw(cx, "");
    assert!((bounds(cx, 0).1 - 0.5).abs() < 0.05);
    editor.read_with(cx, |s, _| assert_eq!(s.selections(), initial));

    key(cx, "cmd-k");
    key(cx, "shift-m");
    draw(cx, "");
    assert!(bounds(cx, 0).0.size.width > rect.size.width + px(75.));
    command(cx, minimap::TOGGLE);
    draw(cx, "");
    assert_eq!(bounds(cx, 0).0.size.width, rect.size.width);
    view.update(cx, |app, cx| {
        app.write_preference(true, "editor.minimap.side", json!("left"), cx)
            .unwrap();
        app.write_preference(true, "editor.minimap.renderCharacters", json!(false), cx)
            .unwrap();
    });
    draw(cx, "");
    let left = bounds(cx, 0).0;
    assert!(left.left() > rect.left() + px(75.));
    click(cx, f32::from(left.left()) - 25., y + height * 0.20);
    draw(cx, "minimap-left");
    assert!((bounds(cx, 0).1 - 0.2).abs() < 0.06);

    wait_until!(view, cx, |app: &Workbench, cx: &App| !app.tabs[app.active]
        .editor()
        .unwrap()
        .read(cx)
        .fold_candidates()
        .is_empty());
    command(cx, "editor.foldAll");
    draw(cx, "minimap-folded");
    editor.read_with(cx, |state, _| {
        assert!(state.display_map().display_row_count() < state.text().lines_len())
    });
    command(cx, "editor.unfoldAll");
    command(cx, "wrap");
    draw(cx, "");
    draw(cx, "minimap-wrapped");
    editor.read_with(cx, |state, _| {
        assert!(state.display_map().display_row_count() > state.text().lines_len())
    });
    click(cx, f32::from(left.left()) - 25., y + height * 0.7);
    draw(cx, "");
    assert!((bounds(cx, 0).1 - 0.7).abs() < 0.06);

    command(cx, "wrap");
    command(cx, "workbench.action.splitEditorRight");
    draw(cx, "");
    draw(cx, "");
    let before = bounds(cx, 1).1;
    let (first, _) = bounds(cx, 0);
    click(cx, f32::from(first.left()) - 20., y + height * 0.28);
    draw(cx, "");
    draw(cx, "minimap-split");
    let after = bounds(cx, 1).1;
    assert!(
        (before - after).abs() < 0.02,
        "unrelated split moved from {before} to {after}"
    );
    assert!((bounds(cx, 0).1 - 0.28).abs() < 0.06);
    view.read_with(cx, |app, _| {
        let doc = app.tabs.iter().find_map(Tab::doc).unwrap();
        assert_eq!(doc.version, version);
        assert!(!doc.dirty());
    });
    println!(
        "Verified minimap pixels, click, drag, toggle, left side, folded and wrapped rows, split independence and unchanged document."
    );
}
