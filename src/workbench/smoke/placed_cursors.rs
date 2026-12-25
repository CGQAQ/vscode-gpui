//! What extensions ask of editors: cursors at a place, the results of a
//! search as text, and a stop while they look for places. Also results that
//! someone takes out of a Search Editor.
use super::*;
use crate::workbench::search_editor::{self as page, Editor};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let table = "alpha beta\ngamma\tdelta\nab\nepsilon zeta eta\n";
    fs::write(root.join("table.txt"), table).unwrap();
    for name in ["a.md", "b.md", "c.md"] {
        fs::write(root.join(name), "a needle\nplain\ntwo needles\n").unwrap();
    }
    let extension = root.with_file_name("placed-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"placed","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, window } = require('vscode');
const { writeFileSync } = require('node:fs');
const { join } = require('node:path');
const write = (name, value) => writeFileSync(join(__dirname, name), JSON.stringify(value));
const at = (lineNumber, column) => ({ position: { lineNumber, column }, viewPosition: { lineNumber, column } });
exports.activate = context => {
  context.subscriptions.push(
  commands.registerCommand('placed.cursors', async () => {
    await commands.executeCommand('createCursor', at(2, 3));
    await commands.executeCommand('createCursor', { ...at(4, 1), wholeLine: true });
    const told = window.activeTextEditor.selections.map(s => [s.start.line, s.start.character, s.end.line, s.end.character]);
    write('cursors.json', told);
  }),
  commands.registerCommand('placed.results', async () =>
    write('results.json', await commands.executeCommand('search.action.getSearchResults') ?? 'none')),
  languages.registerDefinitionProvider('plaintext', {
    provideDefinition: (_, __, token) => new Promise(done => token.onCancellationRequested(() => {
      write('stopped.json', true);
      done([]);
    })),
  }));
  write('ready.json', true);
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![root.join("table.txt").into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> &Editor {
    match &app.tabs[app.active] {
        Tab::Search(page) => page,
        _ => panic!("no Search Editor"),
    }
}

/// The files with their number of matches.
fn files(app: &Workbench) -> Vec<(String, usize)> {
    let mut files: Vec<(String, usize)> = vec![];
    for line in editor(app).doc.text.lines().skip(1) {
        if let Some(name) = line.strip_suffix(':').filter(|_| !line.starts_with(' ')) {
            files.push((name.to_owned(), 0));
        } else if let Some((_, count)) = files.last_mut() {
            *count += line.matches("needle").count();
        }
    }
    files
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
    let extension = root.with_file_name("placed-extension");
    let told = |name: &str| -> Option<Value> {
        serde_json::from_str(&fs::read_to_string(extension.join(name)).ok()?).ok()
    };
    let run = |cx: &mut AsyncApp, id: &str, args: Value| {
        let done = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.editor_command(id, &args, true, w, cx));
        assert!(done.unwrap(), "{id}");
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, ranges: &[(usize, usize)]| {
        let ranges = ranges.iter().map(|&(a, b)| (a..b, false)).collect();
        view.update(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.set_selections(ranges, cx));
        });
        draw(cx, "");
    };
    let selected = |cx: &mut AsyncApp| -> Vec<(usize, usize)> {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            let ranges = state.selections().into_iter();
            ranges.map(|(range, _)| (range.start, range.end)).collect()
        })
    };
    let at =
        |line: usize, column: usize| json!({"position": {"lineNumber": line, "column": column}});
    let boxed = |line, column, mouse, more: bool| {
        let mut args = at(line, column);
        args["viewPosition"] = args["position"].clone();
        args["mouseColumn"] = json!(mouse);
        args["doColumnSelect"] = json!(more);
        args
    };
    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("fixture.placed") && told("ready.json").is_some()
    );
    draw(cx, "");

    // An extension adds cursors, and sees them.
    view.read_with(cx, |app, _| app.execute("placed.cursors"));
    wait_for!(|_: &Workbench, _: &App| told("cursors.json").is_some());
    assert_eq!(
        told("cursors.json").unwrap(),
        json!([[0, 0, 0, 0], [1, 2, 1, 2], [3, 0, 4, 0]])
    );
    draw(cx, "placed-cursors");
    // The same place again takes the cursor away, but never the last one.
    run(cx, "createCursor", at(2, 3));
    assert_eq!(selected(cx), [(0, 0), (26, 43)]);
    select(cx, &[(0, 0)]);
    run(cx, "createCursor", at(1, 1));
    assert_eq!(selected(cx), [(0, 0)]);

    // The last cursor selects a word, and then goes on by whole words.
    select(cx, &[(0, 0), (13, 13)]);
    run(cx, "lastCursorWordSelect", at(2, 3));
    assert_eq!(selected(cx), [(0, 0), (11, 16)]);

    // A box starts at the cursor and has the columns that are seen.
    select(cx, &[(2, 2)]);
    run(cx, "columnSelect", boxed(4, 5, 5, true));
    assert_eq!(selected(cx), [(2, 4), (13, 15), (25, 25), (28, 30)]);
    draw(cx, "placed-box");
    run(cx, "columnSelect", boxed(2, 2, 2, false));
    assert_eq!(selected(cx), [(12, 12)]);

    // Escape stops an extension that still looks for places.
    select(cx, &[(1, 1)]);
    key(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| app.goto.is_asking());
    assert!(told("stopped.json").is_none());
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(!app.goto.is_asking()));
    wait_for!(|_: &Workbench, _: &App| told("stopped.json").is_some());

    // Without the view there are no results for an extension.
    view.read_with(cx, |app, _| app.execute("placed.results"));
    wait_for!(|_: &Workbench, _: &App| told("results.json").is_some());
    assert_eq!(told("results.json").unwrap(), json!("none"));
    key(cx, "cmd-shift-f");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let query = app.search.query.clone();
            query.update(cx, |input, cx| input.set_value("needle", w, cx));
            app.run_search(cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.search.matches.len() == 6 && !app.search.searching);
    fs::remove_file(extension.join("results.json")).unwrap();
    view.read_with(cx, |app, _| app.execute("placed.results"));
    wait_for!(|_: &Workbench, _: &App| told("results.json").is_some());
    let text = told("results.json").unwrap();
    let text = text.as_str().unwrap().replace("\r\n", "\n");
    assert!(text.contains("a.md") && text.contains("needle"), "{text}");
    assert!(text.ends_with("\n\n"), "{text:?}");

    // A key takes the results of one file out of a Search Editor.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("search.action.openInEditor"), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.tabs[app.active], Tab::Search(_)) && editor(app).search.matches.len() == 6
    });
    draw(cx, "");
    let names = |names: &[&str]| -> Vec<(String, usize)> {
        names.iter().map(|name| ((*name).to_owned(), 2)).collect()
    };
    view.read_with(cx, |app, _| {
        assert_eq!(files(app), names(&["a.md", "b.md", "c.md"]))
    });
    // The match with the cursor.
    let hit = |app: &Workbench, cx: &App| {
        let page = editor(app);
        let at = page.doc.editor.read(cx).selected_range();
        page.marks.iter().position(|mark| *mark == at)
    };
    for _ in 0..4 {
        key(cx, "f4");
    }
    view.read_with(cx, |app, cx| assert_eq!(hit(app, cx), Some(3)));
    key(cx, "cmd-shift-backspace");
    view.read_with(cx, |app, cx| {
        assert_eq!(files(app), names(&["a.md", "c.md"]));
        // The cursor is at the name of the next file.
        let page = editor(app);
        let at = page.doc.editor.read(cx).cursor();
        assert!(page.doc.text[at..].starts_with("c.md:"));
        assert_eq!(page.marks.len(), 4);
    });
    draw(cx, "placed-results");
    key(cx, "cmd-shift-backspace");
    view.read_with(cx, |app, _| assert_eq!(files(app), names(&["a.md"])));
    // One step brings them back, as any other change of a text.
    key(cx, "cmd-z");
    view.read_with(cx, |app, _| {
        assert_eq!(files(app), names(&["a.md", "c.md"]));
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(page::RERUN), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| files(app).len() == 3 && editor(app).marks.len() == 6);
    println!(
        "Verified cursors, words and boxes that extensions place, stopping a search for places, results as text, and taking files out of a Search Editor."
    );
}
