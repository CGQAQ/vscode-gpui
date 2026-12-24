//! The pictures of a folder, one at a time.
use super::*;
use crate::workbench::{
    file_commands,
    media::{
        self,
        carousel::{self, Carousel},
        decode::Trouble,
        zoom::Scale,
    },
};
use gpui::{
    AsyncApp, Focusable, Modifiers, MouseMoveEvent, PlatformInput, Point, ScrollDelta, ScrollEvent,
    point,
};
use image::{Rgba, RgbaImage};

const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="90" height="60">
<rect width="90" height="60" fill="#2050c8"/></svg>
"##;

fn plain(width: u32, height: u32, [r, g, b]: [u8; 3]) -> RgbaImage {
    RgbaImage::from_pixel(width, height, Rgba([r, g, b, 255]))
}

pub(super) fn launch(root: &Path) -> Launch {
    for folder in ["shots", "many", "empty"] {
        fs::create_dir(root.join(folder)).unwrap();
    }
    let shots = root.join("shots");
    let colors = |x: u32, y: u32| Rgba([x as u8, y as u8 * 2, 90, 255]);
    for (name, picture) in [
        ("b10.png", plain(300, 200, [200, 40, 40])),
        ("b2.jpg", plain(200, 300, [40, 160, 60])),
        (
            "Clear.webp",
            RgbaImage::from_fn(64, 64, |x, _| Rgba([200, 40, 40, (x * 4) as u8])),
        ),
        ("wide.bmp", RgbaImage::from_fn(256, 100, colors)),
    ] {
        if name.ends_with("jpg") {
            let picture = image::DynamicImage::ImageRgba8(picture).into_rgb8();
            picture.save(shots.join(name)).unwrap();
        } else {
            picture.save(shots.join(name)).unwrap();
        }
    }
    fs::write(shots.join("a.svg"), DRAWING).unwrap();
    fs::write(shots.join("broken.png"), "This is no picture.\n").unwrap();
    fs::write(shots.join("notes.txt"), "Notes\n").unwrap();
    for index in 0..400u32 {
        let color = [(index / 2) as u8, 80, 255 - (index / 2) as u8];
        let name = format!("many/{index:03}.png");
        plain(24, 24, color).save(root.join(name)).unwrap();
    }
    Launch::from_args([root.as_os_str().to_owned()]).unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "")
        };
    }
    let root = &workspace::canonicalize(root).unwrap();
    let shots = root.join("shots");
    fn page(app: &Workbench) -> Option<&Entity<Carousel>> {
        match app.tabs.get(app.active)? {
            Tab::Carousel(page) => Some(&page.carousel),
            _ => None,
        }
    }
    fn here<'a>(app: &'a Workbench, cx: &'a App) -> &'a Carousel {
        page(app).unwrap().read(cx)
    }
    // The name of the picture that can be seen.
    fn shown(app: &Workbench, cx: &App) -> Option<String> {
        let carousel = page(app)?.read(cx);
        let viewer = carousel.viewer()?.read(cx);
        let ready = viewer.shown().is_some() || viewer.trouble().is_some();
        (ready && !viewer.waits()).then(|| name(carousel.file()))
    }
    let browse = |cx: &mut AsyncApp, chosen: &[&str]| {
        let chosen = chosen
            .iter()
            .map(|name| root.join(name))
            .collect::<Vec<_>>();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_side(Sidebar::Explorer, w, cx);
                app.expanded = true;
                for path in &chosen {
                    app.show_in_tree(path, true);
                }
                let selection = &mut app.explorer.selection;
                selection.single(chosen.first().cloned());
                for path in &chosen[1..] {
                    selection.pick(&app.workspace, path, true, false);
                }
                w.focus(&app.explorer.focus, cx);
                app.command(&Cmd(carousel::OPEN), w, cx);
            })
            .unwrap();
    };
    let send = |cx: &mut AsyncApp, events: Vec<PlatformInput>| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    for event in events {
                        w.dispatch_event(event, cx);
                    }
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, position: Point<gpui::Pixels>| {
        let event = MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        };
        send(cx, vec![PlatformInput::MouseMove(event)]);
    };
    let press = |cx: &mut AsyncApp, at: Point<gpui::Pixels>| {
        click(
            cx,
            f32::from(at.x),
            f32::from(at.y),
            1,
            Modifiers::default(),
        );
        draw(cx, "");
    };
    let look = |cx: &mut AsyncApp, name: &str, at: Point<gpui::Pixels>| {
        draw(cx, name);
        let factor = view
            .downgrade()
            .update_in(cx, |_, w, _| w.scale_factor())
            .unwrap();
        let [x, y] = [at.x, at.y].map(|v| (f32::from(v) * factor) as u32);
        let shot = image::open(format!("target/smoke/{name}.png")).unwrap();
        shot.into_rgb8().get_pixel(x, y).0
    };
    let near = |color: [u8; 3], wanted: [u8; 3]| {
        let far = (0..3).any(|i| color[i].abs_diff(wanted[i]) > 8);
        assert!(!far, "{color:?} instead of {wanted:?}");
    };
    let small_at =
        |cx: &mut AsyncApp, index| view.read_with(cx, |app, cx| here(app, cx).small_at(index));
    let room = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            here(app, cx).viewer().unwrap().read(cx).room()
        })
    };

    // One picture brings the others of its folder, in the order of names.
    browse(cx, &["shots/b2.jpg"]);
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("b2.jpg"));
    wait_for!(|app: &Workbench, cx: &App| here(app, cx).small() == [5, 1]);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.tabs[app.active].title(), "Images Preview");
            assert_eq!(here(app, cx).place(), (2, 6));
            let focus = here(app, cx).viewer().unwrap().focus_handle(cx);
            assert!(focus.is_focused(w));
            // The status bar and the palette leave this tab out.
            assert!(app.active_viewer(cx).is_none());
            assert!(!app.image_command_listed(media::ZOOM_IN, cx));
        })
        .unwrap();
    let middle = room(cx).center();
    near(look(cx, "carousel-open", middle), [40, 160, 60]);

    // The order is that of plain texts: 10 comes before 2.
    for (key_name, wanted) in [
        ("right", "broken.png"),
        ("right", "Clear.webp"),
        ("right", "wide.bmp"),
        ("right", "wide.bmp"),
        ("left", "Clear.webp"),
        ("left", "broken.png"),
    ] {
        key(cx, key_name);
        wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some(wanted));
    }
    view.read_with(cx, |app, cx| {
        let viewer = here(app, cx).viewer().unwrap().read(cx);
        assert_eq!(viewer.trouble(), Some(Trouble::Broken));
    });
    draw(cx, "carousel-broken");
    for wanted in ["b2.jpg", "b10.png", "a.svg", "a.svg"] {
        key(cx, "left");
        wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some(wanted));
    }

    // Clicks and commands zoom. The next picture is whole again.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(media::ZOOM_IN), w, cx))
        .unwrap();
    let scale = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            here(app, cx).viewer().unwrap().read(cx).scale()
        })
    };
    assert_eq!(scale(cx), Scale::Times(1.5));
    press(cx, middle);
    assert_eq!(scale(cx), Scale::Times(2.));
    near(look(cx, "carousel-zoomed", middle), [32, 80, 200]);
    key(cx, "right");
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("b10.png"));
    assert_eq!(scale(cx), Scale::Fit);

    // The buttons at the sides show while the mouse is near.
    let area = room(cx);
    let next = point(area.right() - px(24.), area.center().y + px(4.));
    let before = point(area.left() + px(24.), area.center().y + px(4.));
    hover(cx, area.center());
    draw(cx, "carousel-hover");
    press(cx, next);
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("b2.jpg"));
    press(cx, before);
    press(cx, before);
    press(cx, before);
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("a.svg"));
    assert_eq!(scale(cx), Scale::Fit);

    // A small picture opens the large one.
    let at = small_at(cx, 4);
    press(cx, at);
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("Clear.webp"));
    let at = small_at(cx, 1);
    near(look(cx, "carousel-row", at), {
        let back = view.read_with(cx, |_, cx| theme::palette(cx).editor);
        let part = |shift: u32, color: f32| {
            ((back >> shift & 255) as f32 * 0.4 + color * 0.6).round() as u8
        };
        [part(16, 200.), part(8, 40.), part(0, 40.)]
    });

    // A copy goes elsewhere. The page of a broken file opens it as text.
    let copy = root.join("copy.webp");
    view.update(cx, |app, cx| {
        app.save_image(shots.join("Clear.webp"), copy.clone(), cx);
    });
    let bytes = fs::read(shots.join("Clear.webp")).unwrap();
    wait_for!(|_: &Workbench, _: &App| fs::read(&copy).is_ok_and(|copy| copy == bytes));
    key(cx, "left");
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("broken.png"));
    let viewer = view.read_with(cx, |app, cx| here(app, cx).viewer().unwrap().clone());
    viewer.update(cx, |_, cx| cx.emit(media::viewer::Event::OpenAsText));
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.is_some_and(|doc| doc.path.as_deref() == Some(&shots.join("broken.png")))
    });

    // Several files and folders show only what was chosen, in the same tab.
    browse(cx, &["shots/wide.bmp", "shots/b2.jpg", "many"]);
    wait_for!(|app: &Workbench, cx: &App| page(app).is_some() && here(app, cx).place().1 == 402);
    view.read_with(cx, |app, _| {
        let tabs = app
            .tabs
            .iter()
            .filter(|tab| matches!(tab, Tab::Carousel(_)));
        assert_eq!(tabs.count(), 1);
    });
    browse(cx, &["many"]);
    wait_for!(|app: &Workbench, cx: &App| page(app).is_some() && here(app, cx).place() == (0, 400));
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("000.png"));
    wait_for!(|app: &Workbench, cx: &App| here(app, cx).small()[0] > 10);
    let few = view.read_with(cx, |app, cx| here(app, cx).small()[0]);
    assert!(few < 60, "{few} small pictures are ready");
    // The row follows the picture, and the wheel moves it.
    let first = small_at(cx, 0);
    for _ in 0..30 {
        key(cx, "right");
    }
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("030.png"));
    let area = room(cx);
    let at = small_at(cx, 30);
    assert!(small_at(cx, 0).x < first.x && at.x < area.right() && at.x > area.left());
    let position = point(area.center().x, at.y);
    let turn = |y: f32| {
        PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(y), px(0.))),
            ..Default::default()
        })
    };
    hover(cx, position);
    send(cx, vec![turn(-540.)]);
    assert_eq!(small_at(cx, 30).x, at.x - px(540.));
    send(cx, vec![turn(-100_000.)]);
    let last = small_at(cx, 399);
    assert_eq!(last.x, area.right() - px(24.));
    wait_for!(|app: &Workbench, cx: &App| here(app, cx).has_small(399));
    view.read_with(cx, |app, cx| {
        // Those far away are forgotten.
        assert!(!here(app, cx).has_small(0) && here(app, cx).small()[0] < 60);
    });
    near(look(cx, "carousel-many", last), {
        let back = view.read_with(cx, |_, cx| theme::palette(cx).editor);
        let part = |shift: u32, color: f32| {
            ((back >> shift & 255) as f32 * 0.4 + color * 0.6).round() as u8
        };
        [part(16, 199.), part(8, 80.), part(0, 56.)]
    });
    press(cx, last);
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx).as_deref() == Some("399.png"));

    // Folders without pictures, and those that are gone.
    browse(cx, &["empty"]);
    wait_for!(|app: &Workbench, _: &App| {
        (app.toast.as_ref()).is_some_and(|(_, text)| text == "No images found in this folder.")
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.browse_images(vec![root.join("gone/a.png")], w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let wanted = ("error", "Could not read folder contents.");
        app.toast
            .as_ref()
            .is_some_and(|(level, text)| (level.as_str(), text.as_str()) == wanted)
    });

    // The menu in Explorer, and its setting.
    let offered = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        let shown = view.downgrade().update_here(cx, |app, w, cx| {
            let titles = app.explorer_titles(&path, path.is_dir(), w, cx);
            let at = |title: &str| titles.iter().position(|item| item == title);
            let place = at("Open in Images Preview")?;
            assert_eq!(at(file_commands::REVEAL_TITLE), Some(place - 1));
            Some(())
        });
        shown.unwrap().is_some()
    };
    assert!(offered(cx, "shots") && offered(cx, "shots/b2.jpg") && offered(cx, ""));
    assert!(!offered(cx, "shots/notes.txt"));
    let set = |cx: &mut AsyncApp, value: Value| {
        view.update(cx, |app, cx| {
            let name = "imageCarousel.explorerContextMenu.enabled";
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
    };
    set(cx, json!(false));
    assert!(!offered(cx, "shots") && !offered(cx, "shots/b2.jpg"));
    set(cx, Value::Null);
    assert!(offered(cx, "shots"));

    // The tab is not there again after a restart.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.finish_session(false).unwrap();
            app.session.take();
            let again = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
            let second = cx.new(|cx| Workbench::new(again, w, cx));
            second.update(cx, |app, _| {
                assert!(!app.tabs.is_empty());
                assert!(!app.tabs.iter().any(|tab| matches!(tab, Tab::Carousel(_))));
                app.session.take();
            });
        })
        .unwrap();
    println!(
        "Verified the pictures of a folder one at a time: their order, keys, arrows and small pictures, broken files, a copy, text, the menu and its setting."
    );
}
