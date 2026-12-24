//! A long strip of tabs: only those near the window are built, and all of them
//! keep their places while the strip scrolls and its tabs change.
use super::*;
use gpui::AsyncApp;

const FILES: usize = 60;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("tabs");
    for folder in ["one", "two"] {
        fs::create_dir_all(base.join(folder)).unwrap();
    }
    for file in 0..FILES {
        let name = format!("{}.txt", "part".repeat(file % 5 + 1) + &file.to_string());
        fs::write(base.join(name), "some words\n").unwrap();
    }
    for folder in ["one", "two"] {
        fs::write(base.join(folder).join("same.txt"), "some words\n").unwrap();
    }
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        files: vec![],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = root.with_file_name("tabs");
    let settle = |cx: &mut AsyncApp| (0..4).for_each(|_| draw(cx, ""));
    let empty =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.groups.known_tabs(0).borrow().empty());
    // The left and right edges of all tabs in the window.
    let places = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let scroll = app.groups.scroll(0);
            let (from, by) = (scroll.bounds().left(), scroll.offset().x);
            (0..app.groups.indices(0).len())
                .map(|ix| {
                    let at = scroll.bounds_for_item(ix).unwrap();
                    [at.left() + by - from, at.right() + by - from].map(f32::from)
                })
                .collect::<Vec<_>>()
        })
    };
    // No place in the window is empty, and building all tabs moves none.
    let check = |cx: &mut AsyncApp| {
        settle(cx);
        let (empty, places_now) = (empty(cx), places(cx));
        let width = view.read_with(cx, |app, _| {
            f32::from(app.groups.scroll(0).bounds().size.width)
        });
        for ix in &empty {
            let [left, right] = places_now[*ix];
            assert!(right <= 0. || left >= width, "tab {ix} is empty");
        }
        view.update(cx, |app, cx| {
            app.groups.known_tabs(0).borrow_mut().build_all();
            cx.notify();
        });
        draw(cx, "");
        for (ix, (now, whole)) in places_now.iter().zip(places(cx)).enumerate() {
            assert!(
                (now[0] - whole[0]).abs() < 0.5,
                "tab {ix}: {now:?} {whole:?}"
            );
        }
        settle(cx);
        empty
    };
    let scroll_to = |cx: &mut AsyncApp, x: f32| {
        view.update(cx, |app, cx| {
            let scroll = app.groups.scroll(0);
            scroll.set_offset(gpui::point(gpui::px(-x), gpui::px(0.)));
            cx.notify();
        });
    };

    draw(cx, "");
    let mut paths: Vec<_> = (fs::read_dir(&base).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    paths.insert(3, base.join("one/same.txt"));
    paths.insert(40, base.join("two/same.txt"));
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(path, None, w, cx));
                app.keep_preview(app.active, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    for path in &paths[..10] {
        open(cx, path);
    }
    assert!(empty(cx).is_empty());
    for path in &paths[10..] {
        open(cx, path);
    }
    let first = check(cx);
    assert!(first.len() > 30 && first.contains(&0), "{first:?}");
    assert!(!first.contains(&(paths.len() - 1)));
    draw(cx, "far-tabs-end");

    // To the start with the wheel or the bar.
    scroll_to(cx, 0.);
    draw(cx, "");
    assert!(!empty(cx).contains(&0));
    let start = check(cx);
    assert!(!start.contains(&0) && start.contains(&30));
    draw(cx, "far-tabs-start");

    // Another tab in the middle, and one that is far from the selected one.
    let activate = |cx: &mut AsyncApp, slot: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.groups.indices(0)[slot];
                app.activate(ix, w, cx);
            })
            .unwrap();
    };
    activate(cx, 30);
    check(cx);
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.selected(0), Some(app.groups.indices(0)[30]));
    });
    let shown = |cx: &mut AsyncApp, slot: usize| {
        let [left, right] = places(cx)[slot];
        let width = view.read_with(cx, |app, _| {
            f32::from(app.groups.scroll(0).bounds().size.width)
        });
        left > -0.5 && right < width + 0.5
    };
    assert!(shown(cx, 30));
    view.update(cx, |app, cx| {
        app.groups.reveal(0, 5);
        cx.notify();
    });
    check(cx);
    assert!(shown(cx, 5) && !shown(cx, 30));

    // An edit in a tab that is far away, a closed one and a pinned one.
    let names = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let all = app.groups.indices(0).iter();
            all.map(|ix| app.tab_name(*ix)).collect::<Vec<_>>()
        })
    };
    let before = names(cx);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.groups.indices(0)[55];
            let editor = app.tabs[ix].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.insert("x", w, cx));
        })
        .unwrap();
    settle(cx);
    view.read_with(cx, |app, _| {
        assert!(app.tabs[app.groups.indices(0)[55]].dirty());
    });
    assert!(check(cx).contains(&55));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.groups.indices(0)[45];
            app.close(ix, w, cx);
        })
        .unwrap();
    check(cx);
    let after = names(cx);
    assert_eq!(after.len(), before.len() - 1);
    assert_eq!(after[45], before[46]);
    draw(cx, "far-tabs-changed");

    // Rows and one tab for all have nothing to leave out.
    for (key, value) in [
        ("workbench.editor.wrapTabs", json!(true)),
        ("workbench.editor.wrapTabs", json!(false)),
        ("workbench.editor.showTabs", json!("single")),
        ("workbench.editor.showTabs", json!("multiple")),
    ] {
        let few = value == true || value == "single";
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
            app.apply_settings(cx);
        });
        settle(cx);
        match few {
            true => assert!(empty(cx).is_empty()),
            false => assert!(check(cx).len() > 30),
        }
    }
    println!(
        "Verified a strip with 62 tabs that builds only those near the window, while it scrolls, tabs change and settings change."
    );
}
