//! The dots on the edges between the parts, the edges of letters, and menus of
//! the system.
use super::*;
use gpui::{AsyncApp, MouseMoveEvent, PlatformInput, TextRenderingMode, point};

const GRIP: u32 = 0xff_00_aa;

pub(super) fn launch(root: &Path) -> Launch {
    let text: String = (1..=40).map(|n| format!("some words {n}\n")).collect();
    fs::write(root.join("words.txt"), text).unwrap();
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: true,
        files: vec![root.join("words.txt").into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
            app.refresh_color_themes(None, cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let picture = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, _| w.render_to_image().unwrap())
            .unwrap()
    };
    let hover = |cx: &mut AsyncApp, x: f32, y: f32| {
        let position = point(px(x), px(y));
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let event = MouseMoveEvent {
                        position,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseMove(event), cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    // On how many edges there are dots.
    let grips = |cx: &mut AsyncApp| {
        let [red, green, blue] = [16, 8, 0].map(|shift| (GRIP >> shift) as u8);
        let mut places: Vec<(u32, u32)> = vec![];
        for (x, y, pixel) in picture(cx).enumerate_pixels() {
            let near = |place: &(u32, u32)| place.0.abs_diff(x) < 40 && place.1.abs_diff(y) < 40;
            if pixel.0 == [red, green, blue, 0xff] && !places.iter().any(near) {
                places.push((x, y));
            }
        }
        places.len()
    };
    let until = async |cx: &mut AsyncApp, wanted: usize| {
        let mut seen = grips(cx);
        for _ in 0..100 {
            if seen == wanted {
                break;
            }
            let timer = cx.background_executor().timer(Duration::from_millis(40));
            timer.await;
            draw(cx, "");
            seen = grips(cx);
        }
        assert_eq!(seen, wanted);
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.tabs.is_empty());
    let color = json!({"modernSash.gripForeground": format!("#{GRIP:06x}")});
    set(cx, "workbench.colorCustomizations", color);
    for id in ["workbench.action.focusPanel", "secondary"] {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    }

    // Dots that stay, and dots that hide while the mouse rests.
    set(cx, "workbench.sash.autoHideGrippers", json!(false));
    until(cx, 3).await;
    draw(cx, "system-look-grips");
    set(cx, "workbench.sash.autoHideGrippersDelay", json!(1500));
    set(cx, "workbench.sash.autoHideGrippers", json!(true));
    until(cx, 0).await;
    assert!(view.read_with(cx, |app, _| app.grips.hidden()));
    // The same place again is no move.
    hover(cx, 500., 300.);
    until(cx, 3).await;
    until(cx, 0).await;
    hover(cx, 500., 300.);
    assert!(view.read_with(cx, |app, _| app.grips.hidden()));
    // Below the mouse, the lit edge is enough.
    set(cx, "workbench.sash.autoHideGrippers", json!(false));
    set(cx, "workbench.sash.hoverDelay", json!(0));
    let edge = view.read_with(cx, |app, _| app.activity_width() + app.sidebar_width);
    hover(cx, edge - 2., 300.);
    until(cx, 2).await;
    draw(cx, "system-look-lit");
    hover(cx, 500., 300.);
    until(cx, 3).await;

    // Letters with grey edges.
    if !cfg!(target_os = "macos") {
        let colorful = |cx: &mut AsyncApp| {
            let image = picture(cx);
            let words = image.enumerate_pixels().filter(|(x, y, _)| {
                let (wide, high) = image.dimensions();
                (wide * 2 / 5..wide / 2).contains(x) && (high / 5..high / 2).contains(y)
            });
            words
                .filter(|(.., pixel)| pixel.0[0].abs_diff(pixel.0[2]) > 40)
                .count()
        };
        let mode = |cx: &mut AsyncApp| cx.update(|cx| cx.text_rendering_mode());
        assert_eq!(mode(cx), TextRenderingMode::PlatformDefault);
        let before = colorful(cx);
        draw(cx, "system-look-usual");
        set(cx, "workbench.fontAliasing", json!("antialiased"));
        assert_eq!(mode(cx), TextRenderingMode::Grayscale);
        let after = colorful(cx);
        draw(cx, "system-look-grey");
        // The system can have grey ones already.
        assert!(
            after == 0 && (before == 0 || before > 200),
            "{before} {after}"
        );
        set(cx, "workbench.fontAliasing", json!("default"));
        assert_eq!(colorful(cx), before);
    }

    // Windows tells which menus it would draw.
    #[cfg(windows)]
    {
        use crate::workbench::system_look::native::dark;
        let usual = dark().unwrap();
        for (theme, setting, wanted) in [
            (theme::DARK, "auto", true),
            (theme::LIGHT, "auto", false),
            (theme::LIGHT, "dark", true),
            (theme::DARK, "light", false),
            (theme::DARK, "default", usual),
        ] {
            set(cx, "workbench.colorTheme", json!(theme));
            set(cx, "window.systemColorTheme", json!(setting));
            assert_eq!(dark(), Some(wanted), "{theme} {setting}");
        }
        set(cx, "window.systemColorTheme", json!("dark"));
        set(cx, "window.autoDetectColorScheme", json!(true));
        assert_eq!(dark(), Some(usual));
    }
    println!(
        "Verified dots on the edges that hide while the mouse rests, letters with grey edges, and dark menus of the system."
    );
}
