//! Inspect painted glyphs in an editor created from a grammar-only extension.
use super::*;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    fs::write(file, "let \"hello\" <12345> /* TODO */\n").unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/grammar-fixture"),
        ],
    }
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut gpui::AsyncApp,
    draw: impl Fn(&mut gpui::AsyncApp, &str),
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("gpui.grammar-probe")
        && app.tabs[app.active].doc().unwrap().language() == "quartz");
    let light = [0xa31515, 0x098658, 0x795e26];
    for (step, colors) in [[0xce9178, 0xb5cea8, 0xdcdcaa], light, light]
        .into_iter()
        .enumerate()
    {
        if step == 1 {
            view.downgrade()
                .update_in(cx, |a, w, cx| a.pick(Picker::Themes, w, cx))
                .unwrap();
            for ch in ["l", "i", "g", "h", "t", "enter"] {
                key(cx, ch);
            }
            wait_until!(view, cx, |_: &Workbench, cx: &App| theme::palette(cx)
                .sidebar
                == 0xf8f8f8);
        }
        if step == 2 {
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
                && !app.is_loaded("gpui.grammar-probe"));
        }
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
            if matches == [step != 2; 3] {
                break;
            }
        }
        draw(cx, ["grammar", "grammar-light", "grammar-removed"][step]);
        assert_eq!(matches, [step != 2; 3], "TextMate colors at step {step}");
    }
    println!(
        "Verified grammar-only language selection, embedded scope, injection, theme change and removal."
    );
}
