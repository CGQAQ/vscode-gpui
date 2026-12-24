//! What the built-in extension for PHP knows: suggestions, a description, the
//! parameters of a function, and what to do when it can't find PHP.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("site");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let file = base.join("index.php");
    fs::write(&file, "<?php\n$greeting = 'Hello';\n\n").unwrap();
    // Some computers have PHP and others don't.
    let settings = json!({"php.validate.executablePath": "missing/php"});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    macro_rules! settle {
        ($name:expr) => {
            for _ in 0..12 {
                draw(cx, "");
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            draw(cx, $name);
        };
    }
    let offers =
        |name: &'static str| move |app: &Workbench, _: &App| suggested(app).contains(&name);
    let go = |cx: &mut AsyncApp, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let at = Pos { line, character };
                app.set_selection(app.active, at, at, cx);
            })
            .unwrap();
        draw(cx, "");
    };

    wait_for!(|app: &Workbench, _: &App| !app.notices.list.items().is_empty());
    settle!("php-missing");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.notice_command("notifications.clearAll", w, cx)
        })
        .unwrap();

    go(cx, 2, 0);
    for letter in ["s", "t", "r", "_", "r", "e", "p"] {
        key(cx, letter);
    }
    wait_for!(offers("str_replace"));
    settle!("php-names");
    key(cx, "escape");
    for letter in ["l", "a", "c", "e", "("] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| app.signatures.visible.is_some());
    for letter in ["$", "g", "r"] {
        key(cx, letter);
    }
    wait_for!(offers("$greeting"));
    settle!("php-parameters");
    key(cx, "escape");
    key(cx, "escape");

    go(cx, 2, 4);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("hover"), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let text = hovers_probe::says(app).concat();
        text.contains("Replace all occurrences of the search string")
    });
    settle!("php-hover");
    println!(
        "Verified suggestions, parameters and descriptions for PHP, and the message without a program for it."
    );
}
