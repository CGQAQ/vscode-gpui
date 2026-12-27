//! A performance profile of a program that is debugged, its page with tables and
//! a chart, the lenses in the sources, and a big picture of the memory.
use super::markdown_preview_probe::Page;
use super::*;
use gpui::AsyncApp;
use host::debug::Status;

const SCRIPT: &str = "import { basename } from 'node:path';

function peel(apple) {
  const end = performance.now() + 3;
  while (performance.now() < end) basename('a/' + apple);
}

function harvest() {
  for (const apple of ['Boskoop', 'Gala']) peel(apple);
}

setInterval(harvest, 9);
console.log('ready');
";

/// A text in it is so long that nobody should read the file for nothing.
fn snapshot() -> Value {
    let long = "apple ".repeat(2_000_000);
    json!({
        "snapshot": {"meta": {
            "node_fields": ["type", "name", "id", "self_size", "edge_count"],
            "node_types": [["synthetic", "object", "string"], "string", "number", "number", "number"],
            "edge_fields": ["type", "name_or_index", "to_node"],
            "edge_types": [["property", "shortcut"], "string_or_number", "node"],
        }},
        "nodes": [0, 0, 1, 0, 1, 1, 1, 3, 100, 2, 1, 2, 5, 60, 1, 2, 4, 7, 12_000_000, 0],
        "edges": [1, 3, 5, 0, 3, 10, 0, 5, 15, 0, 5, 15],
        "strings": ["", "Orchard", "Basket", "basket", long, "note"],
    })
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("orchard");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let settings = json!({"git.openRepositoryInParentFolders": "never"});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    let script = base.join("orchard.mjs");
    fs::write(&script, SCRIPT).unwrap();
    fs::write(base.join("big.heapsnapshot"), snapshot().to_string()).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![script.into()],
        extensions: vec![],
    }
}

/// The page that is in front, if it shows this kind of file.
fn pane(app: &Workbench, kind: &str) -> Option<String> {
    let pane = app.tabs.get(app.active)?.pane()?;
    let shown = pane.view_type.as_deref() == Some(&format!("jsProfileVisualizer.{kind}.table"));
    shown.then(|| pane.id.clone())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("orchard")).unwrap();
    let offers = |title: &'static str| {
        move |app: &Workbench, _: &App| app.choices.iter().any(|item| item.title == title)
    };
    let status = |app: &Workbench| {
        let mut texts = app.status.iter().map(|item| item.entry.text.clone());
        texts.any(|text| text.contains("Click to Stop Profiling"))
    };
    wait_for!(|app: &Workbench, _: &App| {
        let known = app.debug.debuggers.as_ref();
        known.is_some_and(|list| list.iter().any(|language| language == "javascript"))
    });
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        let lines = app.repl.output();
        lines.iter().any(|line| line.text.contains("ready"))
    });

    // The questions, and what says that the profile runs.
    view.read_with(cx, |app, _| app.execute("extension.js-debug.startProfile"));
    wait_for!(offers("Heap Snapshot"));
    draw(cx, "js-profile-kinds");
    key(cx, "enter");
    wait_for!(offers("Manual"));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| status(app));
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    draw(cx, "js-profile-runs");
    view.read_with(cx, |app, _| app.execute("extension.js-debug.stopProfile"));
    wait_for!(|app: &Workbench, _: &App| pane(app, "cpuprofile").is_some() && !status(app));
    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);

    // The slowest function comes first, and shows who called it.
    let page = Page {
        view,
        id: view.read_with(cx, |app, _| pane(app, "cpuprofile").unwrap()),
    };
    let row =
        "[...document.querySelectorAll('.row')].find(row => row.textContent.includes('peel'))";
    page.until(cx, &format!("{row}?.textContent.includes('orchard.mjs:3')"))
        .await;
    page.until(
        cx,
        &format!("({row}.querySelector('.twistie').click(), true)"),
    )
    .await;
    page.until(cx, &format!("{row}.getAttribute('aria-expanded') === 'true' && {row}.nextSibling.textContent.includes('harvest')"))
        .await;
    draw(cx, "js-profile-table");
    #[cfg(windows)]
    page.picture(cx, "js-profile-table-page").await;
    page.until(
        cx,
        "(document.querySelector('[data-name=chart]').click(), document.querySelector('canvas').clientHeight > 100)",
    )
    .await;
    page.until(cx, "(() => { const chart = document.querySelector('canvas'); for (const key of ['ArrowDown', 'ArrowDown', '+', '+']) chart.dispatchEvent(new KeyboardEvent('keydown', { key })); return document.querySelector('.said').textContent.length > 0; })()")
        .await;
    #[cfg(windows)]
    page.picture(cx, "js-profile-chart-page").await;

    // A place opens the source, which tells what each function took.
    page.until(
        cx,
        &format!("(document.querySelector('[data-name=up]').click(), Boolean({row}))"),
    )
    .await;
    page.until(cx, &format!("({row}.querySelector('a').click(), true)"))
        .await;
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc();
        doc.is_some_and(|doc| doc.path.as_deref() == Some(&base.join("orchard.mjs")))
            && app.lenses.has_part("Self Time")
    });
    draw(cx, "js-profile-lenses");
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert_eq!(doc.editor.read(cx).cursor_position().line, 2);
        app.execute("extension.jsProfileVisualizer.table.clearCodeLenses");
    });
    wait_for!(|app: &Workbench, _: &App| !app.lenses.has_part("Self Time"));

    // The text of a big file is not read, since nobody needs it.
    let big = base.join("big.heapsnapshot");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&big, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let mut texts = app.tabs.iter().filter_map(Tab::doc);
        assert!(texts.all(|doc| doc.path.as_deref() != Some(&big)));
        pane(app, "heapsnapshot").is_some()
    });
    let page = Page {
        view,
        id: view.read_with(cx, |app, _| pane(app, "heapsnapshot").unwrap()),
    };
    page.until(
        cx,
        "document.querySelector('.row')?.textContent.includes('Orchard')",
    )
    .await;
    let open = |place: &str| {
        format!(
            "(document.querySelectorAll('.row')[{place}].querySelector('.twistie').click(), true)"
        )
    };
    page.until(cx, &open("0")).await;
    let says = |place: usize, text: &str| {
        format!("document.querySelectorAll('.row')[{place}]?.textContent.includes('{text}')")
    };
    page.until(cx, &says(1, "@3")).await;
    page.until(cx, &open("1")).await;
    page.until(cx, &says(2, "note: \"apple")).await;
    page.until(cx, &says(3, "basket: Basket")).await;
    draw(cx, "js-profile-snapshot");
    #[cfg(windows)]
    page.picture(cx, "js-profile-snapshot-page").await;
    println!(
        "Verified a profile of a program that is debugged, its tables and chart, the lenses in its sources, and a big heap snapshot whose text nobody reads."
    );
}
