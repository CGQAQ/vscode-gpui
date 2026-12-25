//! A file in two groups, beside a comparison, in two halves of a tab and in
//! another window. Each of its editors has the colors, hints, links, folds and
//! lenses that extensions provide.
use super::*;
use crate::workbench::halves::SPLIT;
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
    point,
};
use gpui_kit::component::input::RopeExt;
use std::ops::Range;

const TEXT: &str = "let \"hello\" #3366cc\nbody a\nbody b\nend\nuse one\n";
/// The string, whose color comes from a TextMate grammar.
const STRING: Range<usize> = 4..11;
const SCRIPT: &str = "const v = require('vscode');
exports.activate = ({ subscriptions }) => {
  const places = (doc, word) => [...doc.getText().matchAll(new RegExp(word, 'g'))]
    .map(found => [doc.positionAt(found.index), doc.positionAt(found.index + word.length)]);
  const { languages, Uri } = v;
  subscriptions.push(
    v.commands.registerCommand('pair.count', () => { v.window.showInformationMessage('Counted'); }),
    languages.registerCodeLensProvider('quartz', {
      provideCodeLenses: doc => places(doc, 'use')
        .map(([start, end]) => new v.CodeLens(new v.Range(start, end), { title: 'Count uses', command: 'pair.count' })),
    }),
    languages.registerFoldingRangeProvider('quartz', {
      provideFoldingRanges: doc => places(doc, 'let').map(([at]) => new v.FoldingRange(at.line, at.line + 2)),
    }),
    languages.registerInlayHintsProvider('quartz', {
      provideInlayHints: doc => places(doc, 'one').map(([, end]) => new v.InlayHint(end, ': name')),
    }),
    languages.registerDocumentLinkProvider('quartz', {
      provideDocumentLinks: doc => places(doc, 'end')
        .map(([start, end]) => new v.DocumentLink(new v.Range(start, end), Uri.parse('https://example.org/'))),
    }));
};";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("pair");
    let extension = root.with_file_name("pair-extension");
    fs::create_dir_all(&base).unwrap();
    fs::create_dir_all(&extension).unwrap();
    fs::write(base.join("pair.quartz"), TEXT).unwrap();
    fs::write(base.join("other.txt"), "Other\n").unwrap();
    let manifest = json!({
        "publisher":"local", "name":"pair", "version":"1.0.0", "engines":{"vscode":"*"},
        "main":"main.js", "activationEvents":["onLanguage:quartz"]
    });
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(extension.join("main.js"), SCRIPT).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("pair.quartz").into()],
        extensions: vec![here.join("host/test/grammar-fixture"), extension],
    }
}

/// The editor of the text, and the one that only shows it.
fn both(app: &Workbench) -> [Entity<EditorState>; 2] {
    let doc = app.tabs.iter().find_map(Tab::doc).unwrap();
    let view = app.linked_views().next().expect("There is one editor");
    [doc.editor.clone(), view.editor.clone()]
}

/// What an editor doesn't have yet. The text has so many names.
fn missing(
    app: &Workbench,
    editor: &Entity<EditorState>,
    names: usize,
    cx: &App,
) -> Vec<&'static str> {
    let id = editor.entity_id();
    let state = editor.read(cx);
    let hints = app.layers.shown_inlays.get(&id).into_iter().flatten();
    let hints = hints.filter(
        |hint| matches!(&hint.label, lsp_types::InlayHintLabel::String(text) if text.contains("name")),
    );
    let link = state.text().to_string().find("end").unwrap();
    let boxes = app.colors.of(id).map_or(0, |shown| shown.swatches.len());
    let folds = state.fold_candidates();
    let mut missing = vec![];
    for (name, is_there) in [
        ("hints", hints.count() == names),
        (
            "places of hints",
            app.decorations.hint_places(id).len() == names,
        ),
        ("links", app.has_link(id, link + 1)),
        ("color boxes", boxes == 1),
        ("folds", folds.iter().any(|fold| fold.start_line == 0)),
        ("lenses", app.spacer_rows(editor) == 1),
    ] {
        if !is_there {
            missing.push(name);
        }
    }
    missing
}

fn folded(editor: &Entity<EditorState>, cx: &App) -> bool {
    editor.read(cx).display_map().is_folded_at(0)
}

/// Whether the string has the color of the grammar.
fn is_colored(handle: AnyWindowHandle, editor: &Entity<EditorState>, cx: &mut AsyncApp) -> bool {
    let place = |w: &Window, cx: &App| {
        let image = w.render_to_image().unwrap();
        let scale = image.width() as f32 / f32::from(w.viewport_size().width);
        let Some(at) = editor.read(cx).range_to_bounds(&STRING) else {
            return false;
        };
        let pixel = |value: gpui::Pixels| (f32::from(value) * scale) as u32;
        (pixel(at.top())..pixel(at.bottom())).any(|y| {
            (pixel(at.left())..pixel(at.right())).any(|x| {
                let color = image.get_pixel(x, y).0;
                (0..3).all(|part| color[part].abs_diff([0xa5, 0xd6, 0xff][part]) < 18)
            })
        })
    };
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            place(w, cx)
        })
        .unwrap()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = workspace::canonicalize(root.with_file_name("pair")).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    // Waits until the editors have everything, or tells what is missing.
    macro_rules! wait_for_all {
        ($editors:expr, $names:expr, $what:expr) => {{
            for turn in 0.. {
                draw(cx, "");
                let left: Vec<_> = view.read_with(cx, |app, cx| {
                    let editors = $editors(app).into_iter();
                    editors
                        .map(|editor| missing(app, &editor, $names, cx))
                        .collect()
                });
                if left.iter().all(Vec::is_empty) {
                    break;
                }
                assert!(turn < 250, "{}: the editors lack {left:?}", $what);
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            for editor in view.read_with(cx, |app, _| $editors(app)) {
                let mut turns = 0..60;
                while !is_colored(handle, &editor, cx) {
                    if turns.len() == 0 {
                        draw(cx, "second-editor-failed");
                        let place = editor.read_with(cx, |state, _| state.range_to_bounds(&STRING));
                        panic!("{}: no color of the grammar at {place:?}", $what);
                    }
                    turns.next();
                    let pause = Duration::from_millis(50);
                    cx.background_executor().timer(pause).await;
                }
            }
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let caret = |cx: &mut AsyncApp, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let at = Pos { line, character };
                app.set_selection(app.active, at, at, cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
    };
    let single = |app: &Workbench| vec![app.tabs[app.active].editor().unwrap().clone()];
    let pair = |app: &Workbench| both(app).to_vec();

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("local.pair")
        && app.is_loaded("gpui.grammar-probe"));
    wait_for_all!(single, 1, "One editor");
    run(cx, "split");
    assert_eq!(view.read_with(cx, |app, _| app.groups.len()), 2);
    wait_for_all!(pair, 1, "Two groups");
    draw(cx, "second-editor");

    // A lens also works in the editor that only follows, which then is the
    // active one.
    let counted = |app: &Workbench, _: &App| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.shown.contains("Counted"))
    };
    let (follower, group) = view.read_with(cx, |app, _| {
        let [_, view] = both(app);
        (view, app.groups.focused())
    });
    let place = follower.read_with(cx, |state, _| {
        let row = state.row_bounds(4).unwrap();
        let start = state.text().line_start_offset(4);
        let text = state.range_to_bounds(&(start..start)).unwrap();
        let above = state.line_height().unwrap() / 2.;
        point(text.left() + gpui::px(8.), row.top() - above)
    });
    let button = MouseButton::Left;
    handle
        .update(cx, |_, w, cx| {
            let position = place;
            let (modifiers, click_count) = (Modifiers::default(), 1);
            let down = MouseDownEvent {
                button,
                position,
                modifiers,
                click_count,
                first_mouse: false,
            };
            let up = MouseUpEvent {
                button,
                position,
                modifiers,
                click_count,
            };
            w.dispatch_event(PlatformInput::MouseDown(down), cx);
            w.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
    draw(cx, "second-editor-lens");
    wait_for!(counted);
    assert_ne!(view.read_with(cx, |app, _| app.groups.focused()), group);
    run(cx, "group.second");
    run(cx, "notifications.clearAll");

    // An edit in one of them changes both.
    caret(cx, 4, 7);
    for letter in ["space", "o", "n", "e"] {
        key(cx, letter);
    }
    wait_for_all!(pair, 2, "An edit");
    draw(cx, "second-editor-edited");

    // What is folded stays in its group when the other one gets the focus.
    caret(cx, 0, 0);
    run(cx, "editor.fold");
    let folds = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let shown = |group| app.groups.selected(group).map(|ix| &app.tabs[ix]);
            [0, 1].map(|group| folded(shown(group).and_then(Tab::editor).unwrap(), cx))
        })
    };
    assert_eq!(folds(cx), [false, true]);
    run(cx, "group.first");
    draw(cx, "second-editor-folded");
    assert_eq!(folds(cx), [false, true]);
    run(cx, "group.second");
    assert_eq!(folds(cx), [false, true]);
    run(cx, "editor.unfold");
    assert_eq!(folds(cx), [false, false]);

    // The other one keeps everything while the first is behind another file.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&base.join("other.txt"), None, w, cx));
        })
        .unwrap();
    let last = |app: &Workbench| {
        let shown = app.groups.selected(0).and_then(|ix| app.tabs[ix].editor());
        vec![shown.unwrap().clone()]
    };
    wait_for_all!(last, 2, "The first group alone");
    run(cx, "close");
    wait_for_all!(pair, 2, "Both again");
    run(cx, "close");
    wait_for_all!(single, 2, "The one that is left");

    // A comparison beside the file has an editor of its own for its new side.
    // Nothing folds there, and it has no lenses without a setting.
    let sides = ["other.txt", "pair.quartz"].map(|name| {
        let address = url::Url::from_file_path(base.join(name)).unwrap();
        json!({ "$mid":1, "scheme":"file", "path":address.path() })
    });
    let compare = json!({
        "type":"command", "id":"vscode.diff",
        "args":[sides[0], sides[1], "Beside", [1, {}]]
    });
    view.update(cx, |app, _| app.send(compare));
    wait_for!(|app: &Workbench, _: &App| app.linked_views().next().is_some());
    for group in ["group.second", "group.first", "group.second"] {
        run(cx, group);
        for turn in 0.. {
            draw(cx, "");
            let left = view.read_with(cx, |app, cx| {
                both(app).map(|editor| {
                    let mut left = missing(app, &editor, 2, cx);
                    if app.fit_of(&editor).is_some() {
                        left.retain(|name| !["folds", "lenses"].contains(name));
                    }
                    left
                })
            });
            if left.iter().all(Vec::is_empty) {
                break;
            }
            if turn == 250 {
                draw(cx, "second-editor-failed");
                panic!("Beside a comparison, {group}: the editors lack {left:?}");
            }
            let pause = Duration::from_millis(40);
            cx.background_executor().timer(pause).await;
        }
    }
    draw(cx, "second-editor-compared");
    run(cx, "close");

    run(cx, SPLIT);
    wait_for_all!(pair, 2, "Two halves");
    draw(cx, "second-editor-halves");
    run(cx, crate::workbench::halves::JOIN);

    run(cx, crate::workbench::auxiliary::COPY);
    let window = |app: &Workbench, cx: &App| {
        let full = |editor| missing(app, editor, 2, cx).is_empty();
        app.text_window().is_some() && both(app).iter().all(full)
    };
    for _ in 0..200 {
        let input = view.read_with(cx, |app, _| app.text_window());
        if let Some((there, _)) = input {
            there.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        }
        draw(cx, "");
        if view.read_with(cx, window) {
            break;
        }
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    wait_for!(window);
    println!(
        "Verified colors, hints, links, color boxes, folds and lenses of extensions in both editors of a file: in two groups, after an edit, with another focus, beside a comparison, in halves of a tab and in another window."
    );
}
