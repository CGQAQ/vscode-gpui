//! Compare provider selection ranges to indentation under real wrap and fold geometry.
use super::*;
use gpui::AsyncApp;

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
    fs::write(extension.join("extension.cjs"),r#"
const v=require("vscode");
exports.activate=ctx=>ctx.subscriptions.push(v.languages.registerDocumentSymbolProvider("plaintext",{
  provideDocumentSymbols(doc) {
    const symbol=(name,from,start,end)=>new v.DocumentSymbol(name,"",v.SymbolKind.Class,
      new v.Range(from,0,end,1),doc.lineAt(start).range);
    const outer=symbol("Library",0,0,91);
    outer.children=[symbol("compute",1,2,90)];
    return [outer];
  }
}));"#).unwrap();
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
        "Verified Sticky Scroll symbols, wrapped and folded lines, keyboard and mouse navigation, indentation fallback, folding and disable."
    );
}
