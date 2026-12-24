//! The editor playground: a page with several texts, of which one is the
//! text of the tab, and the languages in them.
use super::*;
use crate::workbench::playground::{self, SECTIONS};
use gpui::AsyncApp;

/// The pieces of code by their place on the page.
const CURSORS: usize = 0;
const SUGGESTIONS: usize = 1;
const LINES: usize = 2;
const NAMES: usize = 3;
const TIDY: usize = 4;
const FOLDING: usize = 5;
const ERRORS: usize = 6;
const EMMET: usize = 7;
const TYPES: usize = 8;

/// A window without a folder, and without extensions at first.
pub(super) fn launch() -> Launch {
    Launch {
        project: crate::workspace::Project::empty("playground".into()),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

fn doc(app: &Workbench) -> &virtual_editor::ProviderTab {
    match &app.tabs[app.active] {
        Tab::Virtual(doc) => doc,
        _ => panic!("the page is not in front"),
    }
}

fn page(app: &Workbench) -> &playground::Page {
    doc(app).page.as_ref().unwrap()
}

fn text(app: &Workbench, n: usize) -> &str {
    &doc(app).piece(n).unwrap().text
}

fn known(app: &Workbench) -> usize {
    let pieces = (0..SECTIONS.len()).filter_map(|n| doc(app).piece(n));
    pieces.filter(|piece| piece.address.is_some()).count()
}

fn problems(app: &Workbench, n: usize) -> usize {
    let key = doc(app).piece(n).unwrap().address.as_deref();
    let own = app.problems.iter().filter(|one| Some(&*one.path) == key);
    own.count()
}

/// The problems that a text shows with a line below them.
fn marked(app: &Workbench, cx: &App, n: usize) -> usize {
    let state = doc(app).piece(n).unwrap().editor.read(cx);
    state.diagnostics().map_or(0, |set| set.iter().count())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..200 {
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // Go to a piece of code and put the cursor there.
    let place = |cx: &mut AsyncApp, n: usize, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.take_piece(n, w, cx);
                let at = Pos { line, character };
                app.set_selection(app.active, at, at, cx);
            })
            .unwrap();
        draw(cx, "");
        view.read_with(cx, |app, _| assert_eq!(page(app).current, n));
    };
    let has_keys = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = &doc(app).editor;
                (
                    page(app).focus.is_focused(w),
                    editor.focus_handle(cx).is_focused(w),
                )
            })
            .unwrap()
    };
    let top = |cx: &mut AsyncApp| -> f32 {
        view.read_with(cx, |app, _| f32::from(-page(app).scroll.offset().y))
    };

    // The page has the keyboard, and its keys move it.
    run(cx, playground::OPEN);
    draw(cx, "playground-start");
    assert_eq!(has_keys(cx), (true, false));
    view.read_with(cx, |app, _| {
        assert!(app.tabs.len() == 1 && app.host.is_none() && known(app) == 0);
        assert_eq!(app.tabs[0].title(), playground::TITLE);
    });
    key(cx, "down");
    draw(cx, "");
    let step = top(cx);
    assert!(step >= 30., "{step}");
    key(cx, "up");
    draw(cx, "");
    assert_eq!(top(cx), 0.);
    key(cx, "pagedown");
    draw(cx, "playground-page");
    assert!(top(cx) > 5. * step);
    key(cx, "pageup");

    // The links at the top work with the keyboard. The page goes on from there.
    for name in ["tab", "tab", "enter"] {
        key(cx, name);
        draw(cx, "");
    }
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            w.defer(cx, |w, cx| {
                let keystroke = gpui::Keystroke::parse("enter").unwrap();
                let up = gpui::KeyUpEvent { keystroke };
                w.dispatch_event(gpui::PlatformInput::KeyUp(up), cx);
            });
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "playground-link");
    view.read_with(cx, |app, _| {
        let scroll = &page(app).scroll;
        let section = scroll.bounds_for_item(SUGGESTIONS + 1).unwrap();
        let top = section.top() + scroll.offset().y;
        assert!((top - scroll.bounds().top()).abs() < gpui::px(1.));
    });
    let before = top(cx);
    key(cx, "up");
    draw(cx, "");
    assert!(top(cx) < before);

    // The wheel moves the page also over a text.
    let position = view.read_with(cx, |app, cx| {
        let piece = doc(app).piece(SUGGESTIONS).unwrap();
        piece.editor.read(cx).input_bounds().center()
    });
    let before = top(cx);
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            w.defer(cx, move |w, cx| {
                let event = gpui::ScrollEvent {
                    position,
                    delta: gpui::ScrollDelta::Lines(gpui::point(0., -2.)),
                    ..Default::default()
                };
                w.dispatch_event(gpui::PlatformInput::Scroll(event), cx);
            });
        })
        .unwrap();
    draw(cx, "");
    assert!(top(cx) > before);
    view.read_with(cx, |app, _| {
        page(app)
            .scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
    });
    draw(cx, "");
    key(cx, "x");
    view.read_with(cx, |app, _| {
        assert_eq!(text(app, CURSORS), SECTIONS[CURSORS].code);
    });

    // Several cursors, before there are any extensions.
    place(cx, CURSORS, 0, 12);
    assert_eq!(has_keys(cx), (false, true));
    for name in ["cmd-d", "cmd-d", "c"] {
        key(cx, name);
    }
    view.read_with(cx, |app, _| {
        let found = text(app, CURSORS);
        assert!(found.starts_with(".button { c: #ffffff;"), "{found}");
        assert!(found.contains(".button:hover { c: #ffffff;"), "{found}");
        assert!(
            found.contains(".button:active { color: #ffffff;"),
            "{found}"
        );
        assert!(!app.tabs[0].dirty());
    });
    draw(cx, "playground-cursors");

    // A click goes to another piece of code, also the one in it.
    view.read_with(cx, |app, _| {
        page(app).scroll.scroll_to_top_of_item(LINES + 1);
    });
    draw(cx, "");
    draw(cx, "");
    let at = view.read_with(cx, |app, cx| {
        let editor = doc(app).piece(LINES).unwrap().editor.read(cx);
        let at = Pos {
            line: 1,
            character: 4,
        }
        .byte(editor.text());
        editor.range_to_bounds(&(at..at)).unwrap()
    });
    click(cx, f32::from(at.left()) + 1., f32::from(at.center().y));
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(page(app).current, LINES);
        assert_eq!(doc(app).current_selection(cx).1.line, 1);
    });
    key(cx, "alt-down");
    let moved = |app: &Workbench, _: &App| {
        let lines: Vec<_> = text(app, LINES).lines().collect();
        lines[1] == "  \"second\": \"Tuesday\"," && lines[2] == "  \"first\": \"Monday\","
    };
    wait_for!(moved);
    draw(cx, "playground-lines");
    key(cx, "cmd-z");
    view.read_with(cx, |app, _| {
        assert_eq!(text(app, LINES), SECTIONS[LINES].code);
        assert!(text(app, CURSORS).starts_with(".button { c: #ffffff;"));
    });

    // Languages come later and know what is there now.
    view.downgrade()
        .update_in(cx, |app, w, cx| assert!(app.start_host(w, cx)))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| known(app) == SECTIONS.len());
    place(cx, SUGGESTIONS, 3, 7);
    run(cx, "complete");
    wait_for!(|app: &Workbench, _: &App| suggested(app).contains(&"map"));
    draw(cx, "playground-suggestions");
    key(cx, "escape");

    place(cx, NAMES, 5, 10);
    run(cx, "renameSymbol");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query
                .update(cx, |field, cx| field.set_value("cost", w, cx));
        })
        .unwrap();
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let text = text(app, NAMES);
        text.contains("function cost(") && text.matches("cost(").count() == 3
    });
    draw(cx, "playground-names");

    place(cx, TIDY, 0, 0);
    run(cx, "format");
    wait_for!(|app: &Workbench, _: &App| {
        text(app, TIDY).contains("\n  if (fruit.length > 4) {\n    console.log(fruit)\n")
    });

    place(cx, FOLDING, 1, 4);
    run(cx, "editor.fold");
    draw(cx, "");
    draw(cx, "playground-folding");
    view.read_with(cx, |app, cx| {
        let editor = doc(app).editor.read(cx);
        assert!(editor.display_map().is_folded_at(1));
        // The page has no room for the folded lines.
        let rows = editor.input_bounds().size.height / editor.line_height().unwrap();
        assert!(rows < 10.5, "{rows}");
    });

    // A text that gets the keyboard is the one that commands work in.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let focus = doc(app).piece(LINES).unwrap().editor.focus_handle(cx);
            w.focus(&focus, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| page(app).current == LINES);
    assert_eq!(has_keys(cx), (false, true));

    // Mistakes stay visible while the text waits, and are not in the list.
    place(cx, TYPES, 3, 0);
    wait_for!(|app: &Workbench, cx: &App| marked(app, cx, TYPES) == 1);
    place(cx, ERRORS, 0, 0);
    wait_for!(|app: &Workbench, cx: &App| marked(app, cx, ERRORS) > 1);
    view.read_with(cx, |app, cx| {
        assert_eq!(marked(app, cx, TYPES), 1);
        assert!(problems(app, ERRORS) > 1);
        assert_eq!(app.problem_view.rows.all, [0; 3]);
    });
    key(cx, "f8");
    draw(cx, "playground-errors");
    view.read_with(cx, |app, cx| {
        assert!(doc(app).current_selection(cx).1.character > 0);
    });
    key(cx, "escape");

    place(cx, EMMET, 0, 12);
    run(cx, "complete");
    wait_for!(|app: &Workbench, _: &App| !suggested(app).is_empty());
    draw(cx, "playground-emmet");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app, EMMET)
        .matches("\n    <li class=\"item\">")
        .count()
        == 5);

    place(cx, TYPES, 3, 0);
    draw(cx, "playground-types");
    run(cx, "editor.action.deleteLines");
    wait_for!(|app: &Workbench, cx: &App| marked(app, cx, TYPES) == 0);

    // The page and what somebody wrote there stay when extensions restart.
    view.downgrade()
        .update_in(cx, |app, w, cx| assert!(app.start_host(w, cx)))
        .unwrap();
    view.read_with(cx, |app, _| assert_eq!(known(app), 0));
    wait_for!(|app: &Workbench, _: &App| known(app) == SECTIONS.len());
    view.read_with(cx, |app, _| {
        assert!(text(app, NAMES).contains("function cost("));
        assert_eq!(page(app).current, TYPES);
    });
    place(cx, SUGGESTIONS, 3, 7);
    run(cx, "complete");
    wait_for!(|app: &Workbench, _: &App| suggested(app).contains(&"map"));
    key(cx, "escape");

    // It closes without a question, and is new the next time.
    run(cx, "new");
    run(cx, playground::OPEN);
    view.read_with(cx, |app, _| {
        assert_eq!((app.tabs.len(), page(app).current), (2, SUGGESTIONS));
    });
    run(cx, "close");
    view.read_with(cx, |app, _| {
        assert!(app.tabs.len() == 1);
        assert!(!matches!(&app.tabs[0], Tab::Virtual(_)));
    });
    run(cx, playground::OPEN);
    view.read_with(cx, |app, _| {
        for (n, section) in SECTIONS.iter().enumerate() {
            assert_eq!(text(app, n), section.code);
        }
    });
    wait_for!(|app: &Workbench, _: &App| known(app) == SECTIONS.len());
    draw(cx, "playground-again");
    println!(
        "Verified the editor playground: its keys, a click on each text, languages that start later and again, and nothing to save."
    );
}
