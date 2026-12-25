//! Discussions in both sides of a comparison: rows for them, the icons beside
//! the numbers, answers, and the way from the list. And those in a list of
//! changed files and of a cell.
use super::*;
use crate::workbench::diff::DiffEditor;
use comment_threads::Action;
use gpui::{AsyncApp, Bounds, Pixels, PlatformInput, ScrollDelta, ScrollEvent, point};
use host::review_comments::{Key, Thread};

const OLD: &str = "function add(x, y) {\n  let s = x + y;\n  return s;\n}\n\nadd(1, 2);\n";
const NEW: &str = "function add(x, y) {\n  return x + y;\n}\n\nadd(1, 2);\nadd(3, 4);\n";

const MAIN: &str = r"
const { CommentMode, CommentThreadCollapsibleState, CommentThreadState, NotebookCellData, NotebookCellKind, NotebookData, Range, Uri, commands, comments, workspace } = require('vscode');
exports.activate = context => {
  const at = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
  const file = at('sum.js'), before = Uri.parse('before:/sum.js'), after = Uri.parse('after:/sum.js');
  const controller = comments.createCommentController('sides', 'Sides');
  controller.commentingRangeProvider = { provideCommentingRanges: doc => [new Range(0, 0, doc.lineCount > 2 ? 2 : 0, 0)] };
  const note = text => ({ author: { name: 'Ada' }, body: text, mode: CommentMode.Preview });
  const threads = new Map();
  const begin = (name, uri, line, open = true) => {
    const thread = controller.createCommentThread(uri, new Range(line, 0, line, 3), [note('About ' + name)]);
    thread.label = name;
    thread.state = CommentThreadState.Unresolved;
    thread.collapsibleState = open ? CommentThreadCollapsibleState.Expanded : CommentThreadCollapsibleState.Collapsed;
    threads.set(name, thread);
  };
  const cells = { deserializeNotebook: () => new NotebookData([
      new NotebookCellData(NotebookCellKind.Code, 'one = 1', 'javascript'), new NotebookCellData(NotebookCellKind.Code, 'two = 2', 'javascript')]),
    serializeNotebook: () => new Uint8Array() };
  const provided = texts => ({ provideTextDocumentContent: () => texts });
  const add = (id, run) => context.subscriptions.push(commands.registerCommand('sides.' + id, run));
  context.subscriptions.push(controller, workspace.registerNotebookSerializer('sides-book', cells),
    workspace.registerTextDocumentContentProvider('before', provided(OLD)),
    workspace.registerTextDocumentContentProvider('after', provided(NEW)));
  const other = at('more.js'), last = Uri.parse('before:/more.js');
  add('list', () => { begin('other old', last, 1, false); begin('other new', other, 1, false);
    return commands.executeCommand('vscode.changes', 'Listed', [[file, before, file], [other, last, other]]); });
  add('begin', () => { begin('old name', before, 1); begin('new name', file, 1); begin('last', after, 5); });
  add('compare', () => commands.executeCommand('vscode.diff', before, file, 'Live'));
  add('read', () => commands.executeCommand('vscode.diff', before, after, 'Read'));
  add('reply', ({ thread, text }) => { thread.label ??= 'answer'; thread.comments = [...thread.comments, note(text)]; });
  add('cell', () => begin('cell', workspace.notebookDocuments[0].cellAt(0).document.uri, 0, false));
};
";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("sum.js"), NEW).unwrap();
    fs::write(root.join("more.js"), NEW).unwrap();
    fs::write(root.join("plan.sides"), "").unwrap();
    let extension = root.with_file_name("sides-extension");
    fs::create_dir(&extension).unwrap();
    // The first command waits until the extension runs.
    let mut commands =
        vec![json!({"command":"sides.reply","title":"Reply","enablement":"!commentIsEmpty"})];
    for id in ["begin", "compare", "read", "list", "cell"] {
        commands.push(json!({"command":format!("sides.{id}"),"title":id}));
    }
    let manifest = json!({"name":"sides","publisher":"fixture","version":"1.0.0",
    "engines":{"vscode":"*"},"main":"./main.cjs",
    "contributes":{
        "commands":commands,
        "menus":{"comments/commentThread/context":[{"command":"sides.reply"}]},
        "notebooks":[{"type":"sides-book","displayName":"Sides","selector":[{"filenamePattern":"*.sides"}]}],
    }});
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    let main = MAIN
        .replace("provided(OLD)", &format!("provided({})", json!(OLD)))
        .replace("provided(NEW)", &format!("provided({})", json!(NEW)));
    fs::write(extension.join("main.cjs"), main).unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

fn compared<'a>(app: &'a Workbench, title: &str) -> Option<&'a DiffEditor> {
    let ix = app.groups.outer(app.active);
    match app.tabs.get(ix)? {
        Tab::Diff(diff, _) if diff.title == title => Some(diff),
        // A file of the list.
        Tab::Changes(page) => {
            let mut files = page.shown_texts();
            let (_, diff, _) = files.find(|(uri, ..)| uri.ends_with(title))?;
            Some(diff)
        }
        _ => None,
    }
}

fn thread<'a>(app: &'a Workbench, label: &str) -> Option<&'a Thread> {
    let mut threads = app.comments.data.threads.iter();
    threads.find(|thread| thread.label.as_deref() == Some(label))
}

/// The discussions between the rows of a comparison, by their labels.
fn placed(app: &Workbench, title: &str) -> Vec<(bool, String, Bounds<Pixels>)> {
    let areas = compared(app, title).map(DiffEditor::review_areas);
    let label = |key: Key| app.comments.thread(key).and_then(|t| t.label.clone());
    let all = areas.into_iter().flatten();
    all.map(|(is_new, key, area)| (is_new, label(key).unwrap_or_default(), area))
        .collect()
}

fn labels(app: &Workbench, title: &str) -> Vec<(bool, String)> {
    let all = placed(app, title).into_iter();
    all.map(|(is_new, label, _)| (is_new, label)).collect()
}

/// The place of a line in the editor on the right.
fn right_line(app: &Workbench, title: &str, line: usize, cx: &App) -> Option<Pixels> {
    let editor = compared(app, title)?.right_editor()?.read(cx);
    Some(editor.row_bounds(line)?.top())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..100 {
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
        (|$app:ident, $w:ident, $c:ident| $body:expr) => {{
            let result = view
                .downgrade()
                .update_in(cx, |$app: &mut Workbench, $w, $c| $body)
                .unwrap();
            draw(cx, "");
            result
        }};
    }
    macro_rules! run {
        ($id:expr) => {
            view.read_with(cx, |app, _| {
                app.send(json!({"type":"command","id":$id,"args":[]}))
            })
        };
    }
    let press = |cx: &mut AsyncApp, title: &'static str, is_new: bool, line: usize| {
        let at = view.read_with(cx, |app, _| {
            compared(app, title).unwrap().review_button(is_new, line)
        });
        let at = at.expect("a line in the comparison");
        click(cx, at.x.into(), at.y.into());
        draw(cx, "");
    };
    let old = |label: &str| (false, label.to_owned());
    let new = |label: &str| (true, label.to_owned());

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.sides"));
    let set = |cx: &mut AsyncApp, name: &str, on: bool| {
        view.downgrade()
            .update_in(cx, |app, _, cx| {
                app.write_preference(false, name, json!(on), cx).unwrap();
                app.apply_settings(cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let columns = "diffEditor.renderSideBySide";
    // The window is too narrow for two columns otherwise.
    set(cx, "diffEditor.useInlineViewWhenSpaceIsLimited", false);
    run!("sides.compare");
    wait_for!(|app: &Workbench, _: &App| compared(app, "Live").is_some_and(DiffEditor::is_live));
    let flat = view.read_with(cx, |app, cx| right_line(app, "Live", 4, cx).unwrap());
    let before = view.read_with(cx, |app, _| compared(app, "Live").unwrap().shown().rows);
    run!("sides.begin");
    // The original has its discussion between the rows. The other one is in the
    // editor, and the lines of both sides stay beside each other.
    wait_for!(|app: &Workbench, _: &App| labels(app, "Live") == [old("old name")]);
    let on_right = |app: &Workbench, cx: &App| {
        let editor = compared(app, "Live").unwrap().right_editor().unwrap();
        app.comment_blocks(editor, cx).len()
    };
    wait_for!(|app: &Workbench, cx: &App| on_right(app, cx) == 1);
    draw(cx, "side-comments");
    view.read_with(cx, |app, cx| {
        let rows = compared(app, "Live").unwrap().shown().rows;
        assert!(rows >= before + 3, "{rows} after {before}");
        let areas = placed(app, "Live");
        let moved = right_line(app, "Live", 4, cx).unwrap() - flat;
        assert!(moved >= areas[0].2.size.height, "{moved:?}");
    });

    // The icon beside the line closes and opens it.
    press(cx, "Live", false, 1);
    wait_for!(|app: &Workbench, _: &App| labels(app, "Live").is_empty());
    press(cx, "Live", false, 1);
    wait_for!(|app: &Workbench, _: &App| labels(app, "Live") == [old("old name")]);

    press(cx, "Live", true, 1);
    wait_for!(|app: &Workbench, cx: &App| on_right(app, cx) == 0);
    press(cx, "Live", true, 1);
    wait_for!(|app: &Workbench, cx: &App| on_right(app, cx) == 1);

    // The plus beside another line begins one about the original.
    press(cx, "Live", false, 0);
    wait_for!(|app: &Workbench, _: &App| {
        let drafts = app.comments.data.threads.iter().filter(|t| t.draft);
        let key = drafts.map(Thread::key).next();
        key.is_some_and(|key| {
            app.comments.focused == Some(key)
                && app.comments.forms.contains_key(&(key.0, key.1, None))
        })
    });
    key(cx, "w");
    draw(cx, "side-comments-draft");
    key(cx, "cmd-enter");
    wait_for!(|app: &Workbench, _: &App| {
        thread(app, "answer").is_some_and(|t| !t.draft && t.comments[0].body == "w")
    });
    view.read_with(cx, |app, _| {
        let thread = thread(app, "answer").unwrap();
        assert_eq!(thread.uri, "before:/sum.js");
        assert_eq!(thread.line(), 0);
        assert!(compared(app, "Live").unwrap().shown().original_side);
    });

    // From the list, the side with the discussion gets the cursor.
    let reveal = |cx: &mut AsyncApp, label: &str| {
        let label = label.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let thread = thread(app, &label).unwrap();
                let (key, revision) = (thread.key(), thread.revision);
                let first = thread.comments[0].id;
                app.review_action(key, revision, Some(first), Action::Reveal, w, cx);
            })
            .unwrap();
    };
    let chosen = |app: &Workbench, cx: &App| {
        let diff = compared(app, "Live")?;
        let is_new = !diff.shown().original_side;
        let editor = match is_new {
            true => diff.right_editor()?,
            false => diff.editor_of(false)?,
        };
        Some((is_new, document::selections(editor.read(cx)).0.1.line))
    };
    reveal(cx, "new name");
    wait_for!(|app: &Workbench, cx: &App| chosen(app, cx) == Some((true, 1)));
    reveal(cx, "old name");
    wait_for!(|app: &Workbench, cx: &App| chosen(app, cx) == Some((false, 1)));
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.tabs
                .iter()
                .filter(|tab| matches!(tab, Tab::Diff(..)))
                .count(),
            1
        );
        assert_eq!(
            app.comments.focused,
            Some(thread(app, "old name").unwrap().key())
        );
    });

    // In one column only the modified text has them, as in Code OSS.
    set(cx, columns, false);
    wait_for!(|app: &Workbench, _: &App| labels(app, "Live").is_empty());
    draw(cx, "side-comments-column");
    set(cx, columns, true);
    wait_for!(|app: &Workbench, _: &App| labels(app, "Live").len() == 2);

    // Without an editor on the right, both sides have them between the rows.
    run!("sides.read");
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = labels(app, "Read");
        all.sort();
        all == [old("answer"), old("old name"), new("last")]
    });
    draw(cx, "side-comments-read");
    with!(|app, w, c| app.command(&Cmd("workbench.action.collapseAllComments"), w, c));
    wait_for!(|app: &Workbench, _: &App| labels(app, "Read").is_empty());

    // Each file of a list has them, too.
    with!(|app, w, c| app.command(&Cmd("workbench.action.closePanel"), w, c));
    run!("sides.list");
    let has_icons = |app: &Workbench, name: &str| {
        compared(app, name).is_some_and(|diff| diff.reviewed().count() == 2)
    };
    wait_for!(|app: &Workbench, _: &App| has_icons(app, "sum.js") && has_icons(app, "more.js"));
    press(cx, "sum.js", false, 1);
    wait_for!(|app: &Workbench, _: &App| labels(app, "sum.js") == [old("old name")]);
    press(cx, "more.js", false, 1);
    wait_for!(|app: &Workbench, _: &App| labels(app, "more.js") == [old("other old")]);
    draw(cx, "side-comments-list");
    // The side where somebody can type gets an editor with the first click.
    press(cx, "more.js", true, 1);
    let in_editor = |app: &Workbench, name: &str, cx: &App| {
        let editor = compared(app, name).and_then(DiffEditor::right_editor);
        editor.map(|editor| app.comment_blocks(editor, cx).len())
    };
    wait_for!(|app: &Workbench, cx: &App| in_editor(app, "more.js", cx) == Some(1));
    draw(cx, "side-comments-list-editor");

    // A click into a text field stays there, although the file of the field
    // gets the editor then.
    let write = |cx: &mut AsyncApp, label: &str, letter: &'static str| {
        let form = view.read_with(cx, |app, _| {
            let (controller, handle) = thread(app, label).unwrap().key();
            (controller, handle, None)
        });
        let at = view.read_with(cx, |app, cx| {
            app.comments.forms[&form].read(cx).input_bounds().center()
        });
        click(cx, at.x.into(), at.y.into());
        for _ in 0..4 {
            draw(cx, "");
        }
        key(cx, letter);
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            let typed = app.comments.forms[&form].read(cx).value();
            assert_eq!(typed, letter, "{label}");
        });
    };
    write(cx, "other old", "o");
    with!(|app, w, c| app.command(&Cmd("workbench.action.expandAllComments"), w, c));
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = labels(app, "sum.js");
        all.sort();
        all == [old("answer"), old("old name"), new("new name")]
    });
    // It is below the window. The wheel scrolls the list over a discussion, too.
    let main = with!(|_app, w, _c| w.window_handle());
    for _ in 0..20 {
        let area = view.read_with(cx, |app, _| {
            let mut all = placed(app, "sum.js").into_iter();
            all.find(|(_, label, _)| label == "new name").unwrap().2
        });
        if area.bottom() < px(730.) {
            break;
        }
        let event = PlatformInput::Scroll(ScrollEvent {
            position: point(px(480.), px(200.)),
            delta: ScrollDelta::Lines(point(0., -2.)),
            ..Default::default()
        });
        main.update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        for _ in 0..6 {
            let pause = Duration::from_millis(40);
            cx.background_executor().timer(pause).await;
            draw(cx, "");
        }
    }
    write(cx, "new name", "n");
    wait_for!(|app: &Workbench, cx: &App| in_editor(app, "sum.js", cx) == Some(1));
    // The file that had the editor before keeps its discussions.
    view.read_with(cx, |app, _| {
        assert_eq!(labels(app, "more.js").len(), 2);
    });
    draw(cx, "side-comments-list-field");
    reveal(cx, "old name");
    wait_for!(|app: &Workbench, cx: &App| {
        let Some(diff) = compared(app, "sum.js") else {
            return false;
        };
        let editor = diff.editor_of(false).unwrap();
        let line = document::selections(editor.read(cx)).0.1.line;
        diff.shown().original_side && line == 1 && !app.groups.is_inner(app.active)
    });

    // A cell has its discussion below, and it is always open.
    with!(|app, w, c| app.open_notebook(&root.join("plan.sides"), w, c));
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active]
            .book()
            .is_some_and(|book| book.sketch().len() == 2)
    });
    run!("sides.cell");
    let known = |app: &Workbench| {
        let key = thread(app, "cell")?.key();
        let scroll = app.comments.scroll.get(&key)?;
        (scroll.bounds_for_item(0)?.size.height > px(0.)).then_some(key)
    };
    wait_for!(|app: &Workbench, _: &App| known(app).is_some());
    draw(cx, "side-comments-cell");
    let cell = view.read_with(cx, |app, _| known(app).unwrap());
    let form = (cell.0, cell.1, None);
    with!(|app, w, c| {
        let input = app.comments.forms[&form].clone();
        w.focus(&input.focus_handle(c), c);
    });
    // The keys of the notebook stay out of the way.
    for name in ["b", "enter", "a", "escape"] {
        key(cx, name);
        draw(cx, "");
    }
    view.read_with(cx, |app, cx| {
        assert_eq!(app.comments.forms[&form].read(cx).value(), "b\na");
        assert_eq!(app.tabs[app.active].book().unwrap().sketch().len(), 2);
        let thread = thread(app, "cell").unwrap();
        assert!(thread.expanded);
        assert_eq!(app.text_name(thread.text()), "plan.sides • Cell 1");
    });
    with!(|app, w, c| {
        let input = app.comments.forms[&form].clone();
        w.focus(&input.focus_handle(c), c);
    });
    key(cx, "cmd-enter");
    wait_for!(|app: &Workbench, _: &App| {
        thread(app, "cell").is_some_and(|t| t.expanded && t.comments.len() == 2)
    });
    draw(cx, "side-comments-answer");

    // From the list, the notebook comes to the front again.
    with!(|app, w, c| {
        let is_live = |tab: &Tab| matches!(tab, Tab::Diff(diff, _) if diff.title == "Live");
        let ix = app.tabs.iter().position(is_live).unwrap();
        app.activate(ix, w, c);
    });
    wait_for!(|app: &Workbench, _: &App| compared(app, "Live").is_some());
    reveal(cx, "cell");
    wait_for!(|app: &Workbench, _: &App| {
        let key = thread(app, "cell").map(Thread::key);
        app.tabs[app.active].book().is_some() && app.comments.focused == key
    });
    draw(cx, "side-comments-back");
    println!(
        "Verified discussions in both sides of comparisons, in a list of files and below a cell of a notebook."
    );
}
