//! Matches in files that no editor opens: a very long log, and a text with
//! letters of an old encoding.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("logs");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("notes.txt"), "find the needle\n").unwrap();
    fs::write(base.join("old.txt"), b"caf\xe9\nneedle in caf\xe9\n").unwrap();
    let line = "12:30:01 everything is fine\n";
    let many = line.repeat((1 << 20) / line.len());
    let mut log = fs::File::create(base.join("server.log")).unwrap();
    for _ in 0..70 {
        log.write_all(many.as_bytes()).unwrap();
    }
    log.write_all("12:30:02 🌍 a needle at last\n".as_bytes())
        .unwrap();
    Launch {
        files: vec![],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        extensions: vec![],
    }
}

fn found(app: &Workbench) -> Vec<(String, usize, usize)> {
    let place = |hit: &crate::workspace::search::Match| {
        (name(&hit.path), hit.start.line, hit.start.character)
    };
    app.search.matches.iter().map(place).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = root.with_file_name("logs");
    let typed = |cx: &mut AsyncApp, pick: fn(&Workbench) -> &Entity<InputState>, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = pick(app).clone();
                w.focus(&input.focus_handle(cx), cx);
                input.update(cx, |input, cx| input.insert(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let ready = |app: &Workbench, _: &App| {
        !app.search.searching && !app.search.applying && !app.search.matches.is_empty()
    };
    key(cx, "cmd-shift-h");
    typed(cx, |app| &app.search.query, "needle");
    typed(cx, |app| &app.search.replacement, "pin");
    wait_until!(view, cx, |app: &Workbench, cx: &App| ready(app, cx)
        && app.search.matches[0].replacement.is_some());
    let last = 70 * ((1 << 20) / "12:30:01 everything is fine\n".len());
    let long = ("server.log".to_owned(), last, 14);
    let old = ("old.txt".to_owned(), 1, 0);
    view.read_with(cx, |app, _| {
        let notes = ("notes.txt".to_owned(), 0, 9);
        assert_eq!(found(app), [notes, old.clone(), long.clone()]);
    });
    draw(cx, "search-long-found");

    // The page in place of the file says why it doesn't open.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let how = search::list::Opening::default();
            app.open_match(2, how, w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Unopened(page)) if name(&page.path) == "server.log")
    });
    draw(cx, "search-long-page");

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.apply_replacements(app.search.matches.clone(), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, cx: &App| ready(app, cx)
        && found(app).len() == 2);
    view.read_with(cx, |app, _| {
        assert_eq!(found(app), [old, long]);
        let said = "old.txt and server.log stay as they are, because an editor can't open them.";
        assert_eq!(app.toast.as_ref().unwrap().1, said);
    });
    let text = fs::read_to_string(base.join("notes.txt")).unwrap();
    assert_eq!(text, "find the pin\n");
    assert!(
        fs::read(base.join("old.txt"))
            .unwrap()
            .starts_with(b"caf\xe9")
    );
    draw(cx, "search-long-replaced");
    println!(
        "Verified matches in a very long log and in a text with broken letters, and a replacement that leaves them out."
    );
}
