//! Languages of Code - OSS in a window without any extension: how files get
//! theirs, the list to choose one, and colors, settings and snippets.
use super::*;
use gpui::AsyncApp;

const ASSOCIATIONS: &str = "files.associations";

pub(super) fn launch(root: &Path) -> Launch {
    for (name, text) in [
        (
            "query.sql",
            "-- Orders\nSELECT name, 42\nFROM orders\nWHERE city = 'Bern'\n",
        ),
        (
            "card.scss",
            "// Card\n@mixin card($size: 2px, $map: (key: red)) {\n  &:hover #{$size} { margin: $size * 2; @include flex(center); }\n}\n.a { color: darken(#fff, 10%); }\n",
        ),
        ("Dockerfile", "# Image\nFROM node:24\nRUN echo \"hi\"\n"),
        (
            "main.go",
            "package main\n\nfunc main() {\n\tprintln(1)\n}\n",
        ),
        ("deploy", "#!/usr/bin/env python3\nprint(1)\n"),
        (
            "tables.sql",
            "-- #region Tables\nCREATE TABLE orders (\n\tid INT\n)\n-- #endregion\nSELECT 1\n",
        ),
        ("sample.custom", "puts \"hello\"\n"),
        (
            "main.rs",
            "fn main() {\n    let all = (42, 1.5, true, \"a\\n\");\n}\n",
        ),
    ] {
        fs::write(root.join(name), text).unwrap();
    }
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![root.join("main.rs").into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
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
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&root.join(name), None, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let language = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.map(|doc| doc.language().to_owned())
    };
    let is =
        |id: &'static str| move |app: &Workbench, _: &App| language(app).as_deref() == Some(id);
    // Whether a text has its color on the screen.
    let painted = |cx: &mut AsyncApp, text: &str, color: u32| {
        let (image, scale) = handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let image = w.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(w.viewport_size().width);
                (image, scale)
            })
            .unwrap();
        view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            let start = doc.text.find(text).unwrap();
            let range = start..start + text.len();
            let Some(area) = doc.editor.read(cx).range_to_bounds(&range) else {
                return false;
            };
            let pixel = |v: gpui::Pixels| (f32::from(v) * scale) as u32;
            let wanted = color.to_be_bytes();
            (pixel(area.top())..pixel(area.bottom())).any(|y| {
                (pixel(area.left())..pixel(area.right())).any(|x| {
                    let found = image.get_pixel(x, y).0;
                    (0..3).all(|at| found[at].abs_diff(wanted[at + 1]) < 18)
                })
            })
        })
    };
    macro_rules! wait_for_colors {
        ($($text:expr => $color:expr),+ $(,)?) => {
            for (text, color) in [$(($text, $color)),+] {
                let mut done = false;
                for _ in 0..60 {
                    done = painted(cx, text, color);
                    if done { break; }
                    cx.background_executor().timer(Duration::from_millis(80)).await;
                }
                if !done { draw(cx, "language-colors-failed"); }
                assert!(done, "{text:?} has no color #{color:06x}");
            }
        };
    }
    let (keyword, text, number, comment) = (0xff7b72, 0xa5d6ff, 0xb5cea8, 0x8b949e);

    // The window colors these without the extension host.
    wait_for!(is("rust"));
    wait_for_colors!("42" => number, "1.5" => number, "\\n" => 0xd7ba7d);
    draw(cx, "language-rust");
    wait_for!(|app: &Workbench, _: &App| app.host.is_none());

    // A language with a TextMate grammar starts the host for its colors.
    open(cx, "query.sql");
    wait_for!(is("sql"));
    wait_for_colors!("-- Orders" => comment, "SELECT" => keyword, "42" => number, "'Bern'" => text);
    draw(cx, "language-sql");
    // Tree-sitter reads this one as CSS, which gets only a few colors right.
    open(cx, "card.scss");
    wait_for!(is("scss"));
    wait_for_colors!("// Card" => comment, "mixin" => 0xc586c0, "$size" => 0x9cdcfe, "red" => 0xce9178);
    draw(cx, "language-scss");
    open(cx, "Dockerfile");
    wait_for!(is("dockerfile"));
    wait_for_colors!("# Image" => comment, "FROM" => keyword, "\"hi\"" => text);
    draw(cx, "language-dockerfile");

    // Lines fold by their indentation and between the markers of the language.
    open(cx, "tables.sql");
    let folds = |app: &Workbench, cx: &App| -> Vec<(usize, usize)> {
        let doc = app.tabs[app.active].doc().unwrap();
        let all = doc.editor.read(cx).fold_candidates().iter();
        all.map(|fold| (fold.start_line, fold.end_line)).collect()
    };
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == [(0, 5), (1, 3)]);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.fold_command("editor.foldAllMarkerRegions", &Default::default(), w, cx);
        })
        .unwrap();
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        let folded = doc.editor.read(cx).display_map().folded_ranges().to_vec();
        assert_eq!(
            folded
                .iter()
                .map(|fold| fold.start_line)
                .collect::<Vec<_>>(),
            [0]
        );
    });
    wait_for_colors!("SELECT" => keyword);
    draw(cx, "language-folds");

    // Go uses tabs, whatever the user wants elsewhere.
    open(cx, "main.go");
    wait_for!(is("go"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.get("editor.insertSpaces", "go"), false);
        assert_ne!(app.settings.get("editor.insertSpaces", "rust"), false);
        assert!(app.settings.user.get("[go]").is_none());
    });

    // A name without an ending says nothing, so the first line counts.
    open(cx, "deploy");
    wait_for!(is("python"));

    open(cx, "sample.custom");
    wait_for!(is("plaintext"));
    key(cx, "cmd-k");
    key(cx, "m");
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Modes(_))));
    draw(cx, "language-list");
    let titles = |app: &Workbench| -> Vec<String> {
        app.choices.iter().map(|row| row.title.clone()).collect()
    };
    view.read_with(cx, |app, _| {
        let titles = titles(app);
        assert_eq!(
            titles[..5],
            [
                "Auto Detect",
                "Configure File Association for '.custom'...",
                "Configure 'Plain Text' language based settings...",
                "Search Marketplace Extensions for '.custom'...",
                "Batch",
            ]
        );
        let group = app.choices[4].group.as_deref();
        assert_eq!(group, Some("languages (identifier)"));
        assert!(titles.contains(&"MS SQL".into()) && titles.contains(&"Raku".into()));
    });
    // The ending of a file finds its language too.
    for name in [".", "h", "l", "s", "l"] {
        key(cx, name);
    }
    wait_for!(|app: &Workbench, _: &App| titles(app) == ["HLSL"]);
    draw(cx, "language-by-ending");
    key(cx, "enter");
    wait_for!(is("hlsl"));

    // Give all files with this ending a language.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.choose_mode(w, cx);
            app.choose(1, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.as_ref().map(Picker::prompt)
            == Some("Select Language Mode to Associate with '.custom'")
    });
    for name in ["r", "u", "b", "y"] {
        key(cx, name);
    }
    wait_for!(|app: &Workbench, _: &App| titles(app).first().is_some_and(|name| name == "Ruby"));
    draw(cx, "language-association");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.settings.user.get(ASSOCIATIONS) == Some(&json!({"*.custom": "ruby"}))
    });
    // The choice for this one editor still counts, until it is given up.
    wait_for!(is("hlsl"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.choose_mode(w, cx);
            app.choose(0, w, cx);
        })
        .unwrap();
    wait_for!(is("ruby"));
    wait_for_colors!("\"hello\"" => text);
    draw(cx, "language-ruby");
    view.update(cx, |app, cx| {
        app.write_setting(false, &[ASSOCIATIONS], Some(json!({"*.custom": "ini"})), cx)
            .unwrap();
    });
    wait_for!(is("ini"));

    // A new file has no name to tell its language, so only a choice counts.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.new_file(w, cx);
            let editor = app.tabs[app.active].doc().unwrap().editor.clone();
            editor.update(cx, |state, cx| {
                state.insert("SELECT 'new'", w, cx);
            });
            app.choose_mode(w, cx);
        })
        .unwrap();
    for name in ["m", "s", "space", "s", "q", "l"] {
        key(cx, name);
    }
    key(cx, "enter");
    wait_for!(is("sql"));
    wait_for_colors!("SELECT" => keyword, "'new'" => text);
    draw(cx, "language-new-file");
    println!(
        "Verified languages by name, first line and association, their list, settings and colors."
    );
}
