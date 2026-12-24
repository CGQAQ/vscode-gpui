//! The list of files beside the changes of several files: its order, rows,
//! keys, mouse, sides, width and help, and one column that stays during a drag.
use super::*;
use crate::workbench::diff::{
    self,
    many::{Entry, Opening, Page, contents},
};
use crate::workbench::menus::items::Items;
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};

const BREAKPOINT: &str = "diffEditor.renderSideBySideInlineBreakpoint";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("file-list")
}

fn code(changed: bool) -> String {
    let line = |n: usize| {
        let value = if changed && n % 12 == 3 { n * 100 } else { n };
        format!("    let value{n} = input.get({value});\n")
    };
    (0..60).map(line).collect()
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    for name in ["old", "app/src/deep"] {
        fs::create_dir_all(base.join(name)).unwrap();
    }
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    write("old/code.rs", &code(false));
    for name in ["src/main.rs", "src/deep/zeta.rs", "src/deep/alpha.rs"] {
        write(&format!("app/{name}"), &code(true));
    }
    write("app/new.txt", "A new file\n");
    write("old/before.txt", "The same\n");
    write("app/after.txt", "The same\n");
    write("app/src/gone.txt", "Not needed\nany more\n");
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

fn page(app: &Workbench) -> &Page {
    app.active_multi_diff().expect("a list of changes")
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |old: &str, new: &str| {
        let side = |name: &str| (!name.is_empty()).then(|| uri(name));
        Entry {
            original: side(old),
            modified: side(new),
            open: None,
        }
    };
    macro_rules! settle {
        () => {
            settle!(|app: &Workbench, _: &App| {
                app.active_multi_diff().is_some_and(|page| !page.busy())
            })
        };
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            view.read_with(cx, |app, cx| {
                assert!(($condition)(app, cx), "{}", stringify!($condition));
            });
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let event = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let down = |cx: &mut AsyncApp, position: Point<Pixels>, click_count| {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count,
            ..Default::default()
        };
        event(cx, PlatformInput::MouseDown(down));
    };
    let drag_to = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let moved = MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        };
        event(cx, PlatformInput::MouseMove(moved));
    };
    let up = |cx: &mut AsyncApp, position: Point<Pixels>, click_count| {
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count,
            ..Default::default()
        };
        event(cx, PlatformInput::MouseUp(up));
    };
    let click = |cx: &mut AsyncApp, at: Point<Pixels>, clicks| {
        for count in 1..=clicks {
            down(cx, at, count);
            up(cx, at, count);
        }
    };
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.listed_files());
    let files = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).all());
    let sight = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let sight = page(app).sight().into_iter();
            sight.map(|file| file.name).collect::<Vec<_>>()
        })
    };
    let listed = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).listed());
    let place = |cx: &mut AsyncApp, row: usize| {
        let list = listed(cx).expect("the list is shown");
        list.origin + point(px(60.), px(22. * (row as f32 + 0.5)))
    };
    let in_list = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                // The lines are a text editor inside of the page.
                let list = page(app).contents.focus.is_focused(w);
                (list, !list && page(app).focus.contains_focused(w, cx))
            })
            .unwrap()
    };
    // The editor of a file comes a moment after the file.
    macro_rules! rests {
        ($place:expr) => {{
            for _ in 0..100 {
                if in_list(cx) == $place {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
                draw(cx, "");
            }
            assert_eq!(in_list(cx), $place);
        }};
    }
    let stored = || {
        let file = settings::profile().unwrap().join("multi-diff-files.json");
        serde_json::from_str::<Value>(&fs::read_to_string(file).unwrap()).unwrap()
    };

    let given = vec![
        entry("old/code.rs", "app/src/deep/zeta.rs"),
        entry("", "app/new.txt"),
        entry("app/src/gone.txt", ""),
        entry("old/code.rs", "app/src/main.rs"),
        entry("old/before.txt", "app/after.txt"),
        entry("old/code.rs", "app/src/deep/alpha.rs"),
    ];
    run(cx, "sidebar");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let opening = Opening {
                label: "Review".into(),
                address: Some("test:files".into()),
                files: given.clone(),
                ..Default::default()
            };
            app.show_multi_diff(opening, Default::default(), w, cx);
        })
        .unwrap();
    settle!();

    // The changes stand in the order of the list, at its left.
    let by_path = [
        "Renamed after.txt",
        "Added new.txt",
        "Deleted gone.txt",
        "Renamed main.rs",
        "Renamed alpha.rs",
        "Renamed zeta.rs",
    ];
    assert_eq!(files(cx), by_path);
    assert_eq!(
        rows(cx),
        [
            ">*after.txt R",
            "  new.txt A",
            "  gone.txt D",
            "  main.rs R",
            "  alpha.rs R",
            "  zeta.rs R",
        ]
    );
    let list = listed(cx).unwrap();
    assert!((f32::from(list.size.width) - 260.).abs() < 2., "{list:?}");
    rests!((false, true));
    draw(cx, "file-list");

    // The menu above the editor has the same choices.
    let chosen = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let menu = Items::of("EditorTitle", &app.facts(0, w, cx), &|id| {
                Some(Box::new(Cmd(id)))
            });
            assert!(menu.titles().contains(&"Files View & Position".into()));
            let facts = app.facts(0, w, cx);
            let menu = Items::of("MultiDiffEditorFileListToggle", &facts, &|id| {
                Some(Box::new(Cmd(id)))
            });
            let rows = menu.bar().into_iter().map(gpui::MenuItem::owned);
            rows.filter_map(|row| match row {
                gpui::OwnedMenuItem::Action {
                    name,
                    checked: true,
                    disabled: false,
                    ..
                } => Some(name.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
        })
        .unwrap();
    assert_eq!(chosen, ["Toggle Files", "View as List", "Right"]);

    // A click brings a file into sight, and a double click goes to its lines.
    let row = place(cx, 4);
    click(cx, row, 1);
    settle!();
    assert_eq!(sight(cx)[0], "alpha.rs");
    assert_eq!(rows(cx)[4], ">*alpha.rs R");
    rests!((true, false));
    let row = place(cx, 3);
    click(cx, row, 2);
    settle!();
    assert_eq!(sight(cx)[0], "main.rs");
    rests!((false, true));

    // The keys go through the rows, and the changes stay until they are asked.
    run(cx, contents::FOCUS);
    rests!((true, false));
    key(cx, "end");
    draw(cx, "");
    assert_eq!(rows(cx)[3], " *main.rs R");
    assert_eq!(rows(cx)[5], "> zeta.rs R");
    assert_eq!(sight(cx)[0], "main.rs");
    key(cx, "a");
    draw(cx, "");
    assert_eq!(rows(cx)[0], "> after.txt R");
    // A space soon after a letter is a part of the name.
    let typed = cx.background_executor().timer(Duration::from_millis(900));
    typed.await;
    key(cx, "home");
    key(cx, "down");
    key(cx, "space");
    settle!();
    assert_eq!(rows(cx)[1], ">*new.txt A");
    rests!((true, false));
    key(cx, "enter");
    settle!();
    rests!((false, true));

    // The list follows the way through the changes, five in each long file.
    let mut way = vec![];
    for _ in 0..13 {
        key(cx, "alt-f5");
        settle!();
        let row = rows(cx).into_iter().find(|row| row.contains('*'));
        way.extend(row);
        way.dedup();
    }
    // The cursor is in the only change of the first one already.
    let rest = ["gone.txt D", "main.rs R", "alpha.rs R", "zeta.rs R"];
    assert_eq!(way, rest.map(|name| format!(">*{name}")));

    // The help of the list.
    run(cx, contents::FOCUS);
    run(cx, crate::workbench::accessible_view::HELP);
    let help = view.read_with(cx, |app, cx| {
        let shown = app.accessible_view().expect("the help");
        (shown.title, shown.editor.read(cx).text().to_string())
    });
    assert_eq!(help.0, "Changed Files Help");
    assert!(help.1.contains("Show the changes and stay in the list"));
    draw(cx, "file-list-help");
    key(cx, "escape");
    draw(cx, "");
    rests!((true, false));

    // A tree of folders has them first, and the changes follow at once.
    run(cx, contents::AS_TREE);
    settle!();
    assert_eq!(
        files(cx),
        [
            "Renamed alpha.rs",
            "Renamed zeta.rs",
            "Deleted gone.txt",
            "Renamed main.rs",
            "Renamed after.txt",
            "Added new.txt",
        ]
    );
    let tree = rows(cx);
    let zeta = tree.iter().position(|row| row.ends_with("zeta.rs R"));
    assert!(tree[zeta.unwrap()].starts_with(">*"), "{tree:#?}");
    draw(cx, "file-list-tree");
    assert_eq!(stored()["view"], "tree");
    // The left arrow goes to the folder, then closes it.
    let all = tree.len();
    key(cx, "left");
    draw(cx, "");
    let folder = rows(cx).iter().position(|row| row.starts_with('>'));
    let folder = folder.unwrap();
    assert!(rows(cx)[folder].ends_with("-deep"), "{:#?}", rows(cx));
    key(cx, "left");
    draw(cx, "");
    assert_eq!(rows(cx).len(), all - 2);
    assert!(rows(cx)[folder].ends_with("+deep"));
    // It opens for the file that comes into sight.
    let row = place(cx, all - 3);
    click(cx, row, 1);
    settle!();
    assert_eq!(rows(cx)[all - 3], ">*  new.txt A");
    run(cx, diff::many::commands::NEXT);
    settle!();
    assert_eq!(sight(cx)[0], "alpha.rs");
    assert_eq!(rows(cx).len(), all);
    draw(cx, "file-list-folders");

    // The other side, and another width.
    run(cx, contents::LEFT);
    let list = listed(cx).unwrap();
    assert!(list.left() < px(60.), "{list:?}");
    let edge = point(list.right(), list.center().y);
    down(cx, edge, 1);
    drag_to(cx, edge + point(px(40.), px(5.)));
    drag_to(cx, edge + point(px(90.), px(5.)));
    up(cx, edge + point(px(90.), px(5.)), 1);
    let wide = listed(cx).unwrap().size.width;
    assert!((f32::from(wide) - 350.).abs() < 4., "{wide}");
    assert_eq!(
        (&stored()["left"], &stored()["view"]),
        (&json!(true), &json!("tree"))
    );
    draw(cx, "file-list-left");
    let edge = point(listed(cx).unwrap().right(), edge.y);
    click(cx, edge, 2);
    assert!((f32::from(listed(cx).unwrap().size.width) - 260.).abs() < 2.);
    assert!(stored().get("width").is_none());

    // It hides, and its command shows it again.
    run(cx, contents::RIGHT);
    run(cx, contents::TOGGLE);
    assert!(listed(cx).is_none() && stored()["hidden"] == true);
    rests!((false, true));
    draw(cx, "file-list-hidden");
    run(cx, contents::FOCUS);
    rests!((true, false));
    assert!(listed(cx).is_some());
    run(cx, contents::AS_LIST);
    settle!();
    assert_eq!(files(cx), by_path);

    // Changes in one column stay so while the edge of the list gives them
    // more space. Automatic ends that.
    let split = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).split());
    let kept = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.front_comparison().map(|diff| diff.keeps_column())
        })
    };
    let list = listed(cx).unwrap();
    let room = f32::from(list.left()) - 48.;
    set(cx, BREAKPOINT, json!(room + 20.));
    assert_eq!((split(cx), kept(cx)), (Some(false), Some(false)));
    let edge = point(list.left(), list.center().y);
    down(cx, edge, 1);
    drag_to(cx, edge + point(px(30.), px(5.)));
    drag_to(cx, edge + point(px(80.), px(5.)));
    assert_eq!((split(cx), kept(cx)), (Some(false), Some(true)));
    up(cx, edge + point(px(80.), px(5.)), 1);
    assert_eq!((split(cx), kept(cx)), (Some(false), Some(true)));
    draw(cx, "file-list-one-column");
    run(cx, diff::commands::AUTOMATIC);
    assert_eq!((split(cx), kept(cx)), (Some(true), Some(false)));
    draw(cx, "file-list-two-columns");
    // The same space without a drag gives two columns.
    let edge = point(listed(cx).unwrap().left(), edge.y);
    click(cx, edge, 2);
    assert_eq!(split(cx), Some(false));
    run(cx, contents::TOGGLE);
    assert_eq!((split(cx), kept(cx)), (Some(true), Some(false)));

    // A comparison of two files does the same beside the side bar.
    let [old, new] = ["old/code.rs", "app/src/main.rs"].map(|name| base.join(name));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.compare_files(old, new, w, cx))
        .unwrap();
    settle!(|app: &Workbench, _: &App| app.active_comparison().is_some());
    run(cx, "sidebar");
    draw(cx, "");
    let state = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let diff = app.active_comparison().unwrap();
            (diff.columns(), diff.keeps_column())
        })
    };
    let side = view.read_with(cx, |app, _| 48. + app.sidebar_width);
    set(cx, BREAKPOINT, json!(1180. - side + 20.));
    assert_eq!(state(cx), (1, false));
    let edge = point(px(side - 2.), px(400.));
    down(cx, edge, 1);
    drag_to(cx, edge - point(px(30.), px(0.)));
    drag_to(cx, edge - point(px(70.), px(0.)));
    up(cx, edge - point(px(70.), px(0.)), 1);
    assert_eq!(state(cx), (1, true));
    draw(cx, "comparison-one-column");
    // Another option ends it, too.
    set(cx, BREAKPOINT, json!(1180. - side + 10.));
    assert_eq!(state(cx), (2, false));

    println!(
        "Verified the list of files beside their changes: its order, rows, keys, mouse, tree, sides, width and help, and one column that stays during a drag."
    );
}
