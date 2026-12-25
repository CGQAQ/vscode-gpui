//! Pictures in tabs: their formats, zoom, scrolling, transparent parts, the
//! clipboard, changed files, drawings as text, and editors of extensions.
use super::*;
use crate::workbench::{
    clipboard,
    media::{self, viewer::Viewer, zoom::Scale},
};
use gpui::{
    AsyncApp, ClipboardEntry, Modifiers, MouseMoveEvent, PlatformInput, Point, ScrollDelta,
    ScrollEvent, point,
};
use image::{ImageFormat, Rgba, RgbaImage, codecs::gif};

const SHAPE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80">
<circle cx="60" cy="40" r="30" fill="#2060ff"/></svg>
"##;

fn colors(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        Rgba([
            (x * 255 / width) as u8,
            (y * 255 / height) as u8,
            if (x / 20 + y / 20) % 2 == 0 { 60 } else { 200 },
            255,
        ])
    })
}

/// Every pixel has its own shade.
fn small() -> RgbaImage {
    RgbaImage::from_fn(8, 8, |x, y| Rgba([x as u8 * 30, y as u8 * 30, 128, 255]))
}

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("images-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"pictures","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"customEditors":[{"viewType":"pictures.view","displayName":"Picture View",
        "selector":[{"filenamePattern":"*.own.png"}],"priority":"default"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { window } = require('vscode');
exports.activate = context => context.subscriptions.push(
  window.registerCustomEditorProvider('pictures.view', {
    openCustomDocument: uri => ({ uri, dispose() {} }),
    resolveCustomEditor(document, panel) { panel.webview.html = '<p>Picture</p>'; },
  }));
",
    )
    .unwrap();
    let mut clear = RgbaImage::new(64, 64);
    for (x, y, pixel) in clear.enumerate_pixels_mut() {
        if x >= 32 && y >= 32 {
            *pixel = Rgba([220, 40, 40, 255]);
        }
    }
    for (name, picture) in [
        ("wide.png", colors(400, 240)),
        ("small.png", small()),
        ("mine.own.png", small()),
        ("clear.png", clear),
        ("large.bmp", colors(3000, 1800)),
        ("icon.ico", colors(48, 48)),
        ("modern.webp", colors(90, 60)),
    ] {
        picture.save(root.join(name)).unwrap();
    }
    let photo = image::DynamicImage::ImageRgba8(colors(160, 120)).into_rgb8();
    photo.save(root.join("photo.jpg")).unwrap();
    let mut moving = gif::GifEncoder::new(fs::File::create(root.join("moving.gif")).unwrap());
    moving.set_repeat(gif::Repeat::Infinite).unwrap();
    for shade in [[250, 0, 0, 255], [0, 250, 0, 255]] {
        let picture = RgbaImage::from_pixel(60, 40, Rgba(shade));
        let time = image::Delay::from_numer_denom_ms(120, 1);
        moving
            .encode_frame(image::Frame::from_parts(picture, 0, 0, time))
            .unwrap();
    }
    fs::write(root.join("shape.svg"), SHAPE).unwrap();
    fs::write(root.join("broken.png"), "This is no picture.\n").unwrap();
    let mut launch = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
    launch.extensions = vec![extension];
    launch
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
            wait_until!(view, cx, $condition)
        };
    }
    let root = &workspace::canonicalize(root).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        draw(cx, "");
        path
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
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
    let turn = |cx: &mut AsyncApp, position: Point<gpui::Pixels>, y: f32, control| {
        let modifiers = Modifiers {
            control,
            ..Default::default()
        };
        let events = vec![
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers,
            }),
            PlatformInput::Scroll(ScrollEvent {
                position,
                delta: ScrollDelta::Lines(point(0., y)),
                modifiers,
                ..Default::default()
            }),
        ];
        send(cx, events);
    };
    // The page of the active picture.
    fn active<'a>(app: &'a Workbench, cx: &'a App) -> Option<&'a Viewer> {
        app.active_viewer(cx).map(|viewer| viewer.read(cx))
    }
    let title = |app: &Workbench| app.tabs.get(app.active).map(|tab| tab.title().to_owned());
    let place =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| active(app, cx).unwrap().place().unwrap());
    let scale = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| active(app, cx).unwrap().scale());
    let factor = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, _| w.scale_factor())
            .unwrap()
    };
    // The colors on the screen, at places inside the picture.
    let look = |cx: &mut AsyncApp, name: &str, points: &[(f32, f32)]| {
        draw(cx, name);
        let (at, factor) = (place(cx).origin, factor(cx));
        let shot = image::open(format!("target/smoke/{name}.png"))
            .unwrap()
            .into_rgb8();
        let color = |&(x, y): &(f32, f32)| {
            let [x, y] = [at.x + px(x), at.y + px(y)].map(|v| (f32::from(v) * factor) as u32);
            shot.get_pixel(x, y).0
        };
        points.iter().map(color).collect::<Vec<_>>()
    };
    let near = |color: [u8; 3], wanted: [u8; 3]| {
        let far = (0..3).any(|i| color[i].abs_diff(wanted[i]) > 6);
        assert!(!far, "{color:?} instead of {wanted:?}");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.pictures"));

    // Every format opens as a picture, whole and in the middle.
    for (name, size) in [
        ("photo.jpg", (160, 120)),
        ("icon.ico", (48, 48)),
        ("modern.webp", (90, 60)),
        ("large.bmp", (3000, 1800)),
        ("wide.png", (400, 240)),
    ] {
        open(cx, name);
        wait_for!(|app: &Workbench, cx: &App| {
            title(app).as_deref() == Some(name)
                && active(app, cx).is_some_and(|page| page.size() == Some(size))
        });
    }
    draw(cx, "");
    let middle = place(cx).center();
    assert_eq!(f32::from(place(cx).size.width), 400.);
    let seen = look(
        cx,
        "images-whole",
        &[(10.5, 10.5), (30.5, 10.5), (210.5, 230.5)],
    );
    near(seen[0], [6, 10, 60]);
    near(seen[1], [19, 10, 200]);
    near(seen[2], [133, 244, 200]);
    let labels = view.read_with(cx, |app, cx| {
        let page = active(app, cx).unwrap();
        (page.scale().label(), page.size(), page.bytes())
    });
    let bytes = fs::metadata(root.join("wide.png")).unwrap().len();
    assert_eq!(
        labels,
        ("Whole Image".into(), Some((400, 240)), Some(bytes))
    );

    // Steps, the wheel and clicks change the size around the middle.
    run(cx, media::ZOOM_IN);
    assert_eq!(scale(cx), Scale::Times(1.5));
    assert_eq!(place(cx).center(), middle);
    run(cx, media::ZOOM_OUT);
    assert_eq!(scale(cx), Scale::Times(1.));
    turn(cx, middle, 1., true);
    assert_eq!(scale(cx).label(), "108%");
    turn(cx, middle, -1., true);
    assert_eq!(scale(cx).label(), "99%");
    let [x, y] = [middle.x, middle.y].map(f32::from);
    let none = Modifiers::default();
    let smaller = Modifiers {
        control: cfg!(not(target_os = "macos")),
        alt: cfg!(target_os = "macos"),
        ..none
    };
    click(cx, x, y, 1, none);
    draw(cx, "");
    assert_eq!(scale(cx), Scale::Times(1.));
    click(cx, x, y, 1, smaller);
    assert_eq!(scale(cx), Scale::Times(0.9));
    view.downgrade()
        .update_in(cx, |app, w, cx| w.focus(&app.explorer.focus, cx))
        .unwrap();
    draw(cx, "");
    // The first click only takes the keyboard.
    click(cx, x, y, 1, none);
    draw(cx, "");
    assert_eq!(scale(cx), Scale::Times(0.9));
    click(cx, x, y, 1, none);
    assert_eq!(scale(cx), Scale::Times(1.));

    // The status bar has a list of sizes. Large pictures scroll.
    run(cx, media::ZOOM_LEVEL);
    let choices = view.read_with(cx, |app, _| {
        assert!(matches!(app.picker, Some(Picker::Zoom(_))));
        assert_eq!(app.selected, 3);
        app.choices.len()
    });
    assert_eq!(choices, 7);
    draw(cx, "images-sizes");
    for letter in ["1", "0", "0", "0"] {
        key(cx, letter);
    }
    key(cx, "enter");
    draw(cx, "");
    draw(cx, "");
    assert_eq!(scale(cx), Scale::Times(10.));
    assert_eq!(place(cx).center(), middle);
    let top = place(cx).top();
    key(cx, "down");
    draw(cx, "");
    assert_eq!(f32::from(top - place(cx).top()), 40.);
    turn(cx, middle, 1., false);
    assert!(place(cx).top() > top - px(40.));
    key(cx, "home");
    draw(cx, "images-large");
    let view_top = view.read_with(cx, |app, cx| {
        assert_eq!(active(app, cx).unwrap().hold.view().y, 0.);
        active(app, cx).unwrap().place().unwrap().top()
    });
    key(cx, "end");
    draw(cx, "");
    let end = place(cx);
    assert!(end.bottom() < px(1000.) && end.top() < view_top);

    // Single pixels have sharp edges.
    open(cx, "small.png");
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.size() == Some((8, 8)))
    });
    draw(cx, "");
    let viewer = view.read_with(cx, |app, cx| app.active_viewer(cx).unwrap().clone());
    viewer.update(cx, |viewer, cx| viewer.choose(Scale::Times(20.), cx));
    let seen = look(
        cx,
        "images-pixels",
        &[(61., 1.), (79., 19.), (81., 21.), (159., 159.)],
    );
    near(seen[0], [90, 0, 128]);
    near(seen[1], [90, 0, 128]);
    near(seen[2], [120, 30, 128]);
    near(seen[3], [210, 210, 128]);

    // Squares show where a picture is transparent.
    open(cx, "clear.png");
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.size() == Some((64, 64)))
    });
    let seen = look(
        cx,
        "images-clear",
        &[(4., 4.), (12., 4.), (4., 12.), (12., 12.), (48., 48.)],
    );
    assert!(seen[0] == seen[3] && seen[1] == seen[2] && seen[0] != seen[1]);
    near(seen[4], [220, 40, 40]);

    // Copies are PNG files, the way the picture is at 100%.
    key(cx, "cmd-c");
    let copied = |cx: &mut AsyncApp| {
        let item = cx.update(|cx| clipboard::get(cx));
        item.and_then(|item| match item.entries().first() {
            Some(ClipboardEntry::Image(image)) => {
                assert_eq!(image::guess_format(&image.bytes).unwrap(), ImageFormat::Png);
                let picture = image::load_from_memory(&image.bytes).unwrap();
                Some((picture.width(), picture.height()))
            }
            _ => None,
        })
    };
    wait_for!(|_: &Workbench, cx: &App| clipboard::get(cx).is_some());
    assert_eq!(copied(cx), Some((64, 64)));

    // Moving pictures move.
    open(cx, "moving.gif");
    let first = |app: &Workbench, cx: &App| {
        let shown = active(app, cx)?.shown()?;
        Some(shown.maps[0].get_pixel(0, 0).0)
    };
    for color in [[250, 0, 0, 255], [0, 250, 0, 255], [250, 0, 0, 255]] {
        for _ in 0..200 {
            draw(cx, "");
            if view.read_with(cx, |app, cx| first(app, cx)) == Some(color) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        view.read_with(cx, |app, cx| assert_eq!(first(app, cx), Some(color)));
    }

    // A changed file is read again. One that is gone leaves the picture.
    let wide = open(cx, "wide.png");
    assert_eq!(scale(cx), Scale::Times(10.));
    colors(500, 300).save(&wide).unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.size() == Some((500, 300)))
    });
    fs::rename(&wide, root.join("aside.png")).unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(900))
        .await;
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        let page = active(app, cx).unwrap();
        assert_eq!((page.size(), page.trouble()), (Some((500, 300)), None));
        assert_eq!(page.scale(), Scale::Times(10.));
    });
    fs::write(&wide, "nothing").unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.trouble().is_some())
    });
    fs::rename(root.join("aside.png"), &wide).unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.trouble().is_none())
    });

    // Broken files say so, and open as text.
    open(cx, "broken.png");
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.trouble().is_some())
    });
    draw(cx, "images-broken");
    let count = view.read_with(cx, |app, _| app.tabs.len());
    viewer_event(view, cx);
    let text = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.map(|doc| (doc.title.clone(), doc.text.to_string()))
    };
    let broken = ("broken.png".to_owned(), "This is no picture.\n".to_owned());
    wait_for!(|app: &Workbench, _: &App| text(app).as_ref() == Some(&broken));
    view.read_with(cx, |app, _| assert_eq!(app.tabs.len(), count));

    let listed = |app: &Workbench, id, cx: &App| app.palette_title(id, "", cx).is_some();

    // Drawings switch between the picture and its text, in one tab.
    let shape = open(cx, "shape.svg");
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.shown().is_some())
    });
    let seen = look(cx, "images-drawing", &[(60., 40.), (60., 15.), (2., 2.)]);
    near(seen[0], [0x20, 0x60, 0xff]);
    near(seen[1], [0x20, 0x60, 0xff]);
    assert!(seen[2][2] < 0x40 || seen[2][2] > 0xe0);
    let count = view.read_with(cx, |app, _| app.tabs.len());
    run(cx, media::AS_TEXT);
    let source = ("shape.svg".to_owned(), SHAPE.to_owned());
    wait_for!(|app: &Workbench, _: &App| text(app).as_ref() == Some(&source));
    draw(cx, "images-source");
    view.read_with(cx, |app, cx| {
        assert_eq!((app.tabs.len(), app.image_index(&shape)), (count, None));
        assert!(listed(app, media::AS_PREVIEW, cx));
        assert!(!listed(app, media::AS_TEXT, cx) && !listed(app, media::ZOOM_IN, cx));
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            let green = SHAPE.replace("#2060ff", "#20c040");
            editor.update(cx, |state, cx| state.replace_all(green, w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
    run(cx, media::AS_PREVIEW);
    view.read_with(cx, |app, cx| {
        assert!(app.tabs[app.active].dirty() && app.active_viewer(cx).is_none());
    });
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    run(cx, media::AS_PREVIEW);
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.shown().is_some())
    });
    near(
        look(cx, "images-saved", &[(60., 40.)])[0],
        [0x20, 0xc0, 0x40],
    );
    view.read_with(cx, |app, cx| {
        assert_eq!((app.tabs.len(), app.index(&shape)), (count, None));
        assert!(listed(app, media::AS_TEXT, cx) && listed(app, media::ZOOM_IN, cx));
    });

    // Another group shows the same picture with its own size.
    run(cx, media::ZOOM_IN);
    run(cx, "split");
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 2);
    assert_eq!(scale(cx), Scale::Times(1.5));
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.shown().is_some())
    });
    draw(cx, "");
    run(cx, media::ZOOM_IN);
    draw(cx, "images-split");
    let sizes = view.read_with(cx, |app, cx| {
        let pages = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Image(page) if page.path == shape => match &page.shown {
                media::Shown::Picture(viewer, _) => Some(viewer.read(cx).scale()),
                media::Shown::Player(_) => None,
            },
            _ => None,
        });
        pages.collect::<Vec<_>>()
    });
    assert_eq!(sizes, [Scale::Times(1.5), Scale::Times(2.)]);

    // A closed picture comes back with its size.
    run(cx, "close");
    run(cx, "close");
    view.read_with(cx, |app, _| assert!(app.image_index(&shape).is_none()));
    run(cx, "reopenClosed");
    view.read_with(cx, |app, _| assert!(app.image_index(&shape).is_some()));
    assert_eq!(scale(cx), Scale::Times(1.5));
    run(cx, "close");

    // The settings can name another editor.
    set(
        cx,
        "workbench.editorAssociations",
        json!({"*.svg": "default", "*.txt": media::IMAGE}),
    );
    open(cx, "shape.svg");
    wait_for!(|app: &Workbench, _: &App| text(app).is_some_and(|(name, _)| name == "shape.svg"));
    run(cx, "close");
    set(cx, "workbench.editorAssociations", Value::Null);

    // The editor of an extension comes first, and the user can choose.
    let count = view.read_with(cx, |app, _| app.tabs.len());
    let mine = open(cx, "mine.own.png");
    let custom = |app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Custom(editor)) if editor.path == mine);
    wait_for!(custom);
    view.read_with(cx, |app, _| assert_eq!(app.tabs.len(), count + 1));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.choose_editor(w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "images-editors");
    for letter in ["i", "m", "a", "g", "e"] {
        key(cx, letter);
    }
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        active(app, cx).is_some_and(|page| page.size() == Some((8, 8)))
    });
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), count + 1);
        assert_eq!(title(app).as_deref(), Some("mine.own.png"));
    });

    // Clicks in Explorer use one tab for all pictures.
    for name in ["photo.jpg", "icon.ico", "photo.jpg"] {
        run(cx, "close");
        let path = root.join(name);
        if let Some(ix) = view.read_with(cx, |app, _| app.image_index(&path)) {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.remove(ix, w, cx))
                .unwrap();
        }
    }
    let count = view.read_with(cx, |app, _| app.tabs.len());
    for name in ["photo.jpg", "icon.ico"] {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.preview_file(&path, None, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.image_index(&path).is_some());
        view.read_with(cx, |app, _| {
            assert_eq!(app.tabs.len(), count + 1);
            assert!(app.groups.is_preview(app.image_index(&path).unwrap()));
        });
    }

    // A window that opens again shows the picture as it was.
    let other = root.with_file_name("images-again");
    fs::create_dir(&other).unwrap();
    small().save(other.join("again.png")).unwrap();
    let other = workspace::canonicalize(&other).unwrap();
    let again = || Launch::from_args([other.as_os_str().to_owned()]).unwrap();
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            let first = cx.new(|cx| Workbench::new(again(), w, cx));
            first.update(cx, |app, cx| {
                let view = media::zoom::View {
                    scale: Scale::Times(20.),
                    x: 7.,
                    y: 9.,
                };
                let ix = app.add_media(other.join("again.png"), Default::default(), view, w, cx);
                app.activate(ix, w, cx);
                app.finish_session(false).unwrap();
                app.session.take();
            });
            drop(first);
            let second = cx.new(|cx| Workbench::new(again(), w, cx));
            second.update(cx, |app, _| {
                let Some(Tab::Image(page)) = app.tabs.get(app.active) else {
                    panic!("no picture");
                };
                assert_eq!(page.title, "again.png");
                assert_eq!((page.view().scale, page.view().x), (Scale::Times(20.), 7.));
                app.session.take();
            });
        })
        .unwrap();
    println!(
        "Verified pictures of each format, their zoom, scrolling, squares, copies and changes on disk, drawings as text, and other editors for them."
    );
}

/// Use the link on the page of a broken picture.
fn viewer_event(view: &Entity<Workbench>, cx: &mut AsyncApp) {
    let viewer = view.read_with(cx, |app, cx| app.active_viewer(cx).unwrap().clone());
    viewer.update(cx, |_, cx| cx.emit(media::viewer::Event::OpenAsText));
}
