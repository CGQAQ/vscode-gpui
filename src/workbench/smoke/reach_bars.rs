//! What is above the text of an editor and around the window can be used
//! without a mouse: title bars, notifications, comparisons of one and of many
//! files, a merge, the find boxes and the bar about unusual characters.
use super::*;
use crate::workbench::{notices, search::history::Field, source_control::git_fixture::run as git};
use editor_windows_probe::picture;
use gpui::{AnyWindowHandle, AsyncApp, KeyUpEvent, PlatformInput};
use reach_probe::unreached;
use screen_reader_probe::read;

const PLAIN: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("reach-bars")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    for name in ["other.txt", "plain.txt"] {
        fs::write(base.join(name), PLAIN).unwrap();
    }
    fs::write(base.join("fruit.ipynb"), notebook_find_probe::example()).unwrap();
    let letters = "let \u{430}b;\n".repeat(1001);
    fs::write(base.join("letters.js"), letters).unwrap();
    let texts = ["old", "theirs", "ours"].map(|side| format!("start\n{side}\nend\n"));
    merge_editor_probe::launch_with(&base, &base.join("notes.txt"), &texts);
    let changed = PLAIN.replace("two", "2").replace("nine", "9");
    fs::write(base.join("plain.txt"), changed).unwrap();
    fs::write(base.join("other.txt"), PLAIN.replace("five", "5")).unwrap();
    Launch {
        files: vec![base.join("plain.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![],
    }
}

/// Press a key in a window and let it go again, as a button needs it.
pub(super) fn strike(cx: &mut AsyncApp, window: AnyWindowHandle, name: &'static str) {
    picture(cx, window, "");
    window
        .update(cx, |_, w, cx| {
            let keystroke = keystroke(name, cx);
            w.dispatch_keystroke(keystroke.clone(), cx);
            w.draw(cx).clear(cx);
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        })
        .unwrap();
    picture(cx, window, "");
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
            cx.notify();
        });
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        update(cx, &|app, w, cx| {
            app.open_file(&path, None, w, cx);
        });
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        strike(cx, handle, name);
        draw(cx, "");
    };
    // The button with the keyboard.
    let here_in = |cx: &mut AsyncApp, window: AnyWindowHandle| -> String {
        let id = window.update(cx, |_, w, cx| view.read(cx).parts.links.focused(w));
        id.unwrap().map_or("none".into(), |id| id.to_string())
    };
    let here = |cx: &mut AsyncApp| here_in(cx, handle);
    let head = |cx: &mut AsyncApp, id: &str| {
        let id = SharedString::from(id.to_owned());
        update(cx, &|app, w, cx| {
            let focus = app.parts.links.focus(id.clone(), cx);
            w.focus(&focus, cx);
        });
        assert_eq!(here(cx), id.as_ref());
    };
    // The buttons of the only toolbar with such a name.
    let bar = |cx: &mut AsyncApp, start: &str| {
        let mut bars = view.read_with(cx, |app, _| app.parts.links.bars.like(start));
        assert_eq!(bars.len(), 1, "{start}: {bars:?}");
        let (_, ids) = bars.remove(0);
        ids
    };
    let find = |ids: &[String], part: &str| {
        let id = ids.iter().find(|id| id.contains(part));
        id.unwrap_or_else(|| panic!("{part}: {ids:?}")).clone()
    };
    let menu = || menu_key_probe::opened().pop().map(|menu| menu.0);
    let said = |tree: &Value| {
        let words = |key: &str| tree[key].as_str().unwrap_or_default().to_owned();
        (words("role"), words("label"))
    };
    // Only the mouse reaches these.
    let gaps = std::cell::RefCell::new(vec![]);
    let missing_of = |cx: &mut AsyncApp, place: &str, counts: &dyn Fn(&str) -> bool| {
        let app = view.downgrade();
        let all = app.update_in(cx, |_, w, _| unreached(w)).unwrap();
        let all = all.into_iter().filter(|line| counts(line));
        let all = all.map(|line| format!("{place}: {line}"));
        gaps.borrow_mut().extend(all);
    };
    let missing = |cx: &mut AsyncApp, place: &str| missing_of(cx, place, &|_| true);
    read(view, cx, &draw).await;
    let in_text = |cx: &mut AsyncApp| {
        let app = view.downgrade();
        app.update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor();
            editor.is_some_and(|editor| editor.focus_handle(cx).is_focused(w))
        })
        .unwrap()
    };
    wait_for!(|app: &Workbench, _: &App| !app.git.changes.is_empty());

    // Without menus the title bar begins with its first button.
    const TITLE: &str = "workbench.action.focusTitleBar";
    set(cx, "window.menuBarVisibility", json!("hidden"));
    menu_key_probe::opened();
    command(cx, TITLE);
    let center = bar(cx, "command-center-");
    assert_eq!(center.len(), 3, "{center:?}");
    assert_eq!(here(cx), center[0]);
    press(cx, "end");
    assert_eq!(here(cx), find(&center, "search"));
    let tree = read(view, cx, &draw).await;
    let (role, label) = said(tree.at("gpui_focus").unwrap());
    assert!(role == "Button" && label.starts_with("Search"), "{label}");
    draw(cx, "reach-title");
    missing(cx, "title");
    press(cx, "shift-f10");
    assert!(menu().is_some());
    press(cx, "tab");
    let layout = bar(cx, "layout");
    assert!(layout.contains(&here(cx)), "{} {layout:?}", here(cx));
    head(cx, &center[2]);
    press(cx, "enter");
    assert!(view.read_with(cx, |app, _| app.picker.is_some()));
    press(cx, "escape");

    // The same in a separate window.
    open(cx, "other.txt");
    command(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| {
        let windows = app.auxiliary_windows();
        windows.len() == 1 && windows[0].window.is_some()
    });
    let window = view.read_with(cx, |app, _| app.auxiliary_windows()[0].window.unwrap());
    picture(cx, window, "");
    window
        .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(TITLE)), cx))
        .unwrap();
    picture(cx, window, "");
    let first = here_in(cx, window);
    assert!(first.starts_with("command-center-"), "{first}");
    assert_ne!(first, center[0]);
    strike(cx, window, "end");
    assert!(here_in(cx, window).ends_with("-search"));
    picture(cx, window, "reach-title-window");
    update(cx, &|app, w, cx| {
        app.turn_home(w, cx);
    });
    window.update(cx, |_, w, _| w.remove_window()).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.auxiliary_windows().is_empty());

    // The list of notifications: links, buttons, and what is above it.
    let link = url::Url::from_file_path(base.join("other.txt")).unwrap();
    for text in ["First of two".into(), format!("See [its log]({link}#L3).")] {
        view.update(cx, |app, cx| {
            let source = notices::model::Source {
                id: Some("example.reader".into()),
                label: "Reader".into(),
            };
            app.extension_message(None, "info", text.clone(), Some(source), cx);
        });
    }
    command(cx, notices::SHOW);
    let focus = view.read_with(cx, |app, _| app.notices.focus.clone());
    let in_list = |cx: &mut AsyncApp| {
        let focus = focus.clone();
        handle
            .update(cx, move |_, w, _| focus.is_focused(w))
            .unwrap()
    };
    assert!(in_list(cx));
    press(cx, "tab");
    let tree = read(view, cx, &draw).await;
    assert_eq!(
        tree.at("active_descendant_focus").map(&said),
        Some(("Link".into(), "its log".into()))
    );
    draw(cx, "reach-notices");
    missing(cx, "notifications");
    press(cx, "shift-tab");
    press(cx, "shift-tab");
    let above = bar(cx, notices::CENTER);
    assert!(above.contains(&here(cx)), "{} {above:?}", here(cx));
    press(cx, "end");
    draw(cx, "reach-notices-header");
    press(cx, "tab");
    assert!(in_list(cx));
    press(cx, "tab");
    let control = view.read_with(cx, |app, _| app.notices.control());
    assert_eq!(control, Some(notices::model::Control::Link(0)));
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let front = app.tabs.get(app.active).and_then(Tab::path);
        front.is_some_and(|path| path.ends_with("other.txt"))
    });
    command(cx, notices::CLEAR_ALL);

    // One file beside what Git has.
    let index = || git(&base, &["show", ":plain.txt"]);
    open(cx, "plain.txt");
    command(cx, "git.openChange");
    let shown = |app: &Workbench| match app.front_tab() {
        Some(Tab::Diff(diff, _)) if diff.partial.is_some() => Some(diff.shown().current),
        _ => None,
    };
    wait_for!(|app: &Workbench, _: &App| shown(app).is_some());
    view.update(cx, |app, cx| {
        app.read_comparisons_only(true);
        cx.notify();
    });
    draw(cx, "");
    let tools = bar(cx, "compared-");
    head(cx, &tools[0]);
    press(cx, "right");
    assert_eq!(here(cx), find(&tools, "Next Change"));
    let before = view.read_with(cx, |app, _| shown(app));
    press(cx, "enter");
    let after = view.read_with(cx, |app, _| shown(app));
    assert_ne!(before, after);
    draw(cx, "reach-comparison");
    // Up and Down choose a line.
    missing_of(cx, "comparison", &|line| !line.contains("git-diff-line"));
    press(cx, "end");
    press(cx, "space");
    assert_eq!(menu().as_deref(), Some("diff-more"));
    let hunk = bar(cx, "change-");
    assert!(hunk.len() >= 2, "{hunk:?}");
    let old = index();
    head(cx, &find(&hunk, "git.stageChange"));
    press(cx, "enter");
    for _ in 0..100 {
        if index() != old {
            break;
        }
        draw(cx, "");
        let wait = cx.background_executor().timer(Duration::from_millis(40));
        wait.await;
    }
    assert_ne!(index(), old);

    // Many files. Tab goes from the list to the buttons of the active one.
    command(cx, "workbench.action.closeAllEditors");
    command(cx, "git.viewChanges");
    wait_for!(|app: &Workbench, _: &App| {
        app.active_multi_diff()
            .is_some_and(|page| !page.sight().is_empty() && !page.busy())
    });
    let many = bar(cx, "many-");
    head(cx, &many[0]);
    press(cx, "right");
    assert_eq!(here(cx), many[1]);
    press(cx, "enter");
    let active = |app: &Workbench| app.active_multi_diff().unwrap().cursor();
    assert!(view.read_with(cx, |app, _| active(app).is_some()));
    press(cx, "end");
    press(cx, "enter");
    assert_eq!(menu().as_deref(), Some("changed-files-more"));
    update(cx, &|app, w, cx| {
        let focus = app.active_multi_diff().unwrap().focus.clone();
        w.focus(&focus, cx);
    });
    press(cx, "tab");
    assert_eq!(here(cx), "many-file-fold");
    let folded = |app: &Workbench| {
        let (name, _) = active(app).unwrap();
        let sight = app.active_multi_diff().unwrap().sight();
        let file = sight.into_iter().find(|file| file.name == name);
        file.unwrap().collapsed
    };
    assert!(!view.read_with(cx, |app, _| folded(app)));
    press(cx, "enter");
    assert!(view.read_with(cx, |app, _| folded(app)));
    press(cx, "end");
    assert_eq!(here(cx), "many-file-open");
    draw(cx, "reach-many");
    // The other files get their buttons when they are chosen.
    missing_of(cx, "many files", &|line| !line.contains("many-"));
    press(cx, "home");
    press(cx, "space");
    assert!(!view.read_with(cx, |app, _| folded(app)));
    press(cx, "shift-tab");
    assert_eq!(here(cx), "none");

    // The find box: the fields, their options, and the buttons after them.
    command(cx, "workbench.action.closeAllEditors");
    open(cx, "other.txt");
    update(cx, &|app, w, cx| app.focus_editor(w, cx));
    let finder = |app: &Workbench, cx: &App| {
        let id = app.tabs[app.active].editor().unwrap().entity_id();
        finder::of(id, cx).unwrap()
    };
    let at = |cx: &mut AsyncApp| -> (String, String) {
        let app = view.downgrade();
        let tree = app.update_in(cx, |_, w, _| w.debug_a11y_tree_json().unwrap());
        let tree: Value = serde_json::from_str(&tree.unwrap()).unwrap();
        let focus = tree["gpui_focus"].as_str().unwrap_or_default();
        said(&tree["nodes"][focus]["aria"])
    };
    press(cx, "cmd-f");
    press(cx, "e");
    press(cx, "tab");
    let (role, label) = at(cx);
    assert!(label.starts_with("Match Case"), "{role} {label}");
    press(cx, "enter");
    view.read_with(cx, |app, cx| {
        assert!(finder(app, cx).read(cx).options.case);
    });
    // The keyboard stays, and Space turns it off again.
    press(cx, "space");
    view.read_with(cx, |app, cx| {
        assert!(!finder(app, cx).read(cx).options.case);
    });
    let mut seen = vec![at(cx).1];
    while !seen.last().unwrap().starts_with("Close") && seen.len() < 12 {
        press(cx, "tab");
        seen.push(at(cx).1);
    }
    let names: Vec<_> = seen
        .iter()
        .map(|name| name.split(" (").next().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "Match Case",
            "Match Whole Word",
            "Use Regular Expression",
            "Previous Match",
            "Next Match",
            "Find in Selection",
            "Close"
        ]
    );
    press(cx, "shift-tab");
    press(cx, "shift-tab");
    let count =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| finder(app, cx).read(cx).label().0);
    let before = count(cx);
    press(cx, "enter");
    assert_ne!(count(cx), before);
    assert!(at(cx).1.starts_with("Next Match"));
    draw(cx, "reach-find");
    missing(cx, "find");
    // The keys of the box work on its buttons, too.
    press(cx, "f3");
    assert!(at(cx).1.starts_with("Next Match"));
    for _ in 0..3 {
        press(cx, "tab");
    }
    assert!(in_text(cx));
    press(cx, "cmd-f");
    press(cx, "shift-tab");
    assert_eq!(at(cx).1, "Toggle Replace");
    press(cx, "enter");
    press(cx, "tab");
    press(cx, "tab");
    let field = |app: &Workbench, w: &Window, cx: &App| finder(app, cx).read(cx).focused(w, cx);
    let app = view.downgrade();
    let second = app.update_in(cx, |app, w, cx| field(app, w, cx)).unwrap();
    assert_eq!(second, Some(Field::Replacement));
    press(cx, "tab");
    draw(cx, "reach-replace");
    press(cx, "escape");
    assert!(in_text(cx));

    // The one of a notebook goes from left to right.
    open(cx, "fruit.ipynb");
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.tabs.get(app.active), Some(Tab::Notebook(book)) if book.code().next().is_some())
    });
    command(cx, finder::FIND);
    for letter in ["a", "p"] {
        press(cx, letter);
    }
    press(cx, "tab");
    assert!(here(cx).ends_with(finder::CASE), "{}", here(cx));
    for _ in 0..3 {
        press(cx, "tab");
    }
    assert!(here(cx).ends_with("find-filters"), "{}", here(cx));
    press(cx, "enter");
    assert_eq!(menu().as_deref(), Some("notebook-find-filters"));
    press(cx, "tab");
    press(cx, "tab");
    assert!(here(cx).ends_with(finder::NEXT), "{}", here(cx));
    let hit = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
                return String::new();
            };
            book.found(cx)
        })
    };
    let before = hit(cx);
    press(cx, "enter");
    assert_ne!(hit(cx), before);
    assert!(here(cx).ends_with(finder::NEXT));
    draw(cx, "reach-notebook-find");
    let in_box = |line: &str| line.contains("notebook-find") || line.contains("Match");
    missing_of(cx, "find in a notebook", &in_box);
    press(cx, "escape");
    assert_eq!(here(cx), "none");

    // A merge has toolbars above its sides and above the result.
    open(cx, "notes.txt");
    command(cx, "git.openMergeEditor");
    wait_for!(|app: &Workbench, _: &App| app.active_merge().is_some());
    for ix in 0..2 {
        let side = bar(cx, &format!("merge-side-{ix}-"));
        assert_eq!(side.len(), 2, "{side:?}");
    }
    let result = bar(cx, "merge-result-");
    head(cx, &result[0]);
    press(cx, "end");
    assert_eq!(here(cx), find(&result, "abort"));
    draw(cx, "reach-merge");
    // What is above a conflict has commands, and no stop in VS Code either.
    missing_of(cx, "merge", &|line| !line.contains("Name(\\\"merge-"));
    let side = bar(cx, "merge-side-0-");
    head(cx, &side[0]);
    let open_count = |app: &Workbench| app.active_merge().unwrap().open_conflicts();
    assert_eq!(view.read_with(cx, |app, _| open_count(app)), 1);
    press(cx, "enter");
    assert_eq!(view.read_with(cx, |app, _| open_count(app)), 0);

    // Too many unusual characters.
    open(cx, "letters.js");
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].editor();
        let marks = editor.and_then(|editor| app.lookalikes.of(editor.entity_id()));
        marks.is_some_and(|marks| marks.read(cx).crowd().is_some())
    });
    let id = view.read_with(cx, |app, _| {
        app.tabs[app.active].editor().unwrap().entity_id()
    });
    head(cx, &format!("letter-banner-link-{id}"));
    draw(cx, "reach-letters");
    missing(cx, "unusual characters");
    press(cx, "tab");
    assert_eq!(here(cx), format!("letter-banner-close-{id}"));
    press(cx, "enter");
    assert!(in_text(cx));

    let gaps = gaps.take();
    assert!(
        gaps.is_empty(),
        "only the mouse reaches these:\n{}",
        gaps.join("\n")
    );
    println!(
        "Verified without a mouse the title bars of two windows, notifications with links, the toolbars of comparisons and of a merge, the find boxes and the bar about unusual characters."
    );
}
