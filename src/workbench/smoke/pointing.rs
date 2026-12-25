//! Edges that close and open parts, other buttons and keys of the mouse in
//! lists and beside folded lines, and rows that change places.
use super::*;
use crate::workbench::{
    debug::values::Pane,
    notices::model::{Control, Owner},
    view_locations::Side,
};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, UniformListScrollHandle, point,
};
use gpui_kit::component::input::{GutterColumn, InputHitArea};

const ROW: f32 = 22.;
const TREE: &str = "workbench.view.extension.woods";
const WATCH: &str = "workbench.debug.watchExpressionsView";
const FOLDS: &str = "one
    two
        three
    four
        five
six
    seven
end
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("pointing");
    for name in [
        "a.txt",
        "b.txt",
        "deep/in/c.txt",
        "deep/d.txt",
        "wide/e.txt",
    ] {
        let path = base.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("needle of {name}\n")).unwrap();
    }
    fs::write(base.join("folds.txt"), FOLDS).unwrap();
    let text = r#"{"folders":[{"path":"."}]}"#;
    fs::write(base.join("first.code-workspace"), text).unwrap();
    fs::write(base.join("other.code-workspace"), text).unwrap();
    let extension = root.with_file_name("pointing-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"woods","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "configuration":{"title":"Woods","properties":{"woods.names":{
            "type":"array","items":{"type":"string"},"default":["oak","elm","ash"],
            "description":"Names of trees."}}},
          "viewsContainers":{"activitybar":[{"id":"woods","title":"Woods","icon":"$(package)"}]},
          "views":{"woods":[{"id":"woods.list","name":"Woods"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, workspace, TreeItem, Uri } = require('vscode');
exports.activate = context => {
  const rows = { folder: ['inner', 'a.txt'], inner: ['b.txt'] };
  const file = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
  context.subscriptions.push(window.createTreeView('woods.list', {
    treeDataProvider: {
      getChildren: name => name ? rows[name] : ['folder', 'plain'],
      getTreeItem: name => {
        const item = Object.assign(new TreeItem(name, rows[name] ? 1 : 0), { id: name });
        if (name.endsWith('.txt')) {
          item.resourceUri = file(name);
          item.command = { command: 'vscode.open', title: 'Open', arguments: [file(name)] };
        }
        return item;
      },
    },
    dragAndDropController: {
      dragMimeTypes: [], dropMimeTypes: ['text/uri-list'],
      async handleDrop(target, transfer) {
        const text = await transfer.get('text/uri-list')?.asString();
        window.showInformationMessage(target + ' got ' + text?.split('/').pop());
      },
    },
  }));
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

/// The rows of Explorer below each other.
fn rows(app: &Workbench) -> String {
    let rows = app.workspace.rows().iter();
    let names = rows.map(|row| format!("{}{}", " ".repeat(row.depth), name(&row.path)));
    names.collect::<Vec<_>>().join(",")
}

/// The editors. A star marks the one that is used, and a question mark the
/// one that goes away with the next.
fn editors(app: &Workbench) -> String {
    let groups = (0..app.groups.len()).map(|group| {
        let names = app.groups.indices(group).iter().map(|&ix| {
            let star = if ix == app.active { "*" } else { "" };
            let mark = if app.groups.is_preview(ix) { "?" } else { "" };
            format!("{}{mark}{star}", app.tab_name(ix).trim_end_matches(".txt"))
        });
        names.collect::<Vec<_>>().join(" ")
    });
    groups.collect::<Vec<_>>().join(" | ")
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = root.with_file_name("pointing");
    let (left, middle) = (MouseButton::Left, MouseButton::Middle);
    let (none, alt) = (Modifiers::default(), Modifiers::alt());
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    macro_rules! in_window {
        ($run:expr) => {{
            let done = view.downgrade().update_in(cx, $run).unwrap();
            draw(cx, "");
            draw(cx, "");
            done
        }};
    }
    macro_rules! shows {
        ($editors:expr) => {
            assert_eq!(view.read_with(cx, |app, _| editors(app)), $editors)
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| {
                view.update(cx, |app, cx| app.command(&Cmd(id), w, cx));
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let to = |cx: &mut AsyncApp, position: Point<Pixels>, pressed_button| {
        let event = MouseMoveEvent {
            position,
            pressed_button,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let down = |cx: &mut AsyncApp, position, button, modifiers, click_count| {
        let event = MouseDownEvent {
            position,
            button,
            modifiers,
            click_count,
            first_mouse: false,
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let up = |cx: &mut AsyncApp, position, button, modifiers, click_count| {
        let event = MouseUpEvent {
            position,
            button,
            modifiers,
            click_count,
        };
        send(cx, PlatformInput::MouseUp(event));
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>, button, modifiers| {
        to(cx, position, None);
        down(cx, position, button, modifiers, 1);
        up(cx, position, button, modifiers, 1);
    };
    let twice = |cx: &mut AsyncApp, position: Point<Pixels>| {
        click(cx, position, left, none);
        down(cx, position, left, none, 2);
        up(cx, position, left, none, 2);
    };
    // Take something and hold it over another place.
    let take = |cx: &mut AsyncApp, from: Point<Pixels>| {
        to(cx, from, None);
        down(cx, from, left, none, 1);
    };
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, end: Point<Pixels>| {
        take(cx, from);
        to(cx, from + point(px(6.), px(2.)), Some(left));
        to(cx, end - point(px(3.), px(2.)), Some(left));
        to(cx, end, Some(left));
        assert!(cx.update(|cx| cx.has_active_drag()));
    };
    let release = |cx: &mut AsyncApp, position: Point<Pixels>| {
        up(cx, position, left, none, 1);
        assert!(!cx.update(|cx| cx.has_active_drag()));
        draw(cx, "");
    };
    let row = |cx: &mut AsyncApp, list: UniformListScrollHandle, ix: usize| {
        draw(cx, "");
        cx.update(|_| {
            let base = &list.0.borrow().base_handle;
            let top = base.bounds().origin + base.offset();
            top + point(px(90.), px(ROW * (ix as f32 + 0.5)))
        })
    };
    let file = |cx: &mut AsyncApp, path: &str| {
        let (list, ix) = view.read_with(cx, |app, _| {
            let ix = app.workspace.position(&base.join(path));
            let ix = ix.unwrap_or_else(|| panic!("{path} in {}", rows(app)));
            (app.tree_scroll.clone(), ix)
        });
        row(cx, list, ix)
    };
    let part = |cx: &mut AsyncApp, name: &str| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let all = app.view_locations.panes.bounds.borrow();
            *all.get(name).unwrap_or_else(|| panic!("{name}"))
        })
    };
    let layout = |cx: &mut AsyncApp| {
        let layout = handle.update(cx, |_, w, cx| view.read(cx).panel_layout(w));
        layout.unwrap()
    };
    // A place in the whole editor area, below its first tab bar.
    let editor = |cx: &mut AsyncApp, x: f32, y: f32| {
        let layout = layout(cx);
        let ([left, top], [width, height]) = (layout.origin, layout.editor);
        point(px(left + width * x), px(top + 35. + (height - 35.) * y))
    };
    let whole = handle.update(cx, |_, w, _| w.viewport_size()).unwrap();
    let high = f32::from(whole.height);
    let pause = async |cx: &mut AsyncApp, millis: u64| {
        let time = Duration::from_millis(millis);
        cx.background_executor().timer(time).await;
        draw(cx, "");
    };

    // The folder has two workspace files. A message offers them.
    let asked = |app: &Workbench| app.notices.list.owned(Owner::Workspaces).is_some();
    wait_for!(|app: &Workbench, _: &App| asked(app) && app.stack_named(TREE).is_some());
    draw(cx, "pointing-workspaces");
    let id = view.read_with(cx, |app, _| {
        let id = app.notices.list.owned(Owner::Workspaces).unwrap();
        let text = &app.notices.list.get(id).unwrap().text;
        assert_eq!(
            text.shown,
            "This folder contains multiple workspace files. Do you want to open one? Learn more"
        );
        id
    });
    in_window!(|app, w, cx| app.use_control(id, Control::Button(0), w, cx));
    draw(cx, "pointing-workspace-list");
    view.read_with(cx, |app, _| {
        assert!(matches!(&app.picker, Some(Picker::Workspaces(files)) if files.len() == 2));
        assert!(!asked(app));
    });
    in_window!(|app, w, cx| {
        app.dismiss(w, cx);
        app.hide_found_workspaces(cx);
        app.find_workspaces(true, w, cx);
    });
    pause(cx, 300).await;
    assert!(!view.read_with(cx, |app, _| asked(app)));

    // The edge of the side bar stops at the smallest width, closes the side
    // bar, and opens it again.
    run(cx, "explorer");
    let open = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            [Side::Primary, Side::Secondary, Side::Panel].map(|side| app.side_open(side))
        })
    };
    let width = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.sidebar_width);
    let before = width(cx);
    let rail = layout(cx).origin[0] - before;
    let y = px(high * 0.5);
    take(cx, point(px(rail + before - 2.), y));
    to(cx, point(px(rail + 100.), y), Some(left));
    assert_eq!((open(cx)[0], width(cx)), (true, 155.));
    to(cx, point(px(rail + 40.), y), Some(left));
    draw(cx, "pointing-closed");
    assert!(!open(cx)[0]);
    to(cx, point(px(rail + 200.), y), Some(left));
    assert_eq!((open(cx)[0], width(cx)), (true, 200.));
    to(cx, point(px(rail + 40.), y), Some(left));
    up(cx, point(px(rail + 40.), y), left, none, 1);
    // It is as wide as before when something opens it.
    assert_eq!((open(cx)[0], width(cx)), (false, before));
    take(cx, point(px(rail), y));
    to(cx, point(px(rail + 220.), y), Some(left));
    up(cx, point(px(rail + 220.), y), left, none, 1);
    assert_eq!((open(cx)[0], width(cx)), (true, 220.));
    twice(cx, point(px(rail + 218.), y));
    assert_eq!(width(cx), 300.);
    // Two clicks beside the files would start a new one.
    assert!(view.read_with(cx, |app, _| app.explorer.edit.is_none()));

    // The same for the panel, whose double click gives it 40% of the window.
    let tall = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.bottom_height);
    in_window!(|app, _, cx| {
        app.open_side(Side::Panel, true);
        app.sync_panels();
        cx.notify();
    });
    let area = layout(cx);
    let x = px(area.origin[0] + area.editor[0] * 0.5);
    let edge = area.origin[1] + area.editor[1];
    let bottom = edge + area.panel[1];
    twice(cx, point(x, px(edge + 2.)));
    assert!((tall(cx) - high * 0.4).abs() < 1., "{}", tall(cx));
    draw(cx, "pointing-panel");
    let area = layout(cx);
    let edge = area.origin[1] + area.editor[1];
    take(cx, point(x, px(edge + 2.)));
    to(cx, point(x, px(bottom - 10.)), Some(left));
    up(cx, point(x, px(bottom - 10.)), left, none, 1);
    assert!(!open(cx)[2]);
    take(cx, point(x, px(bottom)));
    to(cx, point(x, px(bottom - 180.)), Some(left));
    up(cx, point(x, px(bottom - 180.)), left, none, 1);
    draw(cx, "pointing-opened");
    assert!(open(cx)[2] && (tall(cx) - 180.).abs() < 2., "{}", tall(cx));
    in_window!(|app, _, cx| {
        app.open_side(Side::Panel, false);
        app.open_side(Side::Secondary, false);
        cx.notify();
    });

    // A view that is dragged to the end of the editors opens what is closed.
    run(cx, "debug.view");
    let head = part(cx, &format!("head-{WATCH}")).center();
    let end = editor(cx, 0.5, 0.97);
    drag(cx, head, end);
    assert!(!open(cx)[2]);
    pause(cx, 350).await;
    assert!(open(cx)[2]);
    let end = editor(cx, 0.98, 0.4);
    to(cx, end, Some(left));
    pause(cx, 350).await;
    draw(cx, "pointing-carried");
    assert_eq!(open(cx), [true; 3]);
    let end = editor(cx, 0.5, 0.5);
    to(cx, end, Some(left));
    release(cx, end);
    in_window!(|app, _, cx| {
        app.open_side(Side::Panel, false);
        app.open_side(Side::Secondary, false);
        cx.notify();
    });

    // Expressions change places.
    in_window!(|app, _, cx| {
        for name in ["first", "second", "third"] {
            app.add_watch(name, cx);
        }
    });
    let watched = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.debug.shown_values(Pane::Watch).into_iter();
            rows.map(|row| row.item.name.clone())
                .collect::<Vec<_>>()
                .join(" ")
        })
    };
    assert_eq!(watched(cx), "first second third");
    let head = part(cx, &format!("head-{WATCH}"));
    let place = |row: f32| point(head.left() + px(60.), head.bottom() + px(ROW * row));
    drag(cx, place(0.5), place(2.8));
    draw(cx, "pointing-watch");
    release(cx, place(2.8));
    assert_eq!(watched(cx), "second third first");
    drag(cx, place(1.5), place(0.2));
    release(cx, place(0.2));
    assert_eq!(watched(cx), "third second first");

    // The middle button opens files for good and leaves the keyboard in the
    // list. Alt takes all folders in a folder.
    run(cx, "explorer");
    let end = file(cx, "a.txt");
    click(cx, end, left, none);
    shows!("a?*");
    let end = file(cx, "b.txt");
    click(cx, end, middle, none);
    wait_for!(|app: &Workbench, _: &App| editors(app) == "a? b*");
    let focused = in_window!(|app, w, _| app.explorer.focus.is_focused(w));
    assert!(focused);
    draw(cx, "pointing-middle");
    let shown = |cx: &mut AsyncApp| view.read_with(cx, |app, _| rows(app));
    let end = file(cx, "deep");
    click(cx, end, left, alt);
    assert!(shown(cx).starts_with("deep, in, d.txt,"), "{}", shown(cx));
    let inner = file(cx, "deep/in");
    click(cx, inner, left, none);
    let all = shown(cx);
    assert!(all.starts_with("deep, in,  c.txt, d.txt,"), "{all}");
    click(cx, end, left, alt);
    assert!(shown(cx).starts_with("deep,wide,"), "{}", shown(cx));
    click(cx, end, left, alt);
    assert_eq!(shown(cx), all);

    // The same in Search, and a match opens for good.
    in_window!(|app, w, cx| {
        app.write_preference(false, "search.defaultViewMode", json!("tree"), cx)
            .unwrap();
        app.apply_settings(cx);
        app.search_in_view("needle".into(), None, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| !app.search.searching && app.search.matches.len() == 5);
    let found = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.found.results.rows().iter();
            rows.map(|row| row.depth.to_string()).collect::<String>()
        })
    };
    draw(cx, "");
    let list = view.read_with(cx, |app, _| app.found.scroll.clone());
    let open_rows = found(cx);
    let end = row(cx, list.clone(), 0);
    click(cx, end, left, alt);
    let closed = found(cx);
    assert!(closed.len() + 3 < open_rows.len(), "{open_rows} {closed}");
    click(cx, end, left, alt);
    assert_eq!(found(cx), open_rows);
    draw(cx, "pointing-search");

    // In Quick Open the list stays.
    in_window!(|app, w, cx| app.quick_open("folds", w, cx));
    let first = |app: &Workbench| {
        app.choices
            .first()
            .is_some_and(|row| row.title == "folds.txt")
    };
    wait_for!(|app: &Workbench, _: &App| first(app));
    draw(cx, "pointing-quick");
    let list = view.read_with(cx, |app, _| app.choice_scroll.clone());
    let end = row(cx, list, 0);
    click(cx, end, middle, none);
    assert!(view.read_with(cx, |app, _| app.picker.is_some()));
    wait_for!(|app: &Workbench, _: &App| editors(app).contains("folds"));
    in_window!(|app, w, cx| app.dismiss(w, cx));

    // Arrows beside folded lines.
    in_window!(|app, w, cx| app.open_file(&base.join("folds.txt"), None, w, cx));
    let state = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    let folds = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            let state = state.read(cx);
            let folds = state.display_map().folded_ranges();
            let folds = folds.iter().map(|fold| fold.start_line.to_string());
            (state.fold_candidates().len(), folds.collect::<String>())
        })
    };
    for _ in 0..50 {
        if folds(cx).0 == 4 {
            break;
        }
        pause(cx, 40).await;
    }
    assert_eq!(folds(cx), (4, String::new()));
    let arrow = |cx: &mut AsyncApp, line: usize| {
        draw(cx, "");
        let area = layout(cx);
        cx.update(|cx| {
            let state = state.read(cx);
            let [left, top] = area.origin;
            let mut places = (0..100).flat_map(|y| (0..60).map(move |x| [x, y]));
            let is_arrow = |at: Point<Pixels>| {
                let hit = state.hit_test(at)?;
                let InputHitArea::Gutter { column, .. } = hit.area else {
                    return None;
                };
                (column == Some(GutterColumn::FoldIcons) && hit.row == Some(line)).then_some(at)
            };
            places
                .find_map(|[x, y]| {
                    let at = [left + 2. * x as f32, top + 4. * y as f32];
                    is_arrow(point(px(at[0]), px(at[1])))
                })
                .map(|at| at + point(px(4.), px(4.)))
                .expect("an arrow")
        })
    };
    let first = arrow(cx, 0);
    click(cx, first, middle, none);
    assert_eq!(folds(cx).1, "13");
    draw(cx, "pointing-folds");
    click(cx, first, left, Modifiers::shift());
    assert_eq!(folds(cx).1, "013");
    click(cx, first, left, Modifiers::shift());
    assert_eq!(folds(cx).1, "");
    let second = arrow(cx, 1);
    click(cx, second, left, alt);
    assert_eq!(folds(cx).1, "35");
    click(cx, second, left, none);
    assert_eq!(folds(cx).1, "135");
    run(cx, "workbench.action.closeAllEditors");
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());

    // A tree of an extension: rows with all in them, files for good, and
    // files that go to an editor or come from other lists.
    in_window!(|app, w, cx| app.show_stack(TREE, w, cx));
    let count = |app: &Workbench| app.trees.first().map_or(0, |(tree, _)| tree.rows.len());
    wait_for!(|app: &Workbench, _: &App| count(app) == 2);
    let tree = view.read_with(cx, |app, _| app.trees[0].1.clone());
    let end = row(cx, tree.clone(), 0);
    click(cx, end, left, none);
    wait_for!(|app: &Workbench, _: &App| count(app) == 4);
    let end = row(cx, tree.clone(), 1);
    click(cx, end, left, none);
    wait_for!(|app: &Workbench, _: &App| count(app) == 5);
    for rows in [2, 5] {
        let end = row(cx, tree.clone(), 0);
        click(cx, end, left, alt);
        wait_for!(|app: &Workbench, _: &App| count(app) == rows);
    }
    let end = row(cx, tree.clone(), 2);
    click(cx, end, left, none);
    wait_for!(|app: &Workbench, _: &App| editors(app) == "b?*");
    let end = row(cx, tree.clone(), 3);
    click(cx, end, middle, none);
    wait_for!(|app: &Workbench, _: &App| editors(app) == "b? a*");
    let (from, end) = (row(cx, tree.clone(), 3), editor(cx, 0.97, 0.5));
    drag(cx, from, end);
    draw(cx, "pointing-tree-out");
    release(cx, end);
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 2);
    shows!("b? a | a*");
    let from = view.read_with(cx, |app, _| {
        app.groups.scroll(0).bounds_for_item(0).unwrap().center()
    });
    let end = row(cx, tree.clone(), 4);
    drag(cx, from, end);
    draw(cx, "pointing-tree-in");
    release(cx, end);
    let told = |app: &Workbench, text: &str| app.toast.as_ref().is_some_and(|(_, t)| t == text);
    wait_for!(|app: &Workbench, _: &App| told(app, "plain got b.txt"));

    // Entries of a list setting.
    in_window!(|app, w, cx| app.show_settings(Some("@id:woods.names"), w, cx));
    in_window!(|app, w, cx| {
        let Tab::Settings(page) = &app.tabs[app.active] else {
            panic!()
        };
        w.focus(&page.focus, cx);
    });
    key(cx, "enter");
    let entries = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let Tab::Settings(page) = &app.tabs[app.active] else {
                panic!()
            };
            let draft = page.draft.as_ref().unwrap();
            let rows = draft.collection.as_ref().unwrap().rows(&draft.item).0;
            let names = rows.iter().map(|row| match &row.value {
                Some(Value::String(name)) => name.clone(),
                other => panic!("{other:?}"),
            });
            names.collect::<Vec<_>>().join(" ")
        })
    };
    assert_eq!(entries(cx), "oak elm ash");
    let (from, end) = (part(cx, "entry-0"), part(cx, "entry-2").center());
    let from = from.origin + point(px(20.), from.size.height / 2.);
    drag(cx, from, end);
    draw(cx, "pointing-entry");
    release(cx, end);
    assert_eq!(entries(cx), "elm ash oak");
    draw(cx, "pointing-end");
    println!(
        "Verified edges that close and open the side bar and the panel, their double clicks, other buttons and keys of the mouse in lists and beside folds, watched expressions and entries of a list that change places, files between a tree and editors, and workspace files in a folder."
    );
}
