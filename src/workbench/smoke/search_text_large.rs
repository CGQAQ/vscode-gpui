//! Twenty thousand results in a Search Editor: showing them, typing between
//! them, scrolling and searching again.
use super::*;
use crate::workbench::search_editor::{self as editor, Editor};
use gpui::AsyncApp;
use std::{ops::Range, time::Instant};

const FILES: usize = 200;
const LINES: usize = 100;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("many");
    for folder in 0..10 {
        fs::create_dir_all(base.join(format!("part{folder}"))).unwrap();
    }
    for file in 0..FILES {
        let lines = (0..LINES).map(|line| {
            format!(
                "    let value_{line} = needle({line}, \"some text\");\n    call(value_{line});\n"
            )
        });
        let name = format!("part{}/file{file:03}.rs", file % 10);
        fs::write(base.join(name), lines.collect::<String>()).unwrap();
    }
    fs::write(base.join("start.txt"), "start\n").unwrap();
    Launch {
        files: vec![base.join("start.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![],
    }
}

fn active(app: &Workbench) -> &Editor {
    let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
        panic!("Expected a Search Editor")
    };
    page
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    // How long each key and the frame after it take, on average.
    let time = |cx: &mut AsyncApp, count: u32, keys: &[&'static str]| {
        let start = Instant::now();
        for _ in 0..count {
            for name in keys {
                key(cx, name);
                draw(cx, "");
            }
        }
        start.elapsed().as_secs_f32() * 1000. / (count * keys.len() as u32) as f32
    };
    let measure = |cx: &mut AsyncApp| {
        let page = time(cx, 30, &["pagedown"]);
        let ends = time(cx, 3, &["cmd-end", "cmd-home"]);
        time(cx, 1, &["down", "down", "end"]);
        let letter = time(cx, 20, &["x"]);
        let undo = time(cx, 1, &["cmd-z"]);
        format!("page {page:.1} ms, end {ends:.1} ms, letter {letter:.1} ms, Undo {undo:.1} ms")
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app.host.is_some());
    draw(cx, "");
    let start = Instant::now();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let fields = json!({ "query": "needle", "contextLines": 1, "focusResults": true });
            app.native_command(editor::NEW, &fields, w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| !active(app)
        .marks
        .is_empty());
    let found = start.elapsed();
    draw(cx, "");
    let shown = start.elapsed();
    let text = view.read_with(cx, |app, _| {
        let page = active(app);
        assert_eq!(page.marks.len(), FILES * LINES);
        page.doc.text.clone()
    });
    // The lines in sight get their colors, also at the other end. How long
    // does the window stand still for them?
    let mut pause = Duration::ZERO;
    let mut colors = async |cx: &mut AsyncApp, lines: Range<u32>| {
        let start = Instant::now();
        let mut colored = None;
        while colored.is_none_or(|at: Duration| start.elapsed() < at + Duration::from_secs(1)) {
            assert!(start.elapsed() < Duration::from_secs(60), "No colors");
            let last = Instant::now();
            cx.background_executor()
                .timer(Duration::from_millis(5))
                .await;
            pause = pause.max(last.elapsed());
            let first = view.read_with(cx, |app, _| {
                let colors = app.layers.tokens.answer(active(app).doc.key().unwrap());
                colors.and_then(|(_, data)| data.first().copied())
            });
            if first.is_some_and(|line| lines.contains(&line)) {
                colored.get_or_insert(start.elapsed());
            }
        }
        colored.unwrap()
    };
    let top = colors(cx, 0..10).await;
    draw(cx, "search-text-large-top");
    key(cx, "cmd-end");
    draw(cx, "");
    let end = colors(cx, 39_000..41_000).await;
    draw(cx, "search-text-large-end");
    key(cx, "cmd-home");
    draw(cx, "");
    colors(cx, 0..10).await;
    let results = measure(cx);
    let matches = time(cx, 30, &["f4"]);
    draw(cx, "search-text-large");

    let start = Instant::now();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(editor::LESS), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        active(app).doc.text.len() < text.len()
    });
    draw(cx, "");
    let replaced = start.elapsed();

    // The same text in a file, to compare.
    let file = root.with_file_name("many").join("same.txt");
    fs::write(&file, text.as_bytes()).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&file, None, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    draw(cx, "");
    let plain = measure(cx);
    println!(
        "{} bytes, {} lines. Found after {found:?}, shown after {shown:?}, replaced after {replaced:?}.\nColors after {top:?}, at the end after {end:?}, longest pause {pause:?}.\nResults: {results}, match {matches:.1} ms\nThe same in a file: {plain}",
        text.len(),
        text.lines().count(),
    );
    println!(
        "Verified 20,000 results in a Search Editor: showing, scrolling, typing and searching again."
    );
}
