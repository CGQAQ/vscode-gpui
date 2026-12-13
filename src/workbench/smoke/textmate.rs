//! Inspect painted glyphs in an editor created from a grammar-only extension.
use super::*;

pub(super) fn builtin() -> bool {
    std::env::var_os("CODE_GPUI_BUILTIN_INJECTIONS_PROBE").is_some()
}

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    // Keep the three probe spans aligned in Quartz and JavaScript.
    let (fixture, source) = if builtin() {
        (
            "builtin-injection-fixture",
            "void\"hello\"; 12345; /* TODO */\n",
        )
    } else {
        ("grammar-fixture", "let \"hello\" <12345> /* TODO */\n")
    };
    fs::write(file, source).unwrap();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test");
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![fixtures.join(fixture), fixtures.join("scope-theme-fixture")],
    }
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut gpui::AsyncApp,
    draw: impl Fn(&mut gpui::AsyncApp, &str),
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    let (extension, language) = if builtin() {
        ("gpui.builtin-injection", "javascript")
    } else {
        ("gpui.grammar-probe", "quartz")
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded(extension)
        && app.is_loaded("gpui.scope-theme")
        && app.themes.iter().any(|theme| theme.id == "Nested Scopes")
        && app.tabs[app.active].doc().unwrap().language() == language);
    let nested = [0xff55dd, 0x55cc33, 0x00bbff];
    let light = [0xa31515, 0x098658, 0x795e26];
    for (step, colors) in [[0xce9178, 0xb5cea8, 0xdcdcaa], nested, light, light]
        .into_iter()
        .enumerate()
    {
        if step == 1 || step == 2 {
            view.downgrade()
                .update_in(cx, |a, w, cx| a.pick(Picker::Themes, w, cx))
                .unwrap();
            let (id, keys) = if step == 1 {
                ("Nested Scopes", ["n", "e", "s", "t", "e", "enter"])
            } else {
                ("Default Light Modern", ["l", "i", "g", "h", "t", "enter"])
            };
            for ch in keys {
                key(cx, ch);
            }
            wait_until!(view, cx, |_: &Workbench, cx: &App| cx
                .global::<theme::Active>()
                .id
                == id);
        }
        if step == 3 {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.extension_paths = vec![
                        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                            .join("host/test/syntax-tokens-fixture"),
                    ];
                    assert!(app.start_host(w, cx));
                })
                .unwrap();
            wait_until!(view, cx, |app: &Workbench, _: &App| app
                .is_loaded("gpui.syntax-tokens")
                && !app.is_loaded(extension));
        }
        // Only the TODO injection should disappear in a built-in language.
        let expected = [step != 3 || builtin(), step != 3 || builtin(), step != 3];
        let mut matches = [false; 3];
        for _ in 0..40 {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let (image, scale) = handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    let image = w.render_to_image().unwrap();
                    let scale = image.width() as f32 / f32::from(w.viewport_size().width);
                    (image, scale)
                })
                .unwrap();
            matches = view.read_with(cx, |app, cx| {
                let doc = app.tabs[app.active].doc().unwrap();
                assert!(!doc.dirty());
                let ranges = [5..10, 13..18, 23..27];
                std::array::from_fn(|i| {
                    let Some(b) = doc.editor.read(cx).range_to_bounds(&ranges[i]) else {
                        return false;
                    };
                    let pixel = |v: gpui::Pixels| (f32::from(v) * scale) as u32;
                    let expected = (colors[i] as u32).to_be_bytes();
                    (pixel(b.top())..pixel(b.bottom())).any(|y| {
                        (pixel(b.left())..pixel(b.right())).any(|x| {
                            let p = image.get_pixel(x, y).0;
                            (0..3).all(|j| p[j].abs_diff(expected[j + 1]) < 18)
                        })
                    })
                })
            });
            if matches == expected {
                break;
            }
        }
        draw(
            cx,
            [
                "grammar",
                "grammar-nested",
                "grammar-light",
                "grammar-removed",
            ][step],
        );
        assert_eq!(matches, expected, "TextMate colors at step {step}");
    }
    println!("Verified {language} syntax colors, injected scope, theme change and removal.");
}
