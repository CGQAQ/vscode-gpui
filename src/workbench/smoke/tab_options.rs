//! Places of files that open again, the sizes of groups, tabs that are dragged
//! out of the window, and the buttons and scroll bars beside and below tabs.
use super::*;
use gpui::AsyncApp;

const RESTORE: &str = "workbench.editor.restoreViewState";
const SHARED: &str = "workbench.editor.sharedViewState";

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("options-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"options","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"commands":[{"command":"options.name","title":"Name","icon":"$(star)"}],
        "menus":{"editor/title":[
            {"command":"options.name","group":"navigation","when":"resourceExtname == .txt"}
        ]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window } = require('vscode');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('options.name', (uri, { groupId }) =>
    window.showInformationMessage(uri.path.split('/').pop() + ' ' + groupId)));
",
    )
    .unwrap();
    let text: String = (1..=300).map(|n| format!("line {n}\n")).collect();
    for name in ["one.txt", "two.txt", "three.md", "four.txt"] {
        fs::write(root.join(name), &text).unwrap();
    }
    for n in 0..12 {
        fs::write(root.join(format!("many-{n}.log")), "x\n").unwrap();
    }
    let mut launch = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
    launch.extensions = vec![extension];
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32, gpui::Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let root = &workspace::canonicalize(root).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&root.join(name), None, w, cx));
                app.keep_preview(app.active, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    // The line at the top and the one with the cursor.
    let place = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap().read(cx);
            let (range, _) = editor.selections()[0].clone();
            let line = editor.text().to_string()[..range.end].matches('\n').count();
            (editor.scroll_y_f64().abs() > 100., line)
        })
    };
    let leave = |cx: &mut AsyncApp, line: usize| {
        view.update(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |editor, cx| {
                let text = editor.text().to_string();
                let at = text.match_indices('\n').nth(line - 1).unwrap().0 + 1;
                editor.set_selections(vec![(at..at, false)], cx);
                editor.set_scroll_y_f64(-1000., cx);
            });
        });
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.options"));
    run(cx, closing::ALL);

    // A file comes back where it was left, but not in another group.
    open(cx, "one.txt");
    assert_eq!(place(cx), (false, 0));
    leave(cx, 60);
    assert_eq!(place(cx), (true, 60));
    run(cx, closing::ALL);
    open(cx, "one.txt");
    assert_eq!(place(cx), (true, 60));
    draw(cx, "tab-options-place");
    open(cx, "two.txt");
    run(cx, "split");
    open(cx, "one.txt");
    assert_eq!(place(cx), (false, 0));
    open(cx, "four.txt");
    leave(cx, 70);
    for name in ["four.txt", "one.txt", "two.txt"] {
        open(cx, name);
        run(cx, "close");
    }
    view.read_with(cx, |app, _| assert_eq!(app.groups.len(), 1));
    set(cx, SHARED, json!(true));
    open(cx, "four.txt");
    assert_eq!(place(cx), (true, 70));
    set(cx, SHARED, json!(false));

    // The setting can be off for one language.
    let markdown = json!({RESTORE: false});
    set(cx, "[markdown]", markdown);
    for (name, stays) in [("three.md", false), ("one.txt", true)] {
        open(cx, name);
        leave(cx, 80);
        run(cx, "close");
        open(cx, name);
        assert_eq!(place(cx), if stays { (true, 80) } else { (false, 0) });
    }
    run(cx, closing::ALL_GROUPS);

    // Equal groups stay equal, unless the setting says otherwise.
    let widths = |cx: &mut AsyncApp| -> Vec<i32> {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                let (left, [width, _]) = app.editor_area(w);
                let starts = 1..app.groups.len();
                let mut edges: Vec<f32> = vec![left];
                edges.extend(starts.map(|ix| f32::from(app.groups.scroll(ix).bounds().left())));
                edges.push(left + width);
                let part = |pair: &[f32]| ((pair[1] - pair[0]) / width * 20.).round() as i32;
                edges.windows(2).map(part).collect()
            })
            .unwrap()
    };
    for (sizing, two, three) in [
        ("auto", [10, 10], [7, 7, 7]),
        ("split", [10, 10], [10, 5, 5]),
        ("distribute", [10, 10], [7, 7, 7]),
    ] {
        set(cx, "workbench.editor.splitSizing", json!(sizing));
        open(cx, "one.txt");
        run(cx, "split");
        assert_eq!(widths(cx), two, "{sizing}");
        run(cx, "split");
        assert_eq!(widths(cx), three, "{sizing}");
        assert_eq!(place(cx), (true, 80));
        draw(cx, &format!("tab-options-{sizing}"));
        run(cx, closing::ALL_GROUPS);
    }
    set(cx, "workbench.editor.splitSizing", json!("auto"));

    // A group without the keyboard has the buttons for its own file.
    open(cx, "one.txt");
    run(cx, "split");
    open(cx, "three.md");
    run(cx, closing::OTHERS);
    draw(cx, "tab-options-few-buttons");
    let buttons = |app: &Workbench, cx: &App| {
        let bar = app.toolbar(toolbars::EDITOR, cx);
        app.title_buttons(0, 400., &bar).len()
    };
    view.read_with(cx, |app, cx| {
        assert_eq!((app.groups.len(), app.groups.focused()), (2, 1));
        assert_eq!(buttons(app, cx), 0);
    });
    set(cx, "workbench.editor.alwaysShowEditorActions", json!(true));
    wait_for!(|app: &Workbench, cx: &App| buttons(app, cx) == 1);
    draw(cx, "tab-options-all-buttons");
    // Its buttons are at the right end: this one, New, Split and More.
    let end = view
        .downgrade()
        .update_in(cx, |app, w, _| {
            let (left, [width, _]) = app.editor_area(w);
            left + width / 2.
        })
        .unwrap();
    let y = 52.;
    click(cx, end - 17. - 3. * 28., y);
    wait_for!(|app: &Workbench, _: &App| {
        let toast = app.toast.as_ref().map(|(_, text)| text.as_str());
        toast == Some("one.txt 1")
    });
    view.read_with(cx, |app, _| assert_eq!(app.groups.focused(), 1));
    click(cx, end - 17. - 28., y);
    view.read_with(cx, |app, _| {
        assert_eq!((app.groups.len(), app.groups.focused()), (3, 1));
        assert!(app.active_path().unwrap().ends_with("one.txt"));
    });
    set(cx, "workbench.editor.alwaysShowEditorActions", json!(false));
    wait_for!(|app: &Workbench, cx: &App| buttons(app, cx) == 0);
    run(cx, closing::ALL_GROUPS);

    // Tabs without room for a button are narrower, apart from the active one.
    for name in ["one.txt", "two.txt"] {
        open(cx, name);
    }
    let sizes = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let width = |at| app.groups.scroll(0).bounds_for_item(at).unwrap().size.width;
            [f32::from(width(0)), f32::from(width(1))]
        })
    };
    let before = sizes(cx);
    set(cx, "workbench.editor.tabActionReserveSpace", json!(false));
    draw(cx, "tab-options-narrow");
    let after = sizes(cx);
    assert!(after[0] < before[0] - 10., "{before:?} {after:?}");
    assert_eq!(after[1], before[1]);

    // Scroll bars below the tabs.
    for n in 0..12 {
        open(cx, &format!("many-{n}.log"));
    }
    set(
        cx,
        "workbench.editor.titleScrollbarVisibility",
        json!("visible"),
    );
    draw(cx, "tab-options-bar");
    set(cx, "workbench.editor.titleScrollbarSizing", json!("large"));
    // It grows for a moment.
    draw(cx, "");
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    draw(cx, "tab-options-large-bar");
    view.read_with(cx, |app, _| {
        let crumbs = &app.crumbs.pane(0).unwrap().scroll;
        assert_eq!(f32::from(crumbs.max_offset().x), 0.);
    });
    let offset =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| f32::from(app.groups.scroll(0).offset().x));
    let (left, _) = view
        .downgrade()
        .update_in(cx, |app, w, _| app.editor_area(w))
        .unwrap();
    assert!(offset(cx) < -100.);
    let bottom = view.read_with(cx, |app, _| app.groups.scroll(0).bounds().bottom());
    click(cx, left + 10., f32::from(bottom) - 4.);
    draw(cx, "");
    assert!(offset(cx) > -20., "{}", offset(cx));
    view.read_with(cx, |app, _| {
        assert!(app.active_path().unwrap().ends_with("many-11.log"));
    });
    run(cx, closing::ALL_GROUPS);

    // A tab that is dropped outside opens a window there. Alt does nothing.
    open(cx, "one.txt");
    open(cx, "two.txt");
    let plain = gpui::Modifiers::default();
    let alt = gpui::Modifiers::alt();
    let count = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.auxiliary_windows().len());
    drag(cx, left + 30., y, left + 80., -60., alt);
    assert_eq!(count(cx), 0);
    drag(cx, left + 30., y, left + 80., -60., plain);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, _) = view.read_with(cx, |app, _| app.text_window().unwrap());
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    draw(cx, "");
    // The next one goes to the tabs of that window, below its title.
    let tab = view.read_with(cx, |app, _| {
        let at = |ix: &usize| app.tabs[*ix].path().unwrap().ends_with("two.txt");
        let slot = app.groups.indices(0).iter().position(at).unwrap();
        app.groups.scroll(0).bounds_for_item(slot).unwrap()
    });
    let x = f32::from(tab.left()) + 30.;
    drag(cx, x, y, left + 80., -30., plain);
    wait_for!(|app: &Workbench, _: &App| {
        let windows = app.auxiliary_windows();
        windows.len() == 1 && windows[0].groups == [["one.txt", "two.txt"]]
    });
    run(cx, auxiliary::RESTORE);
    set(cx, "workbench.editor.dragToOpenWindow", json!(false));
    drag(cx, left + 30., y, left + 80., -60., plain);
    assert_eq!(count(cx), 0);

    // The next start brings back only what isn't saved.
    let changed = root.join("one.txt");
    open(cx, "one.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.replace_all("changed", w, cx));
        })
        .unwrap();
    set(cx, "workbench.editor.restoreEditors", json!(false));
    let project = view
        .downgrade()
        .update_in(cx, |app, _, _| {
            assert!(app.tabs.len() > 1);
            app.finish_session(false).unwrap();
            app.session.take();
            app.workspace.project.clone()
        })
        .unwrap();
    let launch = Launch {
        project,
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    };
    let options = gpui::WindowOptions {
        show: cfg!(windows),
        focus: false,
        ..Default::default()
    };
    let (_, again) = cx
        .update(|cx| {
            gpui_kit::open_window(options, cx, move |w, cx| {
                cx.new(|cx| Workbench::new(launch, w, cx))
            })
        })
        .await
        .unwrap();
    wait_until!(&again, cx, |app: &Workbench, _: &App| !app.tabs.is_empty());
    again.update(cx, |app, _| {
        let paths: Vec<_> = app.tabs.iter().map(Tab::path).collect();
        assert_eq!(paths, [Some(changed.as_path())]);
        assert_eq!(&*app.tabs[0].doc().unwrap().text, "changed");
        app.finish_session(true).unwrap();
    });
    println!(
        "Verified places of files that open again and shared ones, sizes of split groups, buttons of groups without the keyboard, narrow tabs, scroll bars below tabs, tabs dropped outside the window, and a start without editors."
    );
}
