//! Editors that are split in their tab: both halves, the keyboard, the mouse,
//! their sizes, copies, a restart, and default settings beside your own.
use super::*;
use crate::workbench::halves::{
    self, DIRECTION, FIRST, JOIN, LAYOUT, OTHER, SECOND, SHOW_DEFAULT_KEYS, SPLIT, SPLIT_JSON,
};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("halves");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let lines: String = (1..=200).map(|line| format!("line {line}\n")).collect();
    fs::write(base.join("long.txt"), lines).unwrap();
    let code: String = (1..=60)
        .map(|n| format!("function f{n}(value) {{\n  return value + {n};\n}}\n"))
        .collect();
    fs::write(base.join("code.js"), code).unwrap();
    fs::write(
        base.join(".vscode/settings.json"),
        "{\n  \"editor.tabSize\": 3\n}\n",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("long.txt").into()],
        extensions: vec![],
    }
}

/// The editors of the first and the second half of the active tab.
fn halves_of(app: &Workbench) -> [Entity<EditorState>; 2] {
    let half = app.half(app.active).expect("not split");
    let own = app.tabs[app.active].editor().unwrap().clone();
    let other = half.other.editor().clone();
    if half.second {
        [other, own]
    } else {
        [own, other]
    }
}

fn line(editor: &Entity<EditorState>, cx: &App) -> u32 {
    editor.read(cx).cursor_position().line + 1
}

#[allow(clippy::too_many_lines)]
pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
    drag: impl Fn(&mut AsyncApp, [f32; 2], [f32; 2]),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("halves")).unwrap();
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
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
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let lines = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| halves_of(app).map(|editor| line(&editor, cx)))
    };
    // Which half has the keyboard.
    let focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                halves_of(app).map(|editor| editor.focus_handle(cx).is_focused(w))
            })
            .unwrap()
    };
    let bounds = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            halves_of(app).map(|editor| {
                let at = editor.read(cx).input_bounds();
                [at.left(), at.top(), at.size.width, at.size.height].map(f32::from)
            })
        })
    };
    let texts = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            halves_of(app).map(|editor| editor.read(cx).text().to_string())
        })
    };
    let is_split = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.half(app.active).is_some());
    let offered =
        |cx: &mut AsyncApp, id: &'static str| view.read_with(cx, |app, _| app.offers_halves(id));

    wait_for!(|app: &Workbench, _: &App| !app.tabs.is_empty());
    open(cx, &base.join("long.txt"));
    assert!(offered(cx, SPLIT) && !offered(cx, JOIN) && !offered(cx, FIRST));

    // The keys split the editor and put it together again.
    press(cx, "cmd-k");
    press(cx, "cmd-shift-\\");
    assert!(is_split(cx));
    assert_eq!(focused(cx), [false, true]);
    draw(cx, "halves");
    press(cx, "cmd-k");
    press(cx, "cmd-shift-\\");
    assert!(!is_split(cx));
    run(cx, SPLIT);

    // Each half has its own place, and typing changes both.
    press(cx, "cmd-end");
    assert_eq!(lines(cx), [1, 201]);
    press(cx, "z");
    let [first, second] = texts(cx);
    assert!(first.ends_with("line 200\nz") && first == second);
    draw(cx, "halves-typed");
    run(cx, FIRST);
    assert_eq!(focused(cx), [true, false]);
    assert_eq!(lines(cx), [1, 201]);
    press(cx, "y");
    let [first, second] = texts(cx);
    assert!(first.starts_with("yline 1\n") && first == second);
    // Both steps can be undone from either half.
    press(cx, "cmd-z");
    press(cx, "cmd-z");
    let [first, second] = texts(cx);
    assert!(first.starts_with("line 1\n") && first.ends_with("line 200\n") && first == second);
    // Undo went to the last change.
    press(cx, "cmd-home");
    run(cx, OTHER);
    assert_eq!(focused(cx), [false, true]);
    run(cx, SECOND);
    assert_eq!(focused(cx), [false, true]);

    // A click chooses a half and puts the cursor there.
    press(cx, "cmd-end");
    let [first, second] = bounds(cx);
    assert!((first[2] - second[2]).abs() < 30. && second[0] > first[0] + first[2]);
    let height = view.read_with(cx, |app, _| app.metrics(None, "plaintext").height);
    click(cx, first[0] + 90., first[1] + height * 4.5, 1);
    draw(cx, "");
    assert_eq!(focused(cx), [true, false]);
    assert_eq!(lines(cx), [5, 201]);
    // A selection with the mouse stays.
    let y = second[1] + second[3] / 2.;
    drag(
        cx,
        [second[0] + 70., y],
        [second[0] + 110., y + height * 2.],
    );
    draw(cx, "halves-selected");
    assert_eq!(focused(cx), [false, true]);
    let selected = view.read_with(cx, |app, cx| {
        halves_of(app).map(|editor| editor.read(cx).selected_text().to_string())
    });
    assert_eq!(selected[0], "");
    assert_eq!(selected[1].lines().count(), 3, "{selected:?}");

    // The divider moves, and a double click evens it.
    let whole = bounds(cx);
    let edge = view.read_with(cx, |app, _| {
        let area = app.half(app.active).unwrap().area.get();
        [f32::from(area.center().x), f32::from(area.center().y)]
    });
    drag(cx, edge, [edge[0] - 120., edge[1]]);
    draw(cx, "halves-dragged");
    let moved = bounds(cx);
    // The minimaps get another width too.
    assert!((whole[1][0] - moved[1][0] - 120.).abs() < 4., "{moved:?}");
    click(cx, edge[0] - 120., edge[1], 2);
    draw(cx, "");
    let share = view.read_with(cx, |app, _| app.half(app.active).unwrap().share);
    assert_eq!(share, 0.5);

    // One above the other.
    run(cx, LAYOUT);
    draw(cx, "halves-stacked");
    let value = view.read_with(cx, |app, _| app.settings.get(DIRECTION, "").clone());
    assert_eq!(value, "vertical");
    let [first, second] = bounds(cx);
    assert!(second[1] >= first[1] + first[3] && first[0] == second[0]);
    run(cx, LAYOUT);

    // Find looks in the half with the keyboard.
    run(cx, FIRST);
    press(cx, "cmd-f");
    draw(cx, "halves-find");
    for letter in ["1", "9", "9"] {
        press(cx, letter);
    }
    press(cx, "enter");
    press(cx, "escape");
    assert_eq!(lines(cx)[0], 199);
    assert_eq!(focused(cx), [true, false]);

    // A copy in another group is split too, and both follow the text.
    let split = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.halves.len());
    let tops = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let editors = app.tabs.iter().filter_map(|tab| tab.editor());
            let tops = editors.map(|editor| editor.read(cx).scroll_y_f64());
            tops.collect::<Vec<_>>()
        })
    };
    let top = tops(cx)[0];
    run(cx, "split");
    draw(cx, "halves-groups");
    assert!(top < 0.);
    assert_eq!(tops(cx), [top, top]);
    assert_eq!((split(cx), is_split(cx)), (2, true));
    press(cx, "cmd-home");
    press(cx, "q");
    view.read_with(cx, |app, cx| {
        for half in &app.halves {
            let text = half.other.editor().read(cx).text().to_string();
            assert!(text.starts_with("qline 1\n"));
        }
    });
    press(cx, "cmd-z");
    run(cx, "close");
    assert_eq!((split(cx), is_split(cx)), (1, true));

    // Highlighted code with folds and guides.
    open(cx, &base.join("code.js"));
    run(cx, SPLIT);
    press(cx, "cmd-end");
    draw(cx, "");
    draw(cx, "halves-code");

    // A restart brings both halves back.
    run(cx, FIRST);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.finish_session(false).unwrap();
            app.session.take();
            let launch = || Launch::from_args([base.as_os_str().to_owned()]).unwrap();
            let next = cx.new(|cx| Workbench::new(launch(), w, cx));
            next.update(cx, |app, cx| {
                assert_eq!(app.halves.len(), 2);
                assert_eq!(app.tab_name(app.active), "code.js");
                let place = halves_of(app).map(|editor| line(&editor, cx));
                assert_eq!(place, [1, 181]);
                app.session.take();
            });
        })
        .unwrap();
    run(cx, JOIN);
    assert!(!is_split(cx));
    assert_eq!(split(cx), 1);

    // Default settings beside those of the folder. They can't be changed.
    set(cx, SPLIT_JSON, json!(true));
    open(cx, &base.join(".vscode/settings.json"));
    wait_for!(|app: &Workbench, _: &App| app.half(app.active).is_some());
    draw(cx, "halves-settings");
    let defaults = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.defaults_in_front(app.active).is_some())
    };
    let all = view.read_with(cx, |app, cx| {
        let editor = app.half(app.active).unwrap().other.editor();
        editor.read(cx).text().to_string()
    });
    assert!(all.contains("\"editor.tabSize\": 4"));
    assert!(!defaults(cx));
    run(cx, OTHER);
    assert!(defaults(cx));
    let own = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap();
            (
                editor.read(cx).text().to_string(),
                app.tabs[app.active].dirty(),
            )
        })
    };
    let before = own(cx);
    press(cx, "x");
    press(cx, "cmd-/");
    run(cx, "format");
    assert_eq!(own(cx), before);
    press(cx, "cmd-f");
    for letter in ["t", "a", "b", "s", "i", "z", "e"] {
        press(cx, letter);
    }
    press(cx, "enter");
    draw(cx, "halves-settings-find");
    press(cx, "escape");
    let found = view.read_with(cx, |app, cx| {
        let editor = app.defaults_in_front(app.active).unwrap();
        editor.read(cx).selected_text().to_string()
    });
    assert_eq!(found.to_lowercase(), "tabsize");
    run(cx, OTHER);
    assert!(!defaults(cx));
    press(cx, "cmd-home");
    press(cx, "space");
    assert!(own(cx).0.starts_with(" {"));
    press(cx, "cmd-z");
    run(cx, "close");
    set(cx, SPLIT_JSON, json!(false));
    open(cx, &base.join(".vscode/settings.json"));
    assert!(!is_split(cx));
    run(cx, "close");

    // Default shortcuts in a group beside your own.
    set(cx, SHOW_DEFAULT_KEYS, json!(true));
    let groups = view.read_with(cx, |app, _| app.groups.len());
    run(cx, "keybindings");
    draw(cx, "halves-keys");
    let (count, left, name) = view.read_with(cx, |app, _| {
        let group = app.groups.focused();
        let left = app.groups.selected(group - 1).map(|ix| app.tab_name(ix));
        (app.groups.len(), left, app.tab_name(app.active))
    });
    assert_eq!((count, name.as_str()), (groups + 1, "keybindings.json"));
    assert_eq!(left.as_deref(), Some("Default Keybindings"));
    assert!(halves::handles(SPLIT));

    println!(
        "Verified editors that are split in their tab: both halves, keys, mouse, sizes, find, copies, a restart, and default settings and shortcuts beside your own."
    );
}
