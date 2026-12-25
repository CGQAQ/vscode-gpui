//! Closing several tabs, switching between them, locked groups, the editor
//! limit, dropping tabs on editors and the look of the tab bar.
use super::*;
use gpui::AsyncApp;

fn configure(root: &Path, rows: &str) {
    fs::write(
        root.join(".vscode/settings.json"),
        format!("{{\n{rows}\n}}"),
    )
    .unwrap();
}

pub(super) fn prepare(root: &Path) {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    configure(root, "");
    for name in ["a", "b", "c", "d", "e", "f"] {
        fs::write(root.join(name).with_extension("txt"), format!("{name}\n")).unwrap();
    }
    for name in ["one", "two"] {
        fs::create_dir(root.join(name)).unwrap();
        fs::write(root.join(name).join("index.html"), "<p>\n").unwrap();
    }
}

/// The answers to the questions, in the order in which they are asked.
pub(super) fn answer(n: usize, text: &str) -> usize {
    let (question, answer) = [
        (
            "Do you want to save the changes to the following 2 files?",
            1,
        ),
        (
            "Do you want to save the changes to the following 2 files?",
            0,
        ),
        (
            "Do you want to save the changes to the following 6 files?",
            2,
        ),
    ][n];
    assert_eq!(text, question);
    answer
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32, gpui::Modifiers),
) {
    let file = |name: &str| root.join(name).with_extension("txt");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(path, Some(Pos::default()), w, cx));
                app.keep_preview(app.active, cx);
                app.focus_editor(w, cx);
            })
            .unwrap()
    };
    let edit = |cx: &mut AsyncApp, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let model = app.model_index(app.active).unwrap();
                let editor = app.tabs[model].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.replace_all(text, w, cx))
            })
            .unwrap();
    };
    // The names in each group. The selected tab has a star.
    let strips = |app: &Workbench| {
        (0..app.groups.len())
            .map(|group| {
                let names = app.groups.indices(group).iter().map(|&ix| {
                    let star = app.groups.selected(group) == Some(ix);
                    let name = app.tab_name(ix);
                    format!(
                        "{}{}",
                        name.trim_end_matches(".txt"),
                        if star { "*" } else { "" }
                    )
                });
                names.collect::<Vec<_>>().join(" ")
            })
            .collect::<Vec<_>>()
            .join(" | ")
    };
    macro_rules! expect {
        ($text:expr) => {
            view.read_with(cx, |app, _| assert_eq!(strips(app), $text))
        };
    }
    macro_rules! wait {
        ($text:expr) => {
            wait_until!(view, cx, |app: &Workbench, _: &App| strips(app) == $text)
        };
    }
    let set = |cx: &mut AsyncApp, rows: &str| {
        configure(root, rows);
        view.update(cx, |app, cx| {
            app.settings = settings::Settings::load(&app.workspace.project, true).unwrap();
            app.apply_settings(cx);
        });
    };
    command(cx, closing::ALL);
    expect!("");

    // One question covers both changed files, and Cancel keeps every tab.
    for name in ["a", "b", "c", "d"] {
        open(cx, &file(name));
        if matches!(name, "b" | "c") {
            edit(cx, "new\n");
        }
    }
    expect!("a b c d*");
    command(cx, closing::OTHERS);
    wait_until!(view, cx, |_: &Workbench, cx: &App| modal::prompt_count(cx)
        == 1);
    expect!("a b c d*");
    command(cx, closing::OTHERS);
    wait!("d*");
    for name in ["b", "c"] {
        assert_eq!(fs::read_to_string(file(name)).unwrap(), "new\n");
    }

    // The shortcut leaves a pinned tab for the last used one that may close.
    command(cx, "group.pin");
    for name in ["a", "b", "c"] {
        open(cx, &file(name));
    }
    expect!("d a b c*");
    command(cx, closing::LEFT);
    expect!("d c*");
    open(cx, &file("d"));
    for names in ["d c*", "d*", "d*"] {
        key(cx, "cmd-w");
        expect!(names);
    }
    command(cx, closing::PINNED);
    expect!("");

    // Shortcuts by number, by place and by the last use.
    for name in ["a", "b", "c", "d"] {
        open(cx, &file(name));
    }
    let number = |mac, other| {
        if cfg!(target_os = "macos") {
            mac
        } else {
            other
        }
    };
    key(cx, number("ctrl-2", "alt-2"));
    expect!("a b* c d");
    key(cx, number("ctrl-0", "alt-0"));
    expect!("a b c d*");
    command(cx, editor_walk::NEXT);
    expect!("a* b c d");
    // The order is a, d, b, c now. Each step goes one further back.
    command(cx, editor_walk::OLDER);
    expect!("a b c d*");
    command(cx, editor_walk::OLDER);
    expect!("a b* c d");
    command(cx, editor_walk::NEWER);
    expect!("a b c d*");

    // A locked group keeps its editors. Files open in the other one.
    command(cx, "split");
    expect!("a b c d* | d*");
    command(cx, group_merge::LOCK);
    draw(cx, "tabs-locked");
    open(cx, &file("e"));
    expect!("a b c d e* | d*");
    // Everything is locked, so a new group opens.
    command(cx, group_merge::LOCK);
    open(cx, &file("f"));
    expect!("a b c d e* | f* | d*");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.groups.locked_groups(), [0, 2]);
        let locked = |ix| app.tab_context(ix, cx).unwrap()["groupLocked"] == true;
        assert!(locked(0) && !locked(app.active));
    });
    // A file that the locked group has already may be shown there.
    command(cx, "group.next");
    open(cx, &file("d"));
    expect!("a b c d e* | f* | d*");
    view.read_with(cx, |app, _| assert_eq!(app.groups.focused(), 2));

    // Close the middle group, then join the rest.
    command(cx, "group.previous");
    command(cx, group_merge::REMOVE);
    expect!("a b c d e* | d f*");
    command(cx, closing::OTHERS);
    expect!("a b c d e* | f*");
    command(cx, group_merge::JOIN);
    expect!("a b c d e f*");
    // The only group stays locked until somebody unlocks it.
    view.read_with(cx, |app, _| assert!(app.groups.locked(0)));
    command(cx, group_merge::UNLOCK);
    view.read_with(cx, |app, _| assert!(!app.groups.locked(0)));

    // The file opens beside a view in another group, unless the setting asks
    // for the one that exists.
    command(cx, "split");
    open(cx, &file("a"));
    expect!("a b c d e f* | f a*");
    set(cx, "\"workbench.editor.revealIfOpen\": true");
    open(cx, &file("b"));
    expect!("a b* c d e f | f a*");
    set(cx, "");
    command(cx, closing::OTHER_GROUPS);
    expect!("a b* c d e f");

    // Drop a tab on an edge, in the middle and on the editor it came from.
    let area = view
        .downgrade()
        .update_in(cx, |app, w, _| app.editor_area(w))
        .unwrap();
    let (left, [width, height]) = area;
    let plain = gpui::Modifiers::default();
    let tab = (left + 30., 52.);
    drag(cx, tab.0, tab.1, left + width - 20., height / 2., plain);
    expect!("b* c d e f | a*");
    drag(cx, tab.0, tab.1, left + width * 0.75, height / 2., plain);
    expect!("c d e f* | a b*");
    // The press shows it, and nothing else happens.
    drag(cx, tab.0, tab.1, left + width * 0.25, height / 2., plain);
    expect!("c* d e f | a b*");
    // Near the bottom of a group, but the modifier turns splitting off.
    let flip = if cfg!(target_os = "macos") {
        gpui::Modifiers::shift()
    } else {
        gpui::Modifiers::alt()
    };
    drag(cx, tab.0, tab.1, left + width * 0.75, height + 20., flip);
    expect!("d e f* | a b c*");
    drag(cx, tab.0, tab.1, left + width * 0.75, height + 20., plain);
    expect!("e f* | a b c* | d*");
    command(cx, closing::ALL_GROUPS);
    expect!("");

    // Only the tabs used longest ago close, never changed or pinned ones.
    set(
        cx,
        "\"workbench.editor.limit.enabled\": true, \"workbench.editor.limit.value\": 3",
    );
    open(cx, &file("a"));
    command(cx, "group.pin");
    open(cx, &file("b"));
    edit(cx, "changed\n");
    for name in ["c", "d", "e"] {
        open(cx, &file(name));
    }
    wait!("a b e*");
    set(cx, "");
    open(cx, &file("b"));
    edit(cx, "new\n");
    open(cx, &file("e"));
    wait_until!(view, cx, |app: &Workbench, _: &App| !app
        .tabs
        .iter()
        .any(Tab::dirty));

    // Another program deletes a file. Its tab follows the setting.
    fs::remove_file(file("e")).unwrap();
    set(cx, "\"workbench.editor.closeOnFileDelete\": true");
    wait!("a b*");
    command(cx, closing::ALL_GROUPS);

    // A new limit also closes tabs that are open already.
    for name in ["a", "b", "c", "d"] {
        open(cx, &file(name));
    }
    wait!("a b c d*");
    set(
        cx,
        "\"workbench.editor.limit.enabled\": true, \"workbench.editor.limit.value\": 2",
    );
    wait!("c d*");
    set(cx, "");
    command(cx, closing::ALL_GROUPS);

    // Names come from the first line, a rule or the folder.
    set(
        cx,
        r#""workbench.editor.customLabels.patterns": { "**/a.txt": "${filename} in ${dirname}" }"#,
    );
    command(cx, "new");
    edit(cx, "Meeting notes\nMonday\n");
    for path in ["one/index.html", "two/index.html", "a.txt"] {
        open(cx, &root.join(path));
    }
    let folder = root.file_name().unwrap().to_string_lossy().into_owned();
    wait!(format!(
        "Meeting notes index.html index.html a in {folder}*"
    ));
    view.read_with(cx, |app, _| {
        assert_eq!(app.new_file_name(0).unwrap(), "Meeting notes")
    });
    draw(cx, "tabs-names");
    command(cx, "group.pin");
    let looks = [
        (
            "tabs-compact",
            r#""window.density.editorTabHeight": "compact", "workbench.editor.pinnedTabSizing": "compact",
            "workbench.editor.showTabIndex": true, "workbench.editor.tabActionLocation": "left",
            "workbench.editor.highlightModifiedTabs": true, "workbench.editor.labelFormat": "short""#,
        ),
        (
            "tabs-fixed",
            r#""workbench.editor.tabSizing": "fixed", "workbench.editor.pinnedTabsOnSeparateRow": true,
            "workbench.editor.showIcons": false, "workbench.editor.labelFormat": "long""#,
        ),
        (
            "tabs-single",
            r#""workbench.editor.showTabs": "single", "workbench.editor.editorActionsLocation": "hidden""#,
        ),
        ("tabs-none", r#""workbench.editor.showTabs": "none""#),
    ];
    for (name, rows) in looks {
        set(cx, rows);
        draw(cx, name);
    }
    set(cx, "");
    // More tabs than fit in one row.
    for name in ["b", "c", "d", "f", "e"] {
        fs::write(file(name), "text\n").unwrap();
        open(cx, &file(name));
        command(cx, "new");
        edit(cx, &format!("A longer name for {name}\n"));
    }
    set(cx, "\"workbench.editor.wrapTabs\": true");
    draw(cx, "tabs-wrap");

    // The commands change the setting that hides the tabs.
    command(cx, "workbench.action.hideEditorTabs");
    view.read_with(cx, |app, _| assert_eq!(app.tab_mode(), "none"));
    command(cx, "workbench.action.showMultipleEditorTabs");
    view.read_with(cx, |app, _| assert_eq!(app.tab_mode(), "multiple"));
    command(cx, closing::ALL_GROUPS);
    wait!("");
    draw(cx, "tabs-empty");
    println!(
        "Verified closing several tabs, pinned and recent tabs, locked and joined groups, dropping tabs on editors, the editor limit, deleted files, tab names and the look of the tab bar."
    );
}
