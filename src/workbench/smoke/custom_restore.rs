//! Editors of extensions come back where they were, at the next start of the
//! app and of the extensions.
use super::*;
use crate::workbench::unopened::Why;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let long: Vec<u8> = (0..600).map(|at| (at % 251) as u8).collect();
    for (name, bytes) in [
        ("list.checklist", b"- [ ] first\n- [x] second\n".as_slice()),
        ("hidden.checklist", b"- [ ] first\n- [ ] second\n"),
        ("plain.txt", b"Only text.\n"),
        ("data.bytegrid", &long),
        ("more.bytegrid", &[1, 2, 3, 0]),
        ("last.bytegrid", &[9, 0, 0, 1]),
    ] {
        fs::write(root.join(name), bytes).unwrap();
    }
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::single(root.to_owned()),
        files: vec![],
        extensions: vec![here.join("examples/custom-editors")],
        disable_extensions: false,
    }
}

/// What a page says about its file: the line under its title and the first
/// field.
const SHOWN: &str = "(() => { const input = document.querySelector('input'); \
    return document.querySelector('p')?.textContent + '|' \
        + (input?.type === 'checkbox' ? input.checked : input?.value); })()";

/// The second part of a long file.
const NEXT: &str = "[...document.querySelectorAll('button')].at(-1).click()";

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    // Ask the page of a file.
    macro_rules! ask {
        ($name:expr, $script:expr) => {{
            let path = root.join($name);
            let (tell, told) = async_channel::bounded(1);
            let asks = view.read_with(cx, |app, _| {
                let mut tabs = app.tabs.iter();
                let tab =
                    tabs.find(|tab| matches!(tab, Tab::Custom(_)) && tab.path() == Some(&*path));
                tab.and_then(Tab::pane).is_some_and(|pane| {
                    let tell = move |found| {
                        let _ = tell.try_send(found);
                    };
                    pane.panel.probe($script, tell).is_ok()
                })
            });
            match asks {
                true => told.recv().await.unwrap_or_default(),
                false => String::new(),
            }
        }};
    }
    // Wait until the page of a file shows this.
    macro_rules! shows {
        ($name:expr, $wanted:expr) => {{
            let mut found = String::new();
            for _ in 0..375 {
                found = serde_json::from_str(&ask!($name, SHOWN)).unwrap_or_default();
                if found == $wanted {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
                draw(cx, "");
            }
            assert_eq!(found, $wanted, "{}", $name);
        }};
    }
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        update(cx, &|app, w, cx| {
            app.open_file(&path, None, w, cx);
        });
    };
    let at = |app: &Workbench, name: &str| {
        let path = root.join(name);
        let mut tabs = 0..app.tabs.len();
        tabs.find(|&ix| app.tabs[ix].path() == Some(&*path))
    };
    let is_page = |app: &Workbench, name: &str| {
        at(app, name).is_some_and(|ix| matches!(app.tabs[ix], Tab::Custom(_)))
    };
    let why = |app: &Workbench, name: &str| match at(app, name).map(|ix| &app.tabs[ix]) {
        Some(Tab::Unopened(page)) => Some(page.why.clone()),
        _ => None,
    };
    let is_text = |app: &Workbench, name: &str| {
        at(app, name).is_some_and(|ix| matches!(app.tabs[ix], Tab::Doc(_)))
    };
    // The files of each group from left to right, and whether the tab is
    // pinned, only a preview, and in front.
    let layout = |app: &Workbench| {
        let groups = (0..app.groups.len()).map(|group| {
            let tabs = app.groups.indices(group).to_vec().into_iter();
            let tabs = tabs.map(|ix| {
                let name = app.tabs[ix].path().unwrap().file_name().unwrap();
                let marks = [
                    (app.groups.is_pinned(ix), "pinned"),
                    (app.groups.is_preview(ix), "preview"),
                    (app.groups.showing(group) == Some(ix), "front"),
                ];
                let marks = marks.iter().filter(|(on, _)| *on).map(|(_, mark)| *mark);
                let words = std::iter::once(name.to_str().unwrap()).chain(marks);
                words.collect::<Vec<_>>().join(" ")
            });
            tabs.collect::<Vec<_>>()
        });
        groups.collect::<Vec<_>>()
    };
    wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());

    // Texts on the left, bytes on the right.
    for name in ["list.checklist", "hidden.checklist"] {
        open(cx, name);
        wait_for!(|app: &Workbench, _: &App| is_page(app, name));
    }
    update(cx, &|app, w, cx| {
        let file = root.join("more.bytegrid");
        app.open_to_side(&file, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| is_page(app, "more.bytegrid"));
    update(cx, &|app, w, cx| {
        let id = app.tabs[app.active].tab_id();
        app.tab_action(&tabs::TabAction::Pin(id, true), w, cx);
    });
    open(cx, "data.bytegrid");
    wait_for!(|app: &Workbench, _: &App| is_page(app, "data.bytegrid"));
    shows!(
        "data.bytegrid",
        "600 bytes · Edit a byte and press Enter|00"
    );
    ask!("data.bytegrid", NEXT);
    shows!(
        "data.bytegrid",
        "600 bytes · Edit a byte and press Enter|05"
    );
    // One with changes that nobody has saved, behind another tab.
    update(cx, &|app, w, cx| {
        app.activate(at(app, "more.bytegrid").unwrap(), w, cx);
    });
    shows!("more.bytegrid", "4 bytes · Edit a byte and press Enter|01");
    view.read_with(cx, |app, _| app.execute("sample.editFirst"));
    wait_for!(|app: &Workbench, _: &App| {
        let page = app.tabs[app.active].binary();
        page.is_some_and(|page| page.dirty && page.backed_up)
    });
    update(cx, &|app, w, cx| {
        app.activate(at(app, "data.bytegrid").unwrap(), w, cx);
        app.activate(at(app, "list.checklist").unwrap(), w, cx);
    });
    let before = view.read_with(cx, |app, _| layout(app));
    assert_eq!(
        before,
        [
            vec!["list.checklist front", "hidden.checklist"],
            vec!["more.bytegrid pinned", "data.bytegrid front"],
        ]
    );
    draw(cx, "custom-restore-before");

    // The extensions start again while the keyboard is in Explorer.
    let explorer = |cx: &mut AsyncApp| {
        update(cx, &|app, w, cx| {
            app.show_side(Sidebar::Explorer, w, cx);
            w.focus(&app.explorer.focus, cx);
        });
    };
    let in_explorer = |app: &Workbench, w: &Window| app.explorer.focus.is_focused(w);
    explorer(cx);
    update(cx, &|app, w, cx| assert!(app.start_host(w, cx)));
    view.read_with(cx, |app, _| {
        assert_eq!(layout(app), before);
        assert!(is_text(app, "list.checklist") && is_text(app, "hidden.checklist"));
        assert_eq!(why(app, "data.bytegrid"), Some(Why::Opening));
        assert_eq!(why(app, "more.bytegrid"), Some(Why::Opening));
    });
    draw(cx, "custom-restore-waits");
    shows!("list.checklist", "1 of 2 complete|false");
    // The page is where it was in its file.
    shows!(
        "data.bytegrid",
        "600 bytes · Edit a byte and press Enter|05"
    );
    // Unsaved changes don't wait for somebody who looks at them.
    wait_for!(|app: &Workbench, _: &App| {
        let page = at(app, "more.bytegrid").and_then(|ix| app.tabs[ix].binary());
        page.is_some_and(|page| page.dirty && page.backed_up)
    });
    update(cx, &|app, w, _| {
        assert_eq!(layout(app), before);
        assert!(in_explorer(app, w));
        assert_eq!(app.active, at(app, "list.checklist").unwrap());
        // Nobody sees this one, so it waits.
        assert!(is_text(app, "hidden.checklist"));
    });
    draw(cx, "custom-restore-after");
    update(cx, &|app, w, cx| {
        app.activate(at(app, "hidden.checklist").unwrap(), w, cx);
    });
    shows!("hidden.checklist", "0 of 2 complete|false");
    update(cx, &|app, w, cx| {
        app.activate(at(app, "more.bytegrid").unwrap(), w, cx);
    });
    shows!("more.bytegrid", "4 bytes · Edit a byte and press Enter|02");
    update(cx, &|app, _, _| {
        app.binary_action(app.active, "save", false)
    });
    wait_for!(|app: &Workbench, _: &App| {
        let page = app.tabs[app.active].binary();
        page.is_some_and(|page| !page.dirty)
    });
    assert_eq!(fs::read(root.join("more.bytegrid")).unwrap(), [2, 2, 3, 0]);

    // The same with the next start of the app.
    open(cx, "last.bytegrid");
    wait_for!(|app: &Workbench, _: &App| is_page(app, "last.bytegrid"));
    shows!("last.bytegrid", "4 bytes · Edit a byte and press Enter|09");
    update(cx, &|app, w, cx| {
        app.activate(at(app, "data.bytegrid").unwrap(), w, cx);
        app.activate(at(app, "plain.txt").unwrap_or(app.active), w, cx);
    });
    let before = view.read_with(cx, |app, _| layout(app));
    let kept = view.read_with(cx, |app, _| {
        let saved = app.saved_session();
        let entries = saved["panes"].as_array().unwrap().iter();
        let entries = entries.flat_map(|pane| pane.as_array().unwrap().clone());
        let kinds = entries.map(|entry| {
            let kind = entry["custom"]["viewType"].as_str().map(str::to_owned);
            (kind.unwrap(), entry["custom"]["state"].is_string())
        });
        kinds.collect::<Vec<_>>()
    });
    let kind = |id: &str, state: bool| (id.to_owned(), state);
    assert_eq!(
        kept,
        [
            kind("sample.checklist", false),
            kind("sample.checklist", false),
            kind("sample.hex", true),
            kind("sample.hex", true),
            kind("sample.hex", true),
        ]
    );
    update(cx, &|app, w, cx| app.restart_editors(w, cx));
    view.read_with(cx, |app, _| assert_eq!(layout(app), before));
    shows!(
        "data.bytegrid",
        "600 bytes · Edit a byte and press Enter|05"
    );
    wait_for!(|app: &Workbench, _: &App| is_page(app, "hidden.checklist"));
    view.read_with(cx, |app, _| {
        assert_eq!(layout(app), before);
        assert_eq!(why(app, "last.bytegrid"), Some(Why::Opening));
        assert_eq!(why(app, "more.bytegrid"), Some(Why::Opening));
        // A second start would find the same.
        let saved = app.saved_session();
        assert_eq!(saved["panes"][1][0]["custom"]["viewType"], "sample.hex");
    });

    // A file whose page still waits gets another name.
    update(cx, &|app, w, cx| {
        app.exercise_rename(root.join("last.bytegrid"), "new.bytegrid", w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| at(app, "new.bytegrid").is_some());
    // Opening it from Explorer shows the tab that is there.
    let count = view.read_with(cx, |app, _| app.tabs.len());
    open(cx, "new.bytegrid");
    shows!("new.bytegrid", "4 bytes · Edit a byte and press Enter|09");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), count);
        assert_eq!(app.active, at(app, "new.bytegrid").unwrap());
    });

    // The extension is gone, but the tabs stay.
    let before = view.read_with(cx, |app, _| layout(app));
    let example = view.read_with(cx, |app, _| app.extension_paths.clone());
    update(cx, &|app, w, cx| {
        app.extension_paths.clear();
        assert!(app.start_host(w, cx));
    });
    wait_for!(|app: &Workbench, _: &App| why(app, "new.bytegrid") == Some(Why::Binary));
    draw(cx, "custom-restore-without");
    view.read_with(cx, |app, _| {
        assert_eq!(layout(app), before);
        assert!(is_text(app, "list.checklist"));
        assert!(!app.notices.list.items().iter().any(|notice| {
            notice.text.raw.contains("custom editor") || notice.text.raw.contains("sample.hex")
        }));
    });
    // It comes back, and so do its pages.
    update(cx, &|app, w, cx| {
        app.extension_paths = example.clone();
        assert!(app.start_host(w, cx));
    });
    shows!("new.bytegrid", "4 bytes · Edit a byte and press Enter|09");

    // Without extensions the app shows what it can.
    update(cx, &|app, w, cx| {
        app.disable_extensions = true;
        app.restart_editors(w, cx);
    });
    view.read_with(cx, |app, _| {
        assert_eq!(why(app, "new.bytegrid"), Some(Why::Binary));
        assert!(is_text(app, "list.checklist"));
        let saved = app.saved_session();
        assert_eq!(saved["panes"][1][0]["custom"]["viewType"], "sample.hex");
    });
    update(cx, &|app, w, cx| {
        app.disable_extensions = false;
        assert!(app.start_host(w, cx));
    });
    shows!("new.bytegrid", "4 bytes · Edit a byte and press Enter|09");

    // The extensions have crashed.
    update(cx, &|app, w, cx| {
        app.host_task = None;
        app.stop_like_a_crash(w, cx);
    });
    view.read_with(cx, |app, _| {
        let Some(Why::Failed(error)) = why(app, "new.bytegrid") else {
            panic!("{:?}", why(app, "new.bytegrid"));
        };
        assert_eq!(error, "The extension host isn't running.");
    });
    draw(cx, "custom-restore-crashed");
    update(cx, &|app, w, cx| {
        let Tab::Unopened(page) = &app.tabs[app.active] else {
            panic!("the page is gone");
        };
        assert_eq!(page.why.buttons()[0].0, "Try Again");
        app.page_button(page.id, page.why.buttons()[0].1, w, cx);
    });
    shows!("new.bytegrid", "4 bytes · Edit a byte and press Enter|09");

    // Another program deletes a file while its page waits.
    update(cx, &|app, w, cx| {
        app.activate(at(app, "data.bytegrid").unwrap(), w, cx);
    });
    let bytes = fs::read(root.join("new.bytegrid")).unwrap();
    fs::remove_file(root.join("new.bytegrid")).unwrap();
    update(cx, &|app, w, cx| app.restart_editors(w, cx));
    view.read_with(cx, |app, _| {
        assert_eq!(
            why(app, "new.bytegrid"),
            Some(Why::Missing { create: true })
        );
    });
    update(cx, &|app, w, cx| {
        app.activate(at(app, "new.bytegrid").unwrap(), w, cx);
    });
    fs::write(root.join("new.bytegrid"), bytes).unwrap();
    shows!("new.bytegrid", "4 bytes · Edit a byte and press Enter|09");
    println!(
        "Verified editors of extensions after a restart of the app and of the extensions: their places, unsaved bytes, pages that wait, missing extensions and files."
    );
}
