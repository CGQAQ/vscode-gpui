//! Colors of brackets, the pair at each cursor, lines between brackets and
//! closing brackets that are already there.
use super::*;
use gpui::AsyncApp;
use guides::Which;

const SOURCE: &str = r#"// A comment with ( and [ inside
fn main() {
    let list = [(1, "("), (2, "{"), (3, ")")];
    for (index, text) in list {
        if index > 1 {
            println!("{} {}", index, call(
                text,
                [index, 2],
            ));
        }
    }
    let other: Vec<Option<u8>> = vec![Some(1)];
}

fn broken(] {
    let long_name = (
        1
    );
}
"#;

const PAGE: &str = r#"<html>
  <!-- ( -->
  <script>
    if (list[0]) { open({ a: "}" }) }
  </script>
</html>
"#;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("brackets");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.rs"), SOURCE).unwrap();
    fs::write(base.join("page.html"), PAGE).unwrap();
    fs::write(base.join("book.cells"), "f([1, (2)])").unwrap();
    fs::write(base.join("a.pairs"), "< ( begin x end ) >\n").unwrap();
    let extension = root.with_file_name("bracket-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"pairs","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"languages":[
            {"id":"pairs","extensions":[".pairs"],"configuration":"./pairs.json"}
        ],"notebooks":[
            {"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}
        ]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { workspace, NotebookCellData, NotebookCellKind, NotebookData } = require('vscode');
exports.activate = context => context.subscriptions.push(workspace.registerNotebookSerializer('cells', {
  deserializeNotebook: bytes => new NotebookData(
    [new NotebookCellData(NotebookCellKind.Code, Buffer.from(bytes).toString(), 'python')]),
  serializeNotebook: data => Buffer.from(data.cells[0].value),
}));
"#,
    )
    .unwrap();
    fs::write(
        extension.join("pairs.json"),
        r#"{ "brackets":[["(",")"],["<",">"],["begin","end"]],
            "colorizedBracketPairs":[["<",">"],["begin","end"]] }"#,
    )
    .unwrap();
    let file = base.join("main.rs");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

/// Each colored bracket with its depth, and `!` for one without a partner.
fn shown(app: &Workbench, cx: &App) -> String {
    let editor = app.tabs[app.active].editor().unwrap();
    text_of(app, editor, cx)
}

fn text_of(app: &Workbench, editor: &Entity<EditorState>, cx: &App) -> String {
    let Some(item) = app.brackets.of(editor.entity_id()) else {
        return String::new();
    };
    let text = editor.read(cx).text().to_string();
    let item = item.read(cx);
    // What the editor has must be what was found, once it is drawn.
    let Some(drawn) = item.drawn(cx) else {
        return "not drawn yet".to_owned();
    };
    let mut result = vec![];
    for bracket in &item.found.brackets {
        if !drawn.contains(&bracket.range) {
            continue;
        }
        let name = &text[bracket.range.clone()];
        result.push(match bracket.alone {
            true => format!("{name}!"),
            false => format!("{name}{}", bracket.level),
        });
    }
    assert_eq!(result.len(), drawn.len(), "{result:?} {drawn:?}");
    result.join(" ")
}

/// The text of each mark, with a star if the overview ruler has it too.
fn marks(app: &Workbench, cx: &App) -> String {
    let editor = app.tabs[app.active].editor().unwrap();
    let text = editor.read(cx).text().to_string();
    let item = app.brackets.of(editor.entity_id()).unwrap().read(cx);
    let marks = item.marks().iter().map(|(range, near)| {
        let line = text[..range.start].matches('\n').count();
        let star = if *near { "*" } else { "" };
        format!("{line}{}{star}", &text[range.clone()])
    });
    marks.collect::<Vec<_>>().join(" ")
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("brackets");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(&path, None, w, cx)))
            .unwrap();
        draw(cx, "");
    };
    let text = |cx: &mut AsyncApp, text: &str, cursors: &[usize]| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| {
                    state.replace_all(text.to_owned(), w, cx);
                    let cursors = cursors.iter().map(|at| (*at..*at, false));
                    state.set_selections(cursors.collect(), cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let go = |cx: &mut AsyncApp, cursors: &[(usize, usize)]| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| {
                    let cursors = cursors.iter().map(|(from, to)| (*from..*to, false));
                    state.set_selections(cursors.collect(), cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let at = |text: &str| SOURCE.find(text).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.pairs")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.rs")));

    // Depth, wrong brackets, strings, comments and types.
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).ends_with("}1"));
    draw(cx, "bracket-colors");
    let colors = "(0 )0 {0 [1 (2 )2 (2 )2 (2 )2 ]1 (1 )1 {1 {2 (3 (4 [5 ]5 )4 )3 }2 }1 \
        [1 (2 )2 ]1 }0 (! ]! {1 (2 )2 }1";
    view.read_with(cx, |app, cx| assert_eq!(shown(app, cx), colors));

    // The pair that a cursor touches, the one around it, and neither.
    go(cx, &[(at("[index, 2]"), at("[index, 2]"))]);
    draw(cx, "bracket-near");
    view.read_with(cx, |app, cx| assert_eq!(marks(app, cx), "7[* 7]*"));
    go(cx, &[(at("index, 2]"), at("index, 2]"))]);
    view.read_with(cx, |app, cx| assert_eq!(marks(app, cx), "7[* 7]*"));
    go(cx, &[(at("ndex, 2]"), at("ndex, 2]"))]);
    draw(cx, "bracket-around");
    view.read_with(cx, |app, cx| assert_eq!(marks(app, cx), "7[ 7]"));
    let cursors = [at("[index, 2]"), at("println")];
    go(cx, &cursors.map(|at| (at, at)));
    view.read_with(cx, |app, cx| {
        assert_eq!(marks(app, cx), "4{ 7[* 7]* 9}");
    });
    go(cx, &[(at("[index, 2]"), at(", 2]"))]);
    view.read_with(cx, |app, cx| assert_eq!(marks(app, cx), ""));
    set(cx, "editor.matchBrackets", json!("near"));
    go(cx, &cursors.map(|at| (at, at)));
    view.read_with(cx, |app, cx| assert_eq!(marks(app, cx), "7[* 7]*"));
    set(cx, "editor.matchBrackets", json!("never"));
    view.read_with(cx, |app, cx| assert_eq!(marks(app, cx), ""));
    set(cx, "editor.matchBrackets", json!("always"));

    // Lines between brackets. A wrapped text and a folded one have them too.
    set(cx, "editor.guides.bracketPairs", json!(true));
    go(cx, &[(at("text,\n"), at("text,\n"))]);
    draw(cx, "bracket-guides");
    set(cx, "editor.guides.bracketPairsHorizontal", json!(true));
    draw(cx, "bracket-guides-across");
    set(cx, "editor.guides.bracketPairs", json!("active"));
    set(cx, "editor.guides.bracketPairsHorizontal", json!("active"));
    draw(cx, "bracket-guides-active");
    view.read_with(cx, |app, _| {
        let guides = app.settings.bracket_guides(None, "rust", 4).unwrap();
        assert_eq!(
            (guides.pairs, guides.across),
            (Which::Active, Which::Active)
        );
    });
    set(
        cx,
        "editor.guides.highlightActiveIndentation",
        json!("always"),
    );
    draw(cx, "bracket-guides-both");
    set(cx, "editor.guides.highlightActiveIndentation", json!(true));
    set(cx, "editor.guides.bracketPairs", json!(true));

    // Depth by the kind of bracket, and no colors at all.
    set(
        cx,
        "editor.bracketPairColorization.independentColorPoolPerBracketType",
        json!(true),
    );
    draw(cx, "bracket-own-colors");
    set(cx, "editor.bracketPairColorization.enabled", json!(false));
    draw(cx, "bracket-no-colors");
    view.read_with(cx, |app, cx| assert_eq!(shown(app, cx), ""));
    set(cx, "editor.bracketPairColorization.enabled", json!(true));
    set(
        cx,
        "editor.bracketPairColorization.independentColorPoolPerBracketType",
        json!(false),
    );

    // Colors follow each key. A bracket that is needed later stays the only one.
    text(cx, "fn a() { b(1) }\n", &[12]);
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == "(0 )0 {0 (1 )1 }0");
    key(cx, "[");
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == "(0 )0 {0 (1 [2 ]2 )1 }0");
    key(cx, "delete");
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == "(0 )0 {0 (1 [! )1 }0");
    let line = |app: &Workbench| app.tabs[app.active].doc().unwrap().text.to_string();
    text(cx, "f a)\n(b)\n", &[1]);
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == ")! (0 )0");
    key(cx, "(");
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == "(0 )0 (0 )0");
    view.read_with(cx, |app, _| assert_eq!(line(app), "f( a)\n(b)\n"));
    key(cx, "(");
    wait_for!(|app: &Workbench, _: &App| line(app) == "f(() a)\n(b)\n");
    // The added bracket is part of the same step.
    key(cx, "cmd-z");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| line(app) == "f a)\n(b)\n");
    set(cx, "editor.autoClosingBrackets", json!("always"));
    go(cx, &[(1, 1)]);
    key(cx, "(");
    wait_for!(|app: &Workbench, _: &App| line(app) == "f() a)\n(b)\n");

    // Other languages inside a page, and the rules of an extension.
    open(cx, "page.html");
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == "(0 [1 ]1 )0 {0 (1 {2 }2 )1 }0");
    draw(cx, "bracket-page");
    open(cx, "a.pairs");
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == "<0 begin1 end1 >0");
    let pairs = json!({"editor.language.colorizedBracketPairs":[["(",")"]]});
    set(cx, "[pairs]", pairs);
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == "(0 )0");
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        let Tab::Notebook(book) = &app.tabs[app.active] else {
            return false;
        };
        let cell = book.code().next();
        cell.is_some_and(|(editor, _)| text_of(app, editor, cx) == "(0 [1 (2 )2 ]1 )0")
    });
    draw(cx, "bracket-notebook");

    // A window of its own has all of it too.
    open(cx, "main.rs");
    text(cx, "fn a() {\n    b(1)\n}\n", &[16]);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(detached::MOVE), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.detached.window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.detached.window().unwrap());
    let redraw = |cx: &mut AsyncApp| {
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    draw(cx, "");
    redraw(cx);
    for _ in 0..100 {
        if view.read_with(cx, |app, cx| {
            text_of(app, &input, cx) == "(0 )0 {0 (1 )1 }0"
        }) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(30))
            .await;
        redraw(cx);
    }
    view.read_with(cx, |app, cx| {
        assert_eq!(text_of(app, &input, cx), "(0 )0 {0 (1 )1 }0");
        let item = app.brackets.of(input.entity_id()).unwrap().read(cx);
        assert_eq!(item.marks().len(), 2);
    });
    println!(
        "Verified bracket colors, wrong brackets, pairs at the cursors, guide lines, embedded languages and closing."
    );
}
