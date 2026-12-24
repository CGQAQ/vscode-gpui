//! Language features in both sides of a comparison, with the mouse and with
//! commands at the cursor.
use super::*;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
};

const FILES: [(&str, &str); 4] = [
    ("before.notes", "let one\nuse one\n"),
    (
        "plan.notes",
        "let two\nuse two\nbad word\nsee memo:/two.notes\nuse one\n",
    ),
    (
        "before.ts",
        "const total = 1;\nconsole.log(total);\n// The end\nexport {};\n",
    ),
    (
        "total.ts",
        "const total: string = 5;\n\tconsole.log([total], 'a long line that wraps when the setting asks for it, and that has the same word near its end:', total);\n// The end\nexport {};\n",
    ),
];

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("compared");
    fs::create_dir_all(&base).unwrap();
    for (name, text) in FILES {
        fs::write(base.join(name), text).unwrap();
    }
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("host/test/texts-fixture")],
    }
}

fn diff(app: &Workbench) -> Option<&diff::DiffEditor> {
    match app.front_tab() {
        Some(Tab::Diff(editor, _)) => Some(editor),
        _ => None,
    }
}

fn known(app: &Workbench) -> bool {
    diff(app).is_some_and(|diff| diff.known() == [true, true])
}

fn hover(app: &Workbench) -> String {
    hovers_probe::says(app).concat()
}

fn is_in(app: &Workbench, cx: &App, old: bool, line: usize, character: usize) -> bool {
    let at = Pos { line, character };
    diff(app).is_some_and(|diff| diff.cursor(cx) == (old, at))
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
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
    let base = root.with_file_name("compared");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let compare = |cx: &mut AsyncApp, old: &str, new: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.compare_files(base.join(old), base.join(new), w, cx)
            })
            .unwrap();
    };
    // Go back to the comparison, whatever opened since.
    let back = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let is_diff = |tab: &Tab| matches!(tab, Tab::Diff(..));
                let ix = app.tabs.iter().rposition(is_diff).unwrap();
                app.activate(ix, w, cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let mouse = |cx: &mut AsyncApp, old: bool, line, byte, press: Option<Modifiers>| {
        let position = view.read_with(cx, |app, _| {
            let place = diff(app).unwrap().letter(old, line, byte);
            place.expect("in view")
        });
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let moved = MouseMoveEvent {
                    position,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseMove(moved), cx);
                let Some(modifiers) = press else { return };
                let (button, click_count) = (MouseButton::Left, 1);
                let down = MouseDownEvent {
                    button,
                    position,
                    modifiers,
                    click_count,
                    first_mouse: false,
                };
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                let up = MouseUpEvent {
                    button,
                    position,
                    modifiers,
                    click_count,
                };
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let click = |cx: &mut AsyncApp, old, line, byte| {
        mouse(cx, old, line, byte, Some(Modifiers::default()));
    };
    let follow = |cx: &mut AsyncApp, old, line, byte| {
        let held = cx.update(|cx| Modifiers::secondary_key(cx));
        mouse(cx, old, line, byte, Some(held));
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.texts"));
    run(cx, "sidebar");
    // The modified side is not an editor while lines can be hidden.
    view.update(cx, |app, cx| {
        let name = "diffEditor.hideUnchangedRegions.enabled";
        app.write_preference(false, name, true.into(), cx).unwrap();
        app.apply_settings(cx);
    });
    compare(cx, "before.notes", "plan.notes");
    wait_for!(|app: &Workbench, _: &App| known(app));
    fn linked(app: &Workbench) -> bool {
        let texts = diff(app).unwrap().texts();
        texts.map(|doc| app.links_of(doc).len()).eq([0, 1])
    }
    wait_for!(|app: &Workbench, cx: &App| {
        let colored = !diff(app).unwrap().colors(true, 0, cx).is_empty();
        linked(app) && colored && !app.problems.is_empty()
    });
    draw(cx, "compared-notes");

    // The mouse asks about the text under it.
    mouse(cx, true, 1, 5, None);
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("**one** in file"));
    draw(cx, "compared-hover");
    mouse(cx, false, 1, 5, None);
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("**two** in file"));
    mouse(cx, false, 2, 1, None);
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("This word is bad"));
    draw(cx, "compared-problem");

    // A name in the modified file stays in the comparison.
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(app.hovers.card.is_none()));
    click(cx, false, 1, 5);
    view.read_with(cx, |app, cx| {
        let (old, at) = diff(app).unwrap().cursor(cx);
        assert_eq!((old, at.line), (false, 1));
        assert!((5..=6).contains(&at.character));
    });
    run(cx, "definition");
    wait_for!(|app: &Workbench, cx: &App| is_in(app, cx, false, 0, 4));
    draw(cx, "compared-definition");
    // Several places are in a list.
    run(cx, "editor.action.referenceSearch.trigger");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "compared-references");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| is_in(app, cx, false, 1, 4));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_quick(":3:2", w, cx))
        .unwrap();
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| is_in(app, cx, false, 2, 1));
    click(cx, false, 1, 5);
    // The keyboard gets the same hover.
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("**two** in file"));
    key(cx, "escape");

    // The original side leads to its own file.
    let before = base.join("before.notes");
    follow(cx, true, 1, 5);
    wait_for!(|app: &Workbench, cx: &App| {
        let doc = app.tabs[app.active].text();
        app.active_key() == Some(before.as_path())
            && doc.is_some_and(|doc| {
                doc.current_selection(cx).1
                    == (Pos {
                        line: 0,
                        character: 4,
                    })
            })
    });
    back(cx);
    wait_for!(|app: &Workbench, _: &App| linked(app));
    let menu = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let menu = app.compared_text_menu(diff(app).unwrap().version, cx);
            Vec::from_iter(menu.into_iter().flatten().map(|(_, id)| id))
        })
    };
    click(cx, false, 1, 5);
    let ids = [
        "definition",
        "references",
        "editor.action.clipboardCopyAction",
        diff::commands::OPEN_SIDE,
        "commands",
    ];
    assert_eq!(menu(cx), ids);
    click(cx, false, 3, 6);
    assert_eq!(menu(cx)[0], "editor.action.openLink");
    assert_eq!(menu(cx)[1..], ids);
    follow(cx, false, 3, 6);
    wait_for!(|app: &Workbench, _: &App| {
        app.active_key() == Some(Path::new("memo:/two.notes"))
    });
    back(cx);

    // Unsaved changes of the file make its text in the comparison an old one.
    let plan = base.join("plan.notes");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&plan, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.active_key() == Some(plan.as_path()));
    key(cx, "x");
    let sides = |app: &Workbench| {
        let mut diffs = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Diff(diff, _) => Some(diff.known()),
            _ => None,
        });
        diffs.next().unwrap()
    };
    wait_for!(|app: &Workbench, _: &App| sides(app) == [true, false]);
    run(cx, "undo");
    wait_for!(|app: &Workbench, _: &App| sides(app) == [true, true]);
    // A new comparison after a save has the new text.
    key(cx, "x");
    wait_for!(|app: &Workbench, _: &App| sides(app) == [true, false]);
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| {
        !app.tabs[app.active].dirty() && fs::read_to_string(&plan).unwrap().starts_with("xlet")
    });
    compare(cx, "before.notes", "plan.notes");
    wait_for!(|app: &Workbench, _: &App| known(app));

    // A language of the editor itself, with its colors and problems.
    compare(cx, "before.ts", "total.ts");
    wait_for!(|app: &Workbench, _: &App| known(app));
    wait_for!(|app: &Workbench, _: &App| {
        let is_wrong = |problem: &host::Problem| problem.message.contains("not assignable");
        app.problems.iter().any(is_wrong)
    });
    view.read_with(cx, |app, cx| {
        let colors = diff(app).unwrap().colors(false, 0, cx);
        assert_eq!(colors[0].0, 0..5);
        assert!(colors.iter().any(|(_, color)| *color != colors[0].1));
    });
    draw(cx, "compared-typescript");
    mouse(cx, false, 0, 7, None);
    wait_for!(|app: &Workbench, _: &App| {
        hover(app).contains("not assignable") && hover(app).contains("total: string")
    });
    draw(cx, "compared-typescript-hover");

    // A wrapped line and one column find the same letters.
    key(cx, "escape");
    run(cx, "wrap");
    draw(cx, "");
    draw(cx, "compared-wrapped");
    follow(
        cx,
        false,
        1,
        FILES[3].1.lines().nth(1).unwrap().rfind("total").unwrap() + 1,
    );
    wait_for!(|app: &Workbench, cx: &App| is_in(app, cx, false, 0, 6));
    run(cx, diff::commands::INLINE);
    draw(cx, "");
    click(cx, true, 0, 8);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("total: 1"));
    draw(cx, "compared-inline");
    println!(
        "Verified language features in both sides of a comparison: colors, hovers, problems, links, places in both files, the cursor, unsaved changes, wrapped lines and one column."
    );
}
