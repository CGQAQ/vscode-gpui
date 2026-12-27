//! Compare provider selection ranges to indentation under real wrap and fold geometry.
use super::*;
use gpui::{AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, PlatformInput};
use gpui_kit::component::input::RopeExt as _;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let extension = root.with_file_name("sticky-fixture");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"sticky","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const v=require("vscode");
exports.activate=ctx=>ctx.subscriptions.push(v.languages.registerDefinitionProvider("plaintext",{
  provideDefinition(doc, at) {
    const word=doc.getText(doc.getWordRangeAtPosition(at));
    return word==="compute" && at.line===2 ? new v.Location(doc.uri,new v.Position(0,6)) : [];
  }
}),v.languages.registerDocumentSymbolProvider("plaintext",{
  provideDocumentSymbols(doc) {
    const symbol=(name,from,start,end)=>new v.DocumentSymbol(name,"",v.SymbolKind.Class,
      new v.Range(from,0,end,1),doc.lineAt(start).range);
    const outer=symbol("Library",0,0,91);
    outer.children=[symbol("compute",1,2,90)];
    return [outer];
  }
}));"#,
    )
    .unwrap();
    let mut text = String::from(
        "class Library {\n  // documentation\n  function compute() {\n    if ready {\n      run()\n    }\n    for item in items {\n",
    );
    text.push_str(&format!("      {}\n", "a long line ".repeat(60)));
    for n in 8..89 {
        text.push_str(&format!("      compute({n})\n"));
    }
    text.push_str("    }\n  }\n}\n");
    fs::write(file, text).unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        files: vec![file.to_owned().into()],
        extensions: vec![extension],
        disable_extensions: false,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
    modified: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    let editor = view.read_with(cx, |a, _| a.tabs[a.active].editor().unwrap().clone());
    let scroll = |cx: &mut AsyncApp| {
        editor.update(cx, |s, cx| {
            let row = s.display_map().buffer_line_to_display_row(30);
            let height = f32::from(s.line_height().unwrap());
            s.set_scroll_y_f64(-f64::from(row as f32 * height), cx);
        });
        draw(cx, "");
    };
    let rows = |cx: &mut AsyncApp| {
        view.read_with(cx, |a, _| a.sticky.panes[0].frame.borrow().rows.clone())
    };
    let lines = |cx: &mut AsyncApp| rows(cx).iter().map(|h| h.start).collect::<Vec<_>>();
    wait_until!(view, cx, |a: &Workbench, cx: &App| a
        .is_loaded("fixture.sticky")
        && editor
            .read(cx)
            .fold_candidates()
            .iter()
            .any(|r| r.start_line == 3));
    assert!(lines(cx).is_empty());
    command(cx, "wrap");
    draw(cx, "");
    editor.update(cx, |s, cx| assert!(s.set_folded(3, true, cx)));
    draw(cx, "");
    editor.read_with(cx, |s, _| {
        assert!(s.display_map().is_buffer_line_hidden(4));
        assert!(s.display_map().buffer_line_to_display_row(8) > 8);
    });
    scroll(cx);
    wait_until!(view, cx, |a: &Workbench, _: &App| a.sticky.panes[0]
        .outline
        .len()
        == 2);
    draw(cx, "sticky-symbols");
    assert_eq!(lines(cx), [0, 2]);
    command(cx, sticky::FOCUS);
    key(cx, "up");
    assert_eq!(
        view.read_with(cx, |a, _| a.sticky.panes[0].frame.borrow().selected),
        0
    );
    key(cx, "down");
    key(cx, "enter");
    draw(cx, "");
    assert_eq!(editor.read_with(cx, |s, _| s.cursor_position().line), 2);
    scroll(cx);
    let point = rows(cx)[0].bounds.center();
    click(cx, point.x.into(), point.y.into());
    draw(cx, "");
    assert_eq!(editor.read_with(cx, |s, _| s.cursor_position().line), 0);

    // A click goes to the letter below it, and beside the text to its start.
    let place = |cx: &mut AsyncApp, row: usize, letter: f32| {
        let bounds = rows(cx)[row].bounds;
        let (from, letters) = editor.read_with(cx, |s, _| {
            let start = s.text().line_start_offset(30);
            let ten = s.range_to_bounds(&(start..start + 10)).unwrap();
            (s.text_origin_offset().unwrap(), ten.size.width / 10.)
        });
        let x = bounds.left() + from + letters * letter;
        (f32::from(x), f32::from(bounds.center().y))
    };
    let cursor = |cx: &mut AsyncApp| {
        editor.read_with(cx, |s, _| {
            let at = s.cursor_position();
            (at.line, at.character)
        })
    };
    let hover = |cx: &mut AsyncApp, (x, y): (f32, f32), modifiers: Modifiers| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                let event = PlatformInput::MouseMove(MouseMoveEvent {
                    position: gpui::point(px(x), px(y)),
                    modifiers,
                    ..Default::default()
                });
                w.defer(cx, |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    scroll(cx);
    let at = place(cx, 1, 14.2);
    click(cx, at.0, at.1);
    draw(cx, "");
    assert_eq!(cursor(cx), (2, 14));
    scroll(cx);
    let at = place(cx, 1, 60.);
    click(cx, at.0, at.1);
    draw(cx, "");
    assert_eq!(cursor(cx), (2, 0));

    // With Shift a line shows where its block ends, and a click goes there.
    scroll(cx);
    let at = place(cx, 1, 14.2);
    let shift = Modifiers::shift();
    let ends = |cx: &mut AsyncApp| {
        view.read_with(cx, |a, _| {
            let session = a.sticky.panes[0].session;
            [0, 2].map(|line| a.sticky.shows_end(session, line))
        })
    };
    hover(cx, at, Modifiers::default());
    assert_eq!(ends(cx), [false, false]);
    hover(cx, at, shift);
    assert_eq!(ends(cx), [false, true]);
    draw(cx, "sticky-end");
    modified(cx, at.0, at.1, 1, shift);
    draw(cx, "");
    assert_eq!(cursor(cx), (90, 0));

    // With the key for links, a name with a definition is a link.
    scroll(cx);
    let held = cx.update(|cx| Modifiers::secondary_key(cx));
    let link =
        |cx: &mut AsyncApp| view.read_with(cx, |a, _| a.sticky.link(a.sticky.panes[0].session));
    let at = place(cx, 1, 5.2);
    hover(cx, at, held);
    let pause = std::time::Duration::from_millis(400);
    cx.background_executor().timer(pause).await;
    assert_eq!(link(cx), None);
    modified(cx, at.0, at.1, 1, held);
    draw(cx, "");
    assert_eq!(cursor(cx), (90, 0));
    let at = place(cx, 1, 14.2);
    hover(cx, at, held);
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .sticky
        .link(a.sticky.panes[0].session)
        .is_some());
    draw(cx, "sticky-link");
    let name = link(cx).unwrap();
    let name = editor.read_with(cx, |s, _| s.text().slice(name).to_string());
    assert_eq!(name, "compute");
    modified(cx, at.0, at.1, 1, held);
    wait_until!(view, cx, |_: &Workbench, cx: &App| {
        let at = editor.read(cx).cursor_position();
        (at.line, at.character) == (0, 6)
    });

    // The right button opens the menu of these lines.
    scroll(cx);
    let at = place(cx, 1, 14.2);
    let _ = menu_key_probe::opened();
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            let event = PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Right,
                position: gpui::point(px(at.0), px(at.1)),
                click_count: 1,
                ..Default::default()
            });
            w.defer(cx, |w, cx| {
                w.dispatch_event(event, cx);
            });
        })
        .unwrap();
    draw(cx, "");
    let opened = menu_key_probe::opened();
    assert_eq!(opened.len(), 1, "{opened:?}");
    assert_eq!(opened[0].0, "StickyScrollContext");
    let titles = menu_key_probe::items().into_iter().map(|(title, _)| title);
    let titles: Vec<_> = titles.collect();
    assert_eq!(
        titles,
        ["Toggle Breadcrumbs", "Toggle Editor Sticky Scroll"]
    );
    scroll(cx);
    view.update(cx, |a, cx| {
        a.set_preference(
            true,
            "editor.stickyScroll.defaultModel",
            json!("indentationModel"),
            cx,
        )
    });
    draw(cx, "");
    scroll(cx);
    // A hidden smoke window only redraws on request. Wait for the
    // background model, then draw against the updated display map.
    wait_until!(view, cx, |a: &Workbench, cx: &App| a.sticky.panes[0]
        .candidates(editor.read(cx))
        .iter()
        .any(|r| r.start_line == 6));
    draw(cx, "sticky-indents");
    assert_eq!(lines(cx), [0, 2, 6]);
    let bounds = rows(cx)[2].bounds;
    let x = editor.read_with(cx, |s, _| {
        bounds.left() + s.text_origin_offset().unwrap() - gpui::px(18.)
    });
    click(cx, x.into(), bounds.center().y.into());
    draw(cx, "");
    assert!(editor.read_with(cx, |s, _| s.display_map().is_buffer_line_hidden(7)));
    // Code stays folded, and foldable, when hints or settings change.
    let folds = |cx: &mut AsyncApp| {
        editor.read_with(cx, |s, _| {
            let folded = s.display_map().folded_ranges().len();
            (folded, s.fold_candidates().len())
        })
    };
    assert_eq!(folds(cx), (2, 4));
    editor.update(cx, |s, cx| s.refresh(cx));
    draw(cx, "");
    assert_eq!(folds(cx), (2, 4));
    view.update(cx, |a, cx| {
        a.set_preference(true, "editor.stickyScroll.maxLineCount", json!(4), cx)
    });
    for _ in 0..15 {
        let pause = std::time::Duration::from_millis(100);
        cx.background_executor().timer(pause).await;
        draw(cx, "");
        assert_eq!(folds(cx), (2, 4));
    }
    command(cx, sticky::TOGGLE);
    draw(cx, "");
    view.read_with(cx, |a, _| {
        assert!(a.sticky.panes.is_empty());
        assert!(!a.tabs[a.active].doc().unwrap().dirty());
    });
    println!(
        "Verified Sticky Scroll symbols, wrapped and folded lines, keyboard and mouse navigation, the end of a block, definitions, its menu, indentation fallback, folding and disable."
    );
}
