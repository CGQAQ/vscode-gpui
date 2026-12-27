//! The settings of editors in comparisons, in lists of changes and in the
//! merge editor: space, scroll bars, scrolling in steps, selections and pasted
//! text. Every editor of a file also shows what tests have run in it.
use super::{editor_windows_probe::picture as paint, *};
use crate::workbench::diff::{
    commands as ids,
    many::{Entry, Opening, contents},
    probe::Scrolled,
};
use gpui::{AsyncApp, PlatformInput, ScrollDelta, ScrollEvent, point};
use source_control::merge;

const COVERED: &str = "😀test();\nmissed();\nbranch();\nexample();\n";
const WORD: usize = 30;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("side-settings")
}

/// Lines 2, 41 and 75 change. Line 6 is longer in the original.
fn texts() -> [String; 2] {
    let line = |at: usize| format!("const name_{at} = 'again';\n");
    let mut old: Vec<String> = (1..=80).map(line).collect();
    let mut new = old.clone();
    for text in [&mut old, &mut new] {
        text[WORD + 1] = "call(again, name_32);\n".into();
    }
    old[5] = format!("// {}\n", "a long line ".repeat(60));
    new[5] = format!("// {}\n", "a long line ".repeat(16));
    new[1] = "const other_2 = 'two';\n".into();
    new[40] = "const other_41 = 'forty';\nconst more = 'again';\n".into();
    new[74] = "function run() {\n\n}\n".into();
    [old.concat(), new.concat()]
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let conflict = merge_editor_probe::texts();
    let mut launch = merge_editor_probe::launch_with(&base, &base.join("notes.txt"), &conflict);
    let [left, right] = texts();
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    write("left.js", &left);
    write("right.js", &right);
    write("wide.js", &right);
    write("test.js", COVERED);
    write("before.js", &COVERED.replace("missed", "earlier"));
    let extension = root.with_file_name("side-format");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"format","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        "const { languages, TextEdit } = require('vscode');
exports.activate = context => context.subscriptions.push(
  languages.registerDocumentRangeFormattingEditProvider('javascript', {
    provideDocumentRangeFormattingEdits: (doc, range) =>
      [TextEdit.replace(range, doc.getText(range).replace(/ *= */g, ' = '))],
  }));
",
    )
    .unwrap();
    let coverage = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/coverage-fixture");
    launch.disable_extensions = false;
    launch.extensions = vec![coverage, extension];
    launch.files.clear();
    launch
}

fn near(left: f32, right: f32) -> bool {
    (left - right).abs() < 1.5
}

/// The parts of the screen with a file that show what ran in it.
fn covered(app: &Workbench) -> Vec<bool> {
    let shown = (0..app.groups.len()).flat_map(|group| {
        let ix = app.groups.selected(group).unwrap();
        let editor = |ix: usize| app.coverage.hits(app.tabs[ix].editor()?).map(|_| true);
        match &app.tabs[ix] {
            Tab::Diff(diff, _) => [true, false].map(|old| diff.behind(old, app).1).to_vec(),
            _ => vec![editor(ix).unwrap_or_default()],
        }
    });
    shown.collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
            draw(cx, "");
        }};
    }
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let compare = |cx: &mut AsyncApp, old: &str, new: &str| {
        let [old, new] = [old, new].map(|name| base.join(name));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.compare_files(old, new, w, cx))
            .unwrap();
    };
    let state = |cx: &mut AsyncApp| -> Scrolled {
        view.read_with(cx, |app, cx| app.compared().unwrap().scrolled(cx))
    };
    let sight =
        |cx: &mut AsyncApp, old| view.read_with(cx, |app, _| app.compared().unwrap().in_sight(old));
    let wheel = |cx: &mut AsyncApp, (x, y): (f32, f32)| {
        let at = view.read_with(cx, |app, _| {
            let old = app.compared().unwrap().number(true, 0);
            old.map(|at| at + point(px(120.), px(60.)))
        });
        let at = at.unwrap_or_else(|| point(px(420.), px(300.)));
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let event = ScrollEvent {
                        position: at,
                        delta: ScrollDelta::Lines(point(x, y)),
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::Scroll(event), cx);
                });
            })
            .unwrap();
        for _ in 0..3 {
            draw(cx, "");
        }
    };

    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("gpui.coverage-fixture")
            && app.is_loaded("fixture.format")
    );
    run(cx, "sidebar");
    compare(cx, "left.js", "right.js");
    wait_for!(|app: &Workbench, _: &App| app
        .compared()
        .is_some_and(|diff| diff.is_live() && !diff.shown().busy && diff.shown().split));

    // Both sides scroll until the last line is at the top.
    let first = state(cx);
    assert_eq!(first.after, (first.height / first.tall) as usize - 1);
    wheel(cx, (0., -900.));
    let end = state(cx);
    assert!(near(end.down, end.most) && end.down > 0., "{end:?}");
    assert!(sight(cx, true).0 >= 79, "{:?}", sight(cx, true));
    assert!(near(end.live.unwrap().1, end.down), "{end:?}");
    draw(cx, "side-settings-end");

    // Without that there is only the space that the settings ask for.
    set(cx, "editor.scrollBeyondLastLine", json!(false));
    set(cx, "editor.padding.top", json!(30));
    set(cx, "editor.padding.bottom", json!(50));
    wheel(cx, (0., -900.));
    let end = state(cx);
    assert!(near(end.top, first.top + 30.), "{first:?} {end:?}");
    assert!((3..6).contains(&end.after), "{end:?}");
    assert!(near(end.live.unwrap().1, end.down), "{end:?}");
    assert_eq!(sight(cx, true).1, 79);
    draw(cx, "side-settings-space");
    wheel(cx, (0., 900.));
    draw(cx, "side-settings-top");

    // The bars have their own sizes, and a click beside a slider turns a page.
    for (name, value) in [
        ("vertical", json!("visible")),
        ("horizontal", json!("visible")),
        ("verticalScrollbarSize", json!(24)),
        ("horizontalScrollbarSize", json!(16)),
        ("scrollByPage", json!(true)),
    ] {
        set(cx, &format!("editor.scrollbar.{name}"), value);
    }
    let area = view.read_with(cx, |app, _| {
        let diff = app.compared().unwrap();
        let left = f32::from(diff.number(true, 0).unwrap().x);
        (left, diff.halves(), f32::from(diff.bottom()))
    });
    let (left, [old, new], bottom) = area;
    for _ in 0..8 {
        click(cx, left + old - 20., bottom - 8., 1);
        for _ in 0..3 {
            draw(cx, "");
        }
    }
    // The original has the longest line, so only its side goes on.
    let far = state(cx);
    let live = far.live.unwrap().0;
    assert!(live > 50. && far.across > live + 200., "{far:?}");
    draw(cx, "side-settings-bars");
    let right = left - 12. + old + new + 10.;
    click(cx, right, bottom - 30., 1);
    for _ in 0..3 {
        draw(cx, "");
    }
    let page = state(cx);
    assert!(near(page.down, page.height), "{page:?}");
    assert!(near(page.live.unwrap().1, page.down), "{page:?}");
    assert!(near(page.across, far.across), "{page:?}");
    for (name, value) in [
        ("vertical", json!("hidden")),
        ("horizontal", json!("hidden")),
        ("verticalScrollbarSize", json!(14)),
        ("scrollByPage", json!(false)),
    ] {
        set(cx, &format!("editor.scrollbar.{name}"), value);
    }
    draw(cx, "side-settings-no-bars");
    draw(cx, "");
    let same = state(cx);
    assert!(near(same.across, far.across), "{same:?}");
    wheel(cx, (900., 0.));
    wheel(cx, (0., 900.));
    assert_eq!(state(cx).across, 0.);

    // Commands reach a change over several frames, and the editor follows.
    set(cx, "editor.smoothScrolling", json!(true));
    run(cx, ids::PRIMARY);
    let start = state(cx).down;
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(ids::NEXT), w, cx);
            app.command(&Cmd(ids::NEXT), w, cx);
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "");
    let way = state(cx);
    assert!(way.glides, "{way:?}");
    for _ in 0..200 {
        draw(cx, "");
        if !state(cx).glides {
            break;
        }
    }
    draw(cx, "");
    let there = state(cx);
    assert!(!there.glides && there.down > start + 100., "{there:?}");
    assert!(way.down < there.down, "{way:?} {there:?}");
    assert!(near(there.live.unwrap().1, there.down), "{there:?}");
    let (from, to) = sight(cx, true);
    assert!(from < WORD && WORD < to, "{from} {to}");
    set(cx, "editor.smoothScrolling", json!(false));

    // A side that can't change marks the same text, as the other one.
    let double = |cx: &mut AsyncApp, old: bool| {
        let at = view.read_with(cx, |app, _| {
            app.compared()
                .unwrap()
                .letter(old, WORD, 17)
                .expect("in sight")
        });
        click(cx, at.x.into(), at.y.into(), 2);
        draw(cx, "");
        draw(cx, "");
    };
    let echoes = |cx: &mut AsyncApp, old| {
        view.read_with(cx, |app, _| app.compared().unwrap().behind(old, app).0)
    };
    double(cx, true);
    let selected =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.compared().unwrap().selected_text(cx));
    assert_eq!(selected(cx), (true, "again".into()));
    assert!(echoes(cx, true) > 70, "{}", echoes(cx, true));
    for _ in 0..3 {
        key(cx, "shift-down");
        draw(cx, "");
    }
    draw(cx, "side-settings-selected");
    double(cx, true);
    set(cx, "editor.selectionHighlight", json!(false));
    assert_eq!(echoes(cx, true), 0);
    set(cx, "editor.selectionHighlight", json!(true));
    draw(cx, "side-settings-same");
    for (blocks, inside) in [(false, "again"), (true, "again, name_32")] {
        set(cx, "editor.doubleClickSelectsBlock", json!(blocks));
        // They are read again when a grammar comes late.
        let knows = |app: &Workbench, _: &App| app.compared().unwrap().knows_brackets(true);
        loop {
            wait_for!(knows);
            if view.read_with(cx, knows) {
                break;
            }
        }
        let at = view.read_with(cx, |app, _| {
            app.compared().unwrap().letter(true, WORD + 1, 5).unwrap()
        });
        // The left half of the letter after the bracket.
        click(cx, f32::from(at.x) - 2., at.y.into(), 2);
        draw(cx, "");
        assert_eq!(selected(cx).1, inside);
    }
    // Both sides of a commit are only to be read.
    view.update(cx, |app, cx| {
        app.read_comparisons_only(true);
        cx.notify();
    });
    wait_for!(|app: &Workbench, _: &App| app.compared().is_some_and(|diff| !diff.is_live()));
    double(cx, false);
    assert_eq!(selected(cx), (false, "again".into()));
    assert!(echoes(cx, false) > 70, "{}", echoes(cx, false));
    set(cx, "editor.roundedSelection", json!(false));
    key(cx, "shift-down");
    key(cx, "shift-down");
    draw(cx, "side-settings-read-only");
    set(cx, "editor.roundedSelection", json!(true));
    view.update(cx, |app, cx| {
        app.read_comparisons_only(false);
        cx.notify();
    });
    wait_for!(|app: &Workbench, _: &App| app.compared().is_some_and(|diff| diff.is_live()));

    // Pasted lines get the indentation of their place, then an extension
    // formats what was pasted.
    let doc = |app: &Workbench| app.tabs[app.active].doc().map(|doc| doc.editor.clone());
    let put = |cx: &mut AsyncApp, text: &str| {
        let item = gpui::ClipboardItem::new_string(text.into());
        cx.update(|cx| clipboard::put(item, cx));
    };
    let place = |cx: &mut AsyncApp, after: &str| {
        view.update(cx, |app, cx| {
            doc(app).unwrap().update(cx, |state, cx| {
                let at = state.text().to_string().find(after).unwrap() + after.len();
                state.set_selections(vec![(at..at, false)], cx);
            });
        });
        draw(cx, "");
        draw(cx, "");
    };
    let text = |app: &Workbench, cx: &App| doc(app).unwrap().read(cx).text().to_string();
    set(cx, "editor.autoIndentOnPaste", json!(true));
    let code = "if (ready) {\n    start();\n}\n";
    run(cx, ids::PRIMARY);
    place(cx, "function run() {\n");
    put(cx, code);
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx)
        .contains("function run() {\n    if (ready) {\n        start();\n    }\n"));
    draw(cx, "side-settings-pasted");
    set(cx, "editor.autoIndentOnPaste", json!(false));
    set(cx, "editor.formatOnPaste", json!(true));
    place(cx, "const other_2 = 'two';\n");
    put(cx, "let b=2;\n");
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx).contains("'two';\nlet b = 2;\n"));
    set(cx, "editor.formatOnPaste", json!(false));
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());

    // A list has the space above and below every file.
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |old: &str, new: &str| Entry {
        original: Some(uri(old)),
        modified: Some(uri(new)),
        open: None,
    };
    let files = vec![entry("before.js", "test.js"), entry("left.js", "wide.js")];
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let opening = Opening {
                label: "Review".into(),
                address: Some("test:settings".into()),
                files,
                ..Default::default()
            };
            app.show_multi_diff(opening, Default::default(), w, cx);
        })
        .unwrap();
    run(cx, contents::TOGGLE);
    wait_for!(|app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| !page.busy())
    });
    let height = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.active_multi_diff().unwrap().sight()[0].height
        })
    };
    let high = height(cx);
    draw(cx, "side-settings-list");
    set(cx, "editor.padding.top", json!(0));
    set(cx, "editor.padding.bottom", json!(0));
    assert!(near(high, height(cx) + 80.), "{high} {}", height(cx));
    set(cx, "editor.padding.top", json!(30));

    // Every editor of a file shows what ran in it, and not only the active one.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("testing.coverageAll"), w, cx);
        })
        .unwrap();
    let listed = |app: &Workbench| {
        let page = app.active_multi_diff()?;
        Some(page.text_of("test.js")?.behind(false, app).1)
    };
    wait_for!(|app: &Workbench, _: &App| listed(app) == Some(true));
    run(cx, coverage::INLINE);
    draw(cx, "side-settings-list-covered");
    compare(cx, "test.js", "before.js");
    wait_for!(|app: &Workbench, _: &App| covered(app) == [true, false]);
    draw(cx, "side-settings-original-covered");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("test.js"), None, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| covered(app) == [true]);
    // Another window has them, too.
    run(cx, "workbench.action.splitEditorRight");
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| {
        let windows = app.auxiliary_windows();
        windows.len() == 1 && windows[0].window.is_some() && covered(app) == [true, true]
    });
    let there = view.read_with(cx, |app, _| app.auxiliary_windows()[0].window.unwrap());
    paint(cx, there, "side-settings-window");
    there
        .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd("close")), cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.auxiliary_windows().is_empty() && covered(app) == [true]
    });
    run(cx, "workbench.action.splitEditorRight");
    wait_for!(|app: &Workbench, _: &App| covered(app) == [true, true]);
    compare(cx, "before.js", "test.js");
    wait_for!(|app: &Workbench, _: &App| covered(app) == [true, false, true]);
    draw(cx, "side-settings-covered");
    // A view for places in this file has the colors, too.
    let range = |line: usize, to: usize| json!({ "start": { "line": line, "character": 0 }, "end": { "line": line, "character": to } });
    let link = |line: usize, to: usize| {
        json!({
            "targetUri": uri("test.js"),
            "targetRange": range(line, to),
            "targetSelectionRange": range(line, to),
        })
    };
    let places = json!({
        "path": base.join("right.js"), "position": { "line": 30, "character": 6 }, "best": 0, "multiple": "peek",
        "noResults": null, "peek": true, "links": [link(1, 6), link(3, 7)],
    });
    let shown = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_locations(serde_json::from_value(places).unwrap(), w, cx)
        })
        .unwrap();
    assert!(shown);
    let peeked = |app: &Workbench| {
        let preview = app.peek.as_ref()?.preview.as_ref()?;
        app.coverage
            .hits(&preview.editor)
            .map(|hits| hits.lines.len())
    };
    wait_for!(|app: &Workbench, _: &App| peeked(app).is_some_and(|lines| lines > 1));
    draw(cx, "side-settings-peek");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.close_peek(w, cx))
        .unwrap();
    compare(cx, "before.js", "test.js");
    wait_for!(|app: &Workbench, _: &App| covered(app) == [true, false, true]);
    // The colors of a changed file go away everywhere.
    run(cx, ids::PRIMARY);
    key(cx, "x");
    wait_for!(|app: &Workbench, _: &App| covered(app) == [false, false, false]);
    run(cx, "undo");
    draw(cx, "");

    // The merge editor consists of editors, so it follows them all.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("notes.txt"), None, w, cx);
            app.refresh_git(cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.git.changes.iter().any(|change| change.conflict));
    set(cx, "editor.scrollbar.vertical", json!("visible"));
    run(cx, "sidebar");
    run(cx, "panel");
    run(cx, merge::OPEN);
    wait_for!(|app: &Workbench, _: &App| app.active_merge().is_some());
    draw(cx, "side-settings-merge");
    let level = view.read_with(cx, |app, cx| {
        merge_editor_probe::count_level(app, &[0, 1], cx)
    });
    assert!(level > 3, "{level}");
    println!(
        "Verified settings of editors in comparisons, lists of changes and the merge editor: space, scroll bars, scrolling in steps, selections, pasted text, and coverage in every editor of a file and in a view for its places."
    );
}
