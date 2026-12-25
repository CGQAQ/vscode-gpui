//! Menus around an editor that extensions fill: the button that runs a file,
//! the menu beside a line, buttons over texts, also in comparisons, and in a
//! list of files, and what is in the menu bar.
use super::*;
use crate::workbench::{frame::bar, view::popup_menu};
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, Modifiers, ModifiersChangedEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, point, px,
};
use gpui_kit::component::input::{GutterColumn, InputHitArea, RopeExt};
use toolbars::{EDITOR, FILES};

const RUN: &str = "Run or Debug...";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("around");
    fs::create_dir(&base).unwrap();
    let text = "one\ntwo\nthree\nfour\n";
    for name in ["notes.txt", "old.txt", "old.log"] {
        fs::write(base.join(name), text).unwrap();
    }
    for name in ["new.txt", "new.log"] {
        fs::write(base.join(name), text.replace("two", "2")).unwrap();
    }
    let file = base.join("notes.txt");
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![here.join("host/test/around-fixture")],
    }
}

/// A place in a column beside a line.
fn beside(
    editor: &Entity<EditorState>,
    line: usize,
    column: GutterColumn,
    cx: &App,
) -> Option<Point<Pixels>> {
    let state = editor.read(cx);
    let at = state.text().line_start_offset(line);
    let text = state.range_to_bounds(&(at..at))?;
    let y = text.center().y;
    let mut places = (1..200).map(|x| point(text.left() - px(x as f32), y));
    places.find(|at| {
        let hit = state.hit_test(*at).map(|hit| hit.area);
        matches!(hit, Some(InputHitArea::Gutter { column: Some(found), .. }) if found == column)
    })
}

/// The buttons in the header of each file, and whether there is a menu, too.
fn in_headers(app: &Workbench, cx: &App) -> Vec<(usize, bool)> {
    let Some(page) = app.active_multi_diff() else {
        return vec![];
    };
    let bar = app.toolbar(FILES, cx);
    let buttons = |uri| app.file_buttons(page.id, uri, &bar);
    let buttons = page.shown_files().map(|(uri, _)| uri).map(buttons);
    buttons
        .map(|(buttons, more)| (buttons.len(), more.is_some()))
        .collect()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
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
    macro_rules! with {
        ($cx:expr, |$app:ident, $w:ident, $c:ident| $what:expr) => {{
            let result = view
                .downgrade()
                .update_in($cx, |$app: &mut Workbench, $w, $c| $what)
                .unwrap();
            draw($cx, "");
            result
        }};
    }
    let told = |app: &Workbench, what: &str| {
        let mut shown = app.notices.list.items().iter();
        shown.any(|notice| notice.text.shown.contains(what))
    };
    // The same message can be there already.
    let told_last = |app: &Workbench, what: &str| {
        let newest = app.notices.list.items().first();
        newest.is_some_and(|notice| notice.text.shown.starts_with(what))
    };
    let run = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command", "id":id, "args":[]}))
        });
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        with!(cx, |app, _w, c| {
            app.write_preference(false, name, value, c).unwrap();
            app.apply_settings(c);
        });
    };
    let click = |cx: &mut AsyncApp, button: MouseButton, position: Point<Pixels>, alt: bool| {
        let modifiers = Modifiers {
            alt,
            ..Default::default()
        };
        let events = [
            PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                modifiers,
                capslock: Default::default(),
            }),
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                modifiers,
                ..Default::default()
            }),
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button,
                modifiers,
                click_count: 1,
                ..Default::default()
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button,
                modifiers,
                click_count: 1,
            }),
        ];
        for event in events {
            handle
                .update(cx, |_, w, cx| w.dispatch_event(event, cx))
                .unwrap();
            draw(cx, "");
        }
    };
    let place = |cx: &mut AsyncApp, menu: &'static str, name: &str| -> Bounds<Pixels> {
        draw(cx, "");
        view.read_with(cx, |app, _| app.parts.links.button_at(menu, name))
            .unwrap_or_else(|| panic!("{menu} shows {name}"))
    };
    let shown = |cx: &mut AsyncApp| with!(cx, |_app, w, c| popup_menu::shown(w, c));
    let choose = |cx: &mut AsyncApp, name: &str| {
        for _ in 0..12 {
            key(cx, "down");
            let selected = with!(cx, |_app, w, c| popup_menu::selected(w, c));
            if selected.is_some_and(|(label, _)| label == name) {
                key(cx, "enter");
                draw(cx, "");
                return;
            }
        }
        panic!("the menu has {name}");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("test.around"));
    // On macOS the system would draw them.
    set(cx, bar::MENUS, json!("custom"));

    // The button that runs a file. With Alt it has another command.
    let title = |app: &Workbench, cx: &App| {
        let button = app.editor_title_actions(700., 0, cx).into_iter().next();
        button.map_or(String::new(), |button| button.tooltip)
    };
    wait_for!(|app: &Workbench, cx: &App| title(app, cx).starts_with("Run Notes\n["));
    assert!(view.read_with(cx, |app, cx| title(app, cx).ends_with("] Build")));
    wait_for!(|app: &Workbench, _: &App| app.text_buttons(app.active).len() == 1);
    draw(cx, "editor-menus");
    let button = place(cx, EDITOR, RUN);
    click(cx, MouseButton::Left, button.center(), false);
    wait_for!(|app: &Workbench, _: &App| told(app, r#"["run","notes.txt",{"groupId":1}]"#));
    click(cx, MouseButton::Left, button.center(), true);
    draw(cx, "editor-menus-alt");
    wait_for!(|app: &Workbench, _: &App| told(app, r#"["build","notes.txt",{"groupId":1}]"#));

    // The arrow has a list. What somebody chooses there stays on the button.
    let arrow = point(button.right() + px(8.), button.center().y);
    click(cx, MouseButton::Left, arrow, false);
    assert_eq!(
        shown(cx).as_deref(),
        Some(&["Run Notes", "Debug Notes"].map(String::from)[..])
    );
    draw(cx, "editor-menus-list");
    choose(cx, "Debug Notes");
    wait_for!(|app: &Workbench, _: &App| told(app, r#"["debug","notes.txt",{"groupId":1}]"#));
    wait_for!(|app: &Workbench, cx: &App| title(app, cx) == "Debug Notes");

    // A right click on a number. A busy host answers too late.
    let editor = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    let (explain, second) = ("Explain This Line", "Only in the Second Line");
    macro_rules! right_click_on {
        ($line:expr) => {{
            let mut lines = vec![];
            for _ in 0..20 {
                draw(cx, "");
                let at = cx.update(|cx| beside(&editor, $line, GutterColumn::LineNumbers, cx));
                click(
                    cx,
                    MouseButton::Right,
                    at.expect("the number of a line"),
                    false,
                );
                for _ in 0..25 {
                    let pause = Duration::from_millis(20);
                    cx.background_executor().timer(pause).await;
                    lines = shown(cx).unwrap_or_default();
                    if !lines.is_empty() {
                        break;
                    }
                }
                if lines.iter().any(|line| line == explain) {
                    break;
                }
                key(cx, "escape");
            }
            lines
        }};
    }
    assert_eq!(right_click_on!(1), [explain, second]);
    draw(cx, "editor-menus-line");
    assert_eq!(cx.update(|cx| editor.read(cx).selected_range()), 4..7);
    choose(cx, second);
    wait_for!(|app: &Workbench, _: &App| {
        told(app, r#"["second",{"lineNumber":2,"uri":"notes.txt"}]"#)
    });
    set(cx, "debug.allowBreakpointsEverywhere", json!(true));
    let lines = right_click_on!(2);
    draw(cx, "editor-menus-points");
    assert_eq!(lines[0], "Add Breakpoint");
    assert_eq!(lines[lines.len() - 2..], ["-", explain]);
    choose(cx, "Add Breakpoint");
    wait_for!(|app: &Workbench, _: &App| app.debug.has_points());

    // Two buttons over the text, which also run something.
    run(cx, "around.ask");
    wait_for!(|app: &Workbench, _: &App| app.text_buttons(app.active).len() == 2);
    draw(cx, "editor-menus-content");
    with!(cx, |app, w, c| {
        let press = app.text_buttons(app.active).remove(0).press;
        app.press_place(&press, None, Modifiers::default(), w, c);
    });
    wait_for!(|app: &Workbench, _: &App| told(app, r#"["accept","notes.txt"]"#));

    // Ways to share and to copy in the menu bar. macOS draws that itself.
    if !cfg!(target_os = "macos") {
        for (keys, wanted) in [("s", "File > Share"), ("c", "Edit > Copy As")] {
            let at = |app: &Workbench| app.menu_bar.path();
            with!(cx, |app, w, c| app.focus_menus(w, c));
            if keys == "c" {
                key(cx, "e");
            } else {
                key(cx, "f");
            }
            for _ in 0..12 {
                if view.read_with(cx, |app, _| at(app)) == wanted {
                    break;
                }
                key(cx, if keys == "s" { "s" } else { "c" });
            }
            key(cx, "right");
            let command = if keys == "s" {
                "Copy Link"
            } else {
                "Copy as Quote"
            };
            assert_eq!(
                view.read_with(cx, |app, _| at(app)),
                format!("{wanted} > {command}")
            );
            draw(cx, &format!("editor-menus-bar-{keys}"));
            key(cx, "enter");
            let said = if keys == "s" {
                r#"["link"]"#
            } else {
                r#"["quote"]"#
            };
            wait_for!(|app: &Workbench, _: &App| told(app, said));
        }
    }

    // A right click hides the button with its arrow.
    let button = place(cx, EDITOR, RUN);
    click(cx, MouseButton::Right, button.center(), false);
    let hide = format!("Hide '{RUN}'");
    let lines = shown(cx).unwrap_or_default();
    assert_eq!(lines[..3], [hide.as_str(), "-", RUN]);
    draw(cx, "editor-menus-hide");
    choose(cx, &hide);
    view.read_with(cx, |app, cx| {
        assert!(app.editor_title_actions(700., 0, cx).is_empty());
        assert!(app.parts.links.button_at(EDITOR, RUN).is_none());
    });
    let more = with!(cx, |app, w, c| app.title_items(700., 0, w, c));
    with!(cx, |_app, w, c| more.show(point(px(300.), px(200.)), w, c));
    let lines = shown(cx).unwrap_or_default();
    assert!(lines.iter().any(|line| line == RUN), "{lines:?}");
    key(cx, "escape");
    with!(cx, |app, w, c| app.command(&Cmd(toolbars::RESET), w, c));

    // Beside a group without the keyboard.
    set(cx, "workbench.editor.alwaysShowEditorActions", json!(true));
    with!(cx, |app, w, c| app.command(&Cmd("split"), w, c));
    let first = |app: &Workbench, cx: &App| {
        let mut buttons = app.title_buttons(0, 700., &app.toolbar(EDITOR, cx));
        (!buttons.is_empty()).then(|| buttons.remove(0))
    };
    wait_for!(|app: &Workbench, cx: &App| {
        first(app, cx).is_some_and(|button| button.arrow && button.tooltip == "Debug Notes")
    });
    draw(cx, "editor-menus-groups");
    with!(cx, |app, w, c| {
        let button = first(app, c).unwrap();
        app.press_group_button(0, &button, Modifiers::default(), w, c);
    });
    wait_for!(|app: &Workbench, _: &App| told_last(app, r#"["debug""#));
    with!(cx, |app, w, c| {
        let button = first(app, c).unwrap();
        app.open_group_list(0, &button, w, c);
    });
    choose(cx, "Run Notes");
    wait_for!(|app: &Workbench, _: &App| told_last(app, r#"["run""#));
    wait_for!(|app: &Workbench, cx: &App| title(app, cx).starts_with("Run Notes"));

    // Each side of a comparison has some.
    with!(cx, |app, w, c| app.command(&Cmd(group_merge::JOIN), w, c));
    set(
        cx,
        "diffEditor.useInlineViewWhenSpaceIsLimited",
        json!(false),
    );
    let counts = |app: &Workbench, tab: &str, file: &str| {
        ["original", "modified"].map(|side| {
            let part = diff::buttons::part(file, side);
            app.buttons_in(tab, &part).len()
        })
    };
    run(cx, "around.diff");
    wait_for!(|app: &Workbench, _: &App| {
        // The changed file is an editor of its own in the tab.
        let mut tabs = app.tabs.iter();
        let tab = tabs.find(|tab| matches!(tab, Tab::Diff(..)));
        tab.is_some_and(|tab| counts(app, &tab.tab_id(), "") == [3, 2])
    });
    with!(cx, |app, w, c| app.command(
        &Cmd("notifications.hideToasts"),
        w,
        c
    ));
    draw(cx, "editor-menus-sides");
    let old = view.read_with(cx, |app, _| {
        let doc = app.active_comparison()?.texts().next()?;
        Some(app.surface_of(&doc.editor)?.area())
    });
    let corner = old.expect("the original is on the screen").bottom_right();
    let last = corner - point(px(14. + 4. + 12.), px(18. + 2. + 10.));
    click(cx, MouseButton::Left, last, false);
    wait_for!(|app: &Workbench, _: &App| told(app, r#"["restore","old.txt"]"#));

    // In the headers of a list of files.
    run(cx, "around.compare");
    wait_for!(|app: &Workbench, cx: &App| in_headers(app, cx) == [(0, false), (1, true)]);
    wait_for!(|app: &Workbench, _: &App| {
        let page = app.active_multi_diff().unwrap();
        let count = |(uri, _)| counts(app, &page.id.to_string(), uri);
        page.shown_files().map(count).eq([[0, 0], [3, 2]])
    });
    draw(cx, "editor-menus-files");
    let viewed = place(cx, FILES, "around.viewed");
    click(cx, MouseButton::Left, viewed.center(), false);
    wait_for!(|app: &Workbench, _: &App| told(app, r#"["viewed","new.txt"]"#));
    click(cx, MouseButton::Right, viewed.center(), false);
    choose(cx, "Hide 'Mark as Viewed'");
    assert_eq!(view.read_with(cx, in_headers), [(0, false), (0, true)]);
    println!(
        "Verified menus around an editor: the button that runs a file with its list, its Alt command and a way to hide it, the menu beside a line, buttons over a text, over both sides of a comparison and in a list of files, and what is in the menu bar."
    );
}
