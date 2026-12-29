//! Whole groups, files and rows of lists that are dragged, what opens while a
//! drag waits above it, and clicks where no editor is.
use super::{answers, editor_windows_probe::picture, *};
use crate::workbench::{view::pointer::place_in, view_locations::Side};
use gpui::{
    AnyWindowHandle, AsyncApp, ExternalPaths, FileDropEvent, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point,
    UniformListScrollHandle, point,
};
use source_control::git_fixture;

const ROW: f32 = 22.;
const SEARCH: &str = "workbench.view.search";
const TREE: &str = "workbench.view.extension.crates";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("dragging");
    let (first, second) = (base.join("first"), base.join("second"));
    fs::create_dir_all(first.join("deep")).unwrap();
    fs::create_dir_all(first.join("many")).unwrap();
    fs::create_dir_all(base.join("outside/other")).unwrap();
    fs::create_dir_all(&second).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "deep/inside.txt"] {
        fs::write(first.join(name), format!("one\nneedle of {name}\n")).unwrap();
    }
    for number in 10..60 {
        fs::write(first.join(format!("many/file{number}.txt")), "").unwrap();
    }
    fs::write(second.join("e.txt"), "needle\n").unwrap();
    for name in ["f.txt", "g.txt", "other/h.txt"] {
        fs::write(base.join("outside").join(name), "from outside\n").unwrap();
    }
    git_fixture::run(&second, &["init", "--template=", "-b", "main"]);
    let extension = root.with_file_name("dragging-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"crates","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "viewsContainers":{"activitybar":[{"id":"crates","title":"Crates","icon":"$(package)"}]},
          "views":{"crates":[{"id":"crates.list","name":"Crates"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { languages, window, workspace, Diagnostic, Range, TreeItem, Uri } = require('vscode');
exports.activate = context => {
  const rows = { crate: ['apple', 'pear'] };
  context.subscriptions.push(window.createTreeView('crates.list', {
    treeDataProvider: {
      getChildren: name => name ? rows[name] : ['crate', 'plum'],
      getTreeItem: name => Object.assign(new TreeItem(name, rows[name] ? 1 : 0), { id: name }),
    },
    dragAndDropController: { dragMimeTypes: ['text/plain'], dropMimeTypes: ['text/plain', 'files'], handleDrag() {}, handleDrop() {} },
  }));
  const first = workspace.workspaceFolders.find(folder => folder.name === 'first');
  const found = languages.createDiagnosticCollection('crates');
  found.set(Uri.joinPath(first.uri, 'b.txt'), [new Diagnostic(new Range(1, 0, 1, 6), 'A needle')]);
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![first, second]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

/// The editors of each group. A star marks the active one of a group, and two
/// of them the one that is used.
fn editors(app: &Workbench) -> String {
    let groups = (0..app.groups.len()).map(|group| {
        let names = app.groups.indices(group).iter().map(|&ix| {
            let star = match app.groups.selected(group) == Some(ix) {
                true if ix == app.active => "**",
                true => "*",
                false => "",
            };
            format!("{}{star}", app.tab_name(ix).trim_end_matches(".txt"))
        });
        names.collect::<Vec<_>>().join(" ")
    });
    groups.collect::<Vec<_>>().join(" | ")
}

fn rows(app: &Workbench) -> String {
    let rows = app.workspace.rows().iter();
    let names = rows.map(|row| format!("{}{}", " ".repeat(row.depth), name(&row.path)));
    names.collect::<Vec<_>>().join(",")
}

fn copying() -> Modifiers {
    match cfg!(target_os = "macos") {
        true => Modifiers::alt(),
        false => Modifiers::control(),
    }
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    let time = Duration::from_millis(millis);
    cx.background_executor().timer(time).await;
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = root.with_file_name("dragging");
    let first = base.join("first");
    let left = MouseButton::Left;
    cx.update(answers::install);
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
    // Windows sends timers last, so a drag that has left the window ends late on
    // a busy computer, and would end the next one, too.
    macro_rules! ends_outside {
        () => {
            wait_for!(|_: &Workbench, _: &App| !system_drag::is_out())
        };
    }
    macro_rules! shows {
        ($editors:expr) => {
            assert_eq!(view.read_with(cx, |app, _| editors(app)), $editors)
        };
    }
    // Windows can give the keyboard back to the first window at any time, because
    // those of the checks are behind all others.
    macro_rules! shows_in_two_windows {
        ($editors:expr) => {
            assert_eq!(
                view.read_with(cx, |app, _| editors(app).replace("**", "*")),
                $editors
            )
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
    let to = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseMoveEvent {
            position,
            pressed_button: Some(left),
            modifiers,
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>, button, click_count: usize| {
        let modifiers = Modifiers::default();
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button,
                modifiers,
                click_count,
                first_mouse: false,
            }),
        );
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button,
                modifiers,
                click_count,
            }),
        );
    };
    let twice = |cx: &mut AsyncApp, position: Point<Pixels>| {
        click(cx, position, left, 1);
        click(cx, position, left, 2);
    };
    // Take something and hold it over another place.
    let drag =
        |cx: &mut AsyncApp, from: Point<Pixels>, end: Point<Pixels>, modifiers: Modifiers| {
            send(
                cx,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: from,
                    ..Default::default()
                }),
            );
            send(
                cx,
                PlatformInput::MouseDown(MouseDownEvent {
                    position: from,
                    button: left,
                    click_count: 1,
                    ..Default::default()
                }),
            );
            to(cx, from + point(px(6.), px(2.)), modifiers);
            to(cx, end - point(px(3.), px(2.)), modifiers);
            to(cx, end, modifiers);
            assert!(cx.update(|cx| cx.has_active_drag()));
        };
    let release = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseUpEvent {
            position,
            button: left,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(event));
        assert!(!cx.update(|cx| cx.has_active_drag()));
        draw(cx, "");
    };
    let none = Modifiers::default();
    // Where a row of a list is, from its top to its bottom.
    let row = |cx: &mut AsyncApp, list: UniformListScrollHandle, ix: usize, part: f32| {
        draw(cx, "");
        cx.update(|_| {
            let base = &list.0.borrow().base_handle;
            let top = base.bounds().origin + base.offset();
            top + point(px(90.), px(ROW * (ix as f32 + part)))
        })
    };
    let file = |cx: &mut AsyncApp, path: &str, part: f32| {
        let (list, ix) = view.read_with(cx, |app, _| {
            let ix = app.workspace.position(&base.join(path));
            (
                app.tree_scroll.clone(),
                ix.unwrap_or_else(|| panic!("{path} in {}", rows(app))),
            )
        });
        row(cx, list, ix, part)
    };
    let tab = |cx: &mut AsyncApp, group: usize, slot: usize, part: f32| {
        view.read_with(cx, |app, _| {
            let area = app.groups.scroll(group).bounds_for_item(slot).unwrap();
            point(area.left() + area.size.width * part, area.center().y)
        })
    };
    // The empty end of a tab bar.
    let space = |cx: &mut AsyncApp, group: usize| {
        view.read_with(cx, |app, _| {
            let area = app.groups.scroll(group).bounds();
            point(area.right() - px(12.), area.center().y)
        })
    };
    // A place in the whole editor area, below its first tab bar.
    let editor = |cx: &mut AsyncApp, x: f32, y: f32| {
        let layout = handle.update(cx, |_, w, cx| view.read(cx).panel_layout(w));
        let layout = layout.unwrap();
        let ([left, top], [width, height]) = (layout.origin, layout.editor);
        point(px(left + width * x), px(top + 35. + (height - 35.) * y))
    };
    let icon = |cx: &mut AsyncApp, id: &str| -> Point<Pixels> {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let all = app.view_locations.panes.bounds.borrow();
            all.get(&format!("bar-{id}"))
                .unwrap_or_else(|| panic!("{id}"))
                .center()
        })
    };
    let outside =
        |cx: &mut AsyncApp, names: &[&str], position: Point<Pixels>, name: &str, drops: bool| {
            let paths = names.iter().map(|name| base.join("outside").join(name));
            let paths = ExternalPaths(paths.collect());
            send(
                cx,
                PlatformInput::FileDrop(FileDropEvent::Entered { position, paths }),
            );
            for _ in 0..2 {
                send(
                    cx,
                    PlatformInput::FileDrop(FileDropEvent::Pending { position }),
                );
            }
            draw(cx, name);
            let end = match drops {
                true => FileDropEvent::Submit { position },
                false => FileDropEvent::Exited,
            };
            send(cx, PlatformInput::FileDrop(end));
            draw(cx, "");
        };

    wait_for!(|app: &Workbench, _: &App| app.stack_named(TREE).is_some());
    wait_for!(|app: &Workbench, _: &App| app.problems.len() == 1);
    run(cx, "explorer");
    view.read_with(cx, |app, _| {
        assert_eq!(
            rows(app),
            "first, deep, many, a.txt, b.txt, c.txt, d.txt,second, e.txt"
        );
    });

    // A double click on the start page makes a file, but not on its texts.
    let place = editor(cx, 0.5, 0.5);
    twice(cx, place);
    shows!("");
    let place = editor(cx, 0.02, 0.02);
    twice(cx, place);
    shows!("Untitled-1**");
    run(cx, "close");
    draw(cx, "dragging-start");

    // Files go to the start page and between tabs, and the first one shows.
    let (from, end) = (file(cx, "first/a.txt", 0.5), editor(cx, 0.5, 0.5));
    drag(cx, from, end, none);
    draw(cx, "dragging-on-start");
    release(cx, end, none);
    shows!("a**");
    let (from, end) = (file(cx, "first/b.txt", 0.5), space(cx, 0));
    drag(cx, from, end, none);
    draw(cx, "dragging-tabs-end");
    release(cx, end, none);
    shows!("a b**");
    let end = tab(cx, 0, 1, 0.2);
    outside(cx, &["f.txt", "g.txt"], end, "dragging-tab", true);
    shows!("a f** g b");
    // An open file only moves.
    let (from, end) = (file(cx, "first/a.txt", 0.5), tab(cx, 0, 2, 0.8));
    drag(cx, from, end, none);
    release(cx, end, none);
    shows!("f g a** b");

    // The editor of a tab shows while a drag waits there.
    let (from, end) = (file(cx, "first/c.txt", 0.5), tab(cx, 0, 0, 0.5));
    drag(cx, from, end, none);
    shows!("f g a** b");
    wait_for!(|app: &Workbench, _: &App| editors(app) == "f** g a b");
    draw(cx, "");
    // An icon shows its view, and a closed folder what is in it.
    let end = icon(cx, SEARCH);
    to(cx, end, none);
    let side = |app: &Workbench| app.shown_place(Side::Primary);
    assert_ne!(
        view.read_with(cx, |app, _| side(app)).as_deref(),
        Some(SEARCH)
    );
    wait_for!(|app: &Workbench, _: &App| side(app).as_deref() == Some(SEARCH));
    draw(cx, "dragging-icon");
    let explorer = "workbench.view.explorer";
    let end = icon(cx, explorer);
    to(cx, end, none);
    wait_for!(|app: &Workbench, _: &App| side(app).as_deref() == Some(explorer));
    draw(cx, "");
    let end = file(cx, "first/deep", 0.5);
    to(cx, end, none);
    wait_for!(|app: &Workbench, _: &App| rows(app).contains(" deep,  inside.txt"));
    draw(cx, "dragging-folder");

    // A long list scrolls while the mouse is near its end.
    let end = file(cx, "first/many", 0.5);
    to(cx, end, none);
    wait_for!(|app: &Workbench, _: &App| rows(app).contains("file59.txt"));
    draw(cx, "");
    let list = view.read_with(cx, |app, _| app.tree_scroll.clone());
    let offset =
        |cx: &mut AsyncApp| cx.update(|_| f32::from(list.0.borrow().base_handle.offset().y));
    let area = cx.update(|_| list.0.borrow().base_handle.bounds());
    let end = point(area.left() + px(90.), area.bottom() - px(4.));
    assert_eq!(offset(cx), 0.);
    to(cx, end, none);
    for _ in 0..60 {
        draw(cx, "");
    }
    let below = offset(cx);
    assert!(below < -200., "{below}");
    let end = point(end.x, area.top() + px(2.));
    to(cx, end, none);
    for _ in 0..80 {
        draw(cx, "");
    }
    assert_eq!(offset(cx), 0.);
    let end = icon(cx, "workbench.view.explorer");
    to(cx, end, none);
    release(cx, end, none);
    shows!("f** g a b");
    in_window!(|app, _, cx| {
        app.workspace.toggle(&first.join("many"));
        cx.notify();
    });

    // Narrow groups have free space beside their tabs then.
    in_window!(|app, w, cx| {
        for name in ["g.txt", "b.txt"] {
            let ix = (0..app.tabs.len())
                .find(|&ix| app.tab_name(ix) == name)
                .unwrap();
            app.close(ix, w, cx);
        }
    });
    shows!("f** a");

    // A whole group moves with the end of its tab bar.
    let (from, end) = (file(cx, "first/c.txt", 0.5), editor(cx, 0.97, 0.5));
    drag(cx, from, end, none);
    release(cx, end, none);
    shows!("f* a | c**");
    let (from, end) = (space(cx, 0), editor(cx, 0.88, 0.5));
    drag(cx, from, end, none);
    draw(cx, "dragging-group-side");
    release(cx, end, none);
    shows!("c* | f** a");
    let (from, end) = (space(cx, 1), tab(cx, 0, 0, 0.2));
    drag(cx, from, end, none);
    draw(cx, "dragging-group-tabs");
    release(cx, end, none);
    shows!("f** a c");
    let (from, end) = (space(cx, 0), editor(cx, 0.9, 0.5));
    drag(cx, from, end, none);
    draw(cx, "dragging-group-self");
    release(cx, end, none);
    shows!("f** a c");
    drag(cx, from, end, copying());
    draw(cx, "dragging-group-copy");
    release(cx, end, copying());
    shows!("f* a c | f** a c");
    let (from, end) = (space(cx, 1), editor(cx, 0.25, 0.5));
    drag(cx, from, end, none);
    draw(cx, "dragging-group-middle");
    release(cx, end, none);
    shows!("f** a c");

    // The only title of a group moves it too.
    let set = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let (from, end) = (file(cx, "first/d.txt", 0.5), editor(cx, 0.97, 0.5));
    drag(cx, from, end, none);
    release(cx, end, none);
    shows!("f* a c | d**");
    set(cx, "workbench.editor.showTabs", json!("single"));
    let from = editor(cx, 0.7, 0.) - point(px(0.), px(17.));
    let end = editor(cx, 0.1, 0.5);
    drag(cx, from, end, none);
    draw(cx, "dragging-title");
    release(cx, end, none);
    shows!("d** | f* a c");
    set(cx, "workbench.editor.showTabs", json!("multiple"));

    // Outside of the window, a group gets one of its own.
    let from = space(cx, 1);
    let full = handle.update(cx, |_, w, _| w.viewport_size()).unwrap();
    let away = point(full.width + px(150.), px(60.));
    drag(cx, from, away, none);
    release(cx, away, none);
    ends_outside!();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    shows_in_two_windows!("d* | f* a c");
    let (other, _) = view.read_with(cx, |app, _| app.text_window().unwrap());
    picture(cx, other, "");
    picture(cx, other, "dragging-window");
    in_window!(|app, w, cx| app.turn_home(w, cx));
    let resize = async |cx: &mut AsyncApp, window: AnyWindowHandle, to: [f32; 2]| {
        let to = gpui::size(px(to[0]), px(to[1]));
        window.update(cx, |_, w, _| w.resize(to)).unwrap();
        for _ in 0..100 {
            let now = window.update(cx, |_, w, _| w.viewport_size()).unwrap();
            if (now.width - to.width).abs() < px(1.) && (now.height - to.height).abs() < px(1.) {
                break;
            }
            pause(cx, 20).await;
        }
        for _ in 0..2 {
            draw(cx, "");
            picture(cx, other, "");
        }
    };
    // One of these places of a window that is not over the other one, as that
    // sees it.
    let free = |cx: &mut AsyncApp, places: Vec<Point<Pixels>>, own, over: AnyWindowHandle| {
        let room = over.update(cx, |_, w, _| w.viewport_size()).unwrap();
        let mut places = places.into_iter().map(|at| place_in(cx, own, at, over));
        places
            .find(|at| !gpui::Bounds::new(Point::default(), room).contains(at))
            .expect("the windows lie on each other")
    };
    let grid = |x: std::ops::Range<usize>| {
        x.flat_map(|x| (5..16).map(move |y| (x as f32 / 20., y as f32 / 20.)))
    };
    // Explorer's files go to that window.
    resize(cx, handle, [640., 420.]).await;
    let room = other.update(cx, |_, w, _| w.viewport_size()).unwrap();
    let places = grid(4..17).map(|(x, y)| point(room.width * x, room.height * y));
    let end = free(cx, places.collect(), other, handle);
    let from = file(cx, "first/d.txt", 0.5);
    drag(cx, from, end, none);
    picture(cx, other, "dragging-to-window");
    release(cx, end, none);
    ends_outside!();
    picture(cx, other, "");
    shows_in_two_windows!("d* | f d* a c");
    in_window!(|app, w, cx| app.turn_home(w, cx));
    // The group in the other window comes back by a drag there.
    resize(cx, handle, [full.width.into(), full.height.into()]).await;
    resize(cx, other, [640., 300.]).await;
    let position = space(cx, 1);
    let places = grid(8..13).map(|(x, y)| editor(cx, x, y)).collect();
    let target = free(cx, places, handle, other);
    let event = |cx: &mut AsyncApp, event: PlatformInput| {
        other
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
    };
    event(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: left,
            click_count: 1,
            ..Default::default()
        }),
    );
    for position in [
        position + point(px(6.), px(2.)),
        target - point(px(2.), px(2.)),
        target,
    ] {
        event(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(left),
                ..Default::default()
            }),
        );
    }
    draw(cx, "dragging-back");
    event(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            position: target,
            button: left,
            click_count: 1,
            ..Default::default()
        }),
    );
    draw(cx, "");
    ends_outside!();
    shows!("f d** a c");
    wait_for!(|app: &Workbench, _: &App| !app.auxiliary.busy());

    // A hint tells about Shift while a file is above a text.
    let place = editor(cx, 0.5, 0.5);
    outside(cx, &["f.txt"], place, "dragging-hint", false);
    shows!("f d** a c");

    // Rows of other lists open their file at the place that they show.
    let selection = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].text().unwrap();
            let (start, end) = doc.selection;
            [start.line, start.character, end.line, end.character]
        })
    };
    in_window!(|app, w, cx| app.search_in_view("needle".into(), None, w, cx));
    wait_for!(|app: &Workbench, _: &App| !app.search.searching && app.search.matches.len() > 4);
    draw(cx, "");
    let (list, ix) = view.read_with(cx, |app, _| {
        let hits = &app.search.matches;
        let mut rows = app.found.results.rows().iter();
        let ix = rows.position(|row| {
            row.item == search::results::Item::Hit && hits[row.hits.start].path.ends_with("a.txt")
        });
        (app.found.scroll.clone(), ix.unwrap())
    });
    let (from, end) = (row(cx, list, ix, 0.5), editor(cx, 0.97, 0.5));
    drag(cx, from, end, none);
    draw(cx, "dragging-match");
    release(cx, end, none);
    shows!("f d* a c | a**");
    assert_eq!(selection(cx), [1, 0, 1, 6]);
    run(cx, crate::workbench::problems::VIEW);
    let list = view.read_with(cx, |app, _| app.problem_view.scroll.clone());
    let (from, end) = (row(cx, list, 1, 0.5), tab(cx, 1, 0, 0.8));
    drag(cx, from, end, none);
    draw(cx, "dragging-problem");
    release(cx, end, none);
    shows!("f d* a c | a b**");
    assert_eq!(selection(cx), [1, 0, 1, 6]);
    run(cx, "scm");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 1);
    draw(cx, "");
    let (list, ix) = view.read_with(cx, |app, _| {
        let mut rows = app.changes.rows.iter();
        let ix = rows.position(|row| matches!(row.key, source_control::changes::Key::File(..)));
        (app.changes.scroll.clone(), ix.unwrap())
    });
    let (from, end) = (row(cx, list, ix, 0.5), tab(cx, 1, 0, 0.2));
    drag(cx, from, end, none);
    draw(cx, "dragging-change");
    release(cx, end, none);
    shows!("f d* a c | e** a b");

    // Parts of the breadcrumbs, here the file.
    let crumb = view.read_with(cx, |app, _| {
        let pane = app.crumbs.pane(1).unwrap();
        let at = 2 * (pane.parts.len() - 1);
        pane.scroll.bounds_for_item(at).unwrap().center()
    });
    let end = tab(cx, 0, 0, 0.2);
    drag(cx, crumb, end, none);
    draw(cx, "dragging-crumb");
    release(cx, end, none);
    shows!("e** f d a c | e* a b");

    // A closed row of a tree opens for files that the tree takes.
    in_window!(|app, w, cx| app.show_stack(TREE, w, cx));
    wait_for!(|app: &Workbench, _: &App| app.trees.iter().any(|(tree, _)| tree.rows.len() == 2));
    let list = view.read_with(cx, |app, _| app.trees[0].1.clone());
    let place = row(cx, list, 0, 0.5);
    let paths = ExternalPaths([base.join("outside/f.txt")].into_iter().collect());
    let position = place;
    send(
        cx,
        PlatformInput::FileDrop(FileDropEvent::Entered { position, paths }),
    );
    // Windows tells the place again and again, also while the mouse rests.
    for _ in 0..200 {
        send(
            cx,
            PlatformInput::FileDrop(FileDropEvent::Pending { position }),
        );
        if view.read_with(cx, |app, _| app.trees[0].0.rows.len()) == 4 {
            break;
        }
        pause(cx, 40).await;
    }
    assert_eq!(view.read_with(cx, |app, _| app.trees[0].0.rows.len()), 4);
    draw(cx, "dragging-tree");
    assert!(view.read_with(cx, |app, _| app.trees[0].0.selection.is_empty()));
    send(cx, PlatformInput::FileDrop(FileDropEvent::Exited));

    // In an empty group, a double click makes a file, and a middle click
    // closes the group.
    in_window!(|app, w, cx| {
        let made = app.groups.add_empty(1, editor_layout::Direction::Right);
        assert!(made);
        app.focus_group_at(2, w, cx);
    });
    let place = editor(cx, 0.9, 0.5);
    draw(cx, "dragging-empty");
    click(cx, place, MouseButton::Middle, 1);
    shows!("e** f d a c | e* a b");
    in_window!(|app, w, cx| {
        app.groups.add_empty(1, editor_layout::Direction::Right);
        app.focus_group_at(2, w, cx);
    });
    twice(cx, place);
    shows!("e* f d a c | e* a b | Untitled-2**");
    run(cx, "close");

    // The folders of the workspace change places after a question.
    run(cx, "explorer");
    let folders = |app: &Workbench| {
        let folders = app.workspace.project.folders.iter();
        folders
            .map(|folder| folder.name.clone())
            .collect::<Vec<_>>()
            .join(" ")
    };
    view.update(cx, |app, _| app.folder_changes.decisions.push_back(true));
    let (from, end) = (file(cx, "second", 0.5), file(cx, "first", 0.2));
    drag(cx, from, end, none);
    draw(cx, "dragging-root");
    release(cx, end, none);
    wait_for!(|app: &Workbench, _: &App| folders(app) == "second first");
    wait_for!(|app: &Workbench, _: &App| !app.folder_changes.pending);
    // Other rows take no folder of the workspace, but the space below them.
    let (from, end) = (file(cx, "second", 0.5), file(cx, "first/a.txt", 0.5));
    drag(cx, from, end, none);
    release(cx, end, none);
    assert!(view.read_with(cx, |app, _| !app.folder_changes.pending));
    view.update(cx, |app, _| app.folder_changes.decisions.push_back(true));
    let end = file(cx, "first/d.txt", 5.);
    drag(cx, from, end, none);
    draw(cx, "dragging-root-end");
    release(cx, end, none);
    wait_for!(|app: &Workbench, _: &App| folders(app) == "first second");
    wait_for!(|app: &Workbench, _: &App| !app.folder_changes.pending);

    // A folder from outside opens instead of its files.
    let place = editor(cx, 0.2, 0.5);
    outside(cx, &["other"], place, "", true);
    let opened = base.join("outside/other");
    let mut found = None;
    for _ in 0..375 {
        found = cx.update(|cx| {
            let shows = |window: AnyWindowHandle, cx: &mut App| {
                let folder = window.update(cx, |root, _, cx| folder_of(root, cx));
                folder.ok().flatten().as_ref() == Some(&opened)
            };
            cx.windows().into_iter().find(|window| shows(*window, cx))
        });
        if found.is_some() {
            break;
        }
        pause(cx, 40).await;
    }
    let found = found.expect("a window with the folder");
    found.update(cx, |_, w, _| w.remove_window()).unwrap();
    println!(
        "Verified whole groups, files and rows of lists that go to editors, tabs and other windows with the mouse, what opens or scrolls while a drag waits, folders in another order, and clicks beside editors."
    );
}

/// The folder that a window shows.
fn folder_of(root: gpui::AnyView, cx: &App) -> Option<PathBuf> {
    let root = root.downcast::<gpui_kit::base::Root>().ok()?;
    let app = root.read(cx).view().clone().downcast::<Workbench>().ok()?;
    Some(app.read(cx).workspace.root.clone())
}
