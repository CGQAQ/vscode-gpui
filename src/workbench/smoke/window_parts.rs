//! A secondary side bar that takes the whole window, edges for the mouse,
//! locked scrolling and the delay of tooltips.
use super::*;
use crate::workbench::{scroll_lock, secondary::maximized, view::tip_delay};
use gpui::{AsyncApp, Modifiers, ModifiersChangedEvent, MouseMoveEvent, PlatformInput, point};

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("birds-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"birds","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "viewsContainers":{"secondarySidebar":[
            {"id":"birds","title":"Birds","icon":"$(twitter)"}]},
          "views":{"birds":[{"id":"birds.list","name":"Birds"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { window, TreeItem } = require('vscode');
exports.activate = context => context.subscriptions.push(
  window.registerTreeDataProvider('birds.list', {
    getChildren: item => item ? [] : ['robin', 'wren'],
    getTreeItem: name => new TreeItem(name),
  }));
",
    )
    .unwrap();
    let text: String = (1..=300).map(|n| format!("line {n}\n")).collect();
    for name in ["one.txt", "two.txt"] {
        fs::write(root.join(name), &text).unwrap();
    }
    let mut launch = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
    launch.extensions = vec![extension];
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let root = &workspace::canonicalize(root).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&root.join(name), None, w, cx));
            })
            .unwrap();
        draw(cx, "");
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
        draw(cx, "");
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
    };
    let hover = |cx: &mut AsyncApp, x: f32, y: f32| {
        draw(cx, "");
        let event = MouseMoveEvent {
            position: point(px(x), px(y)),
            ..Default::default()
        };
        send(cx, PlatformInput::MouseMove(event));
        draw(cx, "");
    };
    // The side bar, the panel, the secondary side bar, and whether it covers.
    let parts = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let secondary = [app.secondary.visible, app.secondary_maximized()];
            ([app.sidebar_visible, app.bottom_visible], secondary)
        })
    };

    // A folder that is new here opens the bar, but the keyboard stays.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.birds"));
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| app.secondary.visible);
    draw(cx, "window-parts-first");
    assert_eq!(parts(cx), ([true, false], [true, false]));

    // It covers the other parts. Each way back shows them again.
    open(cx, "one.txt");
    run(cx, "panel");
    assert_eq!(parts(cx), ([true, true], [true, false]));
    run(cx, maximized::MAXIMIZE);
    assert_eq!(parts(cx), ([false, false], [true, true]));
    draw(cx, "window-parts-maximized");
    view.read_with(cx, |app, _| assert!(app.editors_covered()));
    run(cx, "close");
    assert_eq!(parts(cx), ([true, true], [true, false]));
    view.read_with(cx, |app, _| assert_eq!(app.tabs.len(), 1));
    run(cx, maximized::TOGGLE);
    assert_eq!(parts(cx), ([false, false], [true, true]));
    open(cx, "two.txt");
    draw(cx, "");
    assert_eq!(parts(cx), ([true, true], [true, false]));
    run(cx, maximized::TOGGLE);
    run(cx, "secondary");
    assert_eq!(parts(cx), ([true, true], [false, false]));
    run(cx, "panel");
    run(cx, maximized::MAXIMIZE);
    assert_eq!(parts(cx), ([false, false], [true, true]));
    run(cx, "sidebar");
    assert_eq!(parts(cx), ([true, false], [true, false]));

    // Without editors it can take their room by itself.
    set(cx, "workbench.secondarySideBar.forceMaximized", json!(true));
    assert_eq!(parts(cx).1, [true, false]);
    run(cx, closing::ALL);
    draw(cx, "");
    assert_eq!(parts(cx), ([false, false], [true, true]));
    open(cx, "one.txt");
    draw(cx, "");
    assert_eq!(parts(cx), ([true, false], [true, false]));
    set(
        cx,
        "workbench.secondarySideBar.forceMaximized",
        json!(false),
    );
    run(cx, "secondary");

    // The edge of the side bar lights up after a while.
    let edge = view.read_with(cx, |app, _| app.activity_width() + app.sidebar_width);
    hover(cx, edge - 2., 300.);
    assert!(!view.read_with(cx, |app, _| app.sashes.lit()));
    wait_for!(|app: &Workbench, _: &App| app.sashes.lit());
    draw(cx, "window-parts-edge");
    hover(cx, 700., 300.);
    assert!(!view.read_with(cx, |app, _| app.sashes.lit()));
    // Twelve pixels are easier to find than four.
    let width = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.sidebar_width);
    let before = width(cx);
    drag(cx, edge - 9., 300., edge + 40., 300.);
    assert_eq!(width(cx), before);
    set(cx, "workbench.sash.size", json!(12));
    set(cx, "workbench.sash.hoverDelay", json!(0));
    hover(cx, edge - 9., 300.);
    assert!(view.read_with(cx, |app, _| app.sashes.lit()));
    draw(cx, "window-parts-wide-edge");
    drag(cx, edge - 9., 300., edge + 40., 300.);
    draw(cx, "");
    assert!(width(cx) > before + 20., "{before} {}", width(cx));

    // Editors that scroll together keep their distance.
    run(cx, "split");
    open(cx, "two.txt");
    let editors = view.read_with(cx, |app, _| {
        [0, 1].map(|group| {
            let ix = app.groups.selected(group).unwrap();
            app.tabs[ix].editor().unwrap().clone()
        })
    });
    let scroll = |cx: &mut AsyncApp, at: usize, y: f64| {
        cx.update(|cx| editors[at].update(cx, |state, cx| state.set_scroll_y_f64(y, cx)));
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let places =
        |cx: &mut AsyncApp| cx.update(|cx| [0, 1].map(|at| editors[at].read(cx).scroll_y_f64()));
    scroll(cx, 1, -200.);
    assert_eq!(places(cx), [0., -200.]);
    run(cx, scroll_lock::TOGGLE);
    scroll(cx, 0, -600.);
    assert_eq!(places(cx), [-600., -800.]);
    scroll(cx, 1, -300.);
    assert_eq!(places(cx), [-100., -300.]);
    draw(cx, "window-parts-locked");
    run(cx, scroll_lock::TOGGLE);
    scroll(cx, 0, 0.);
    assert_eq!(places(cx), [0., -300.]);
    // The other command lasts as long as its keys are down.
    run(cx, scroll_lock::HOLD);
    scroll(cx, 0, -100.);
    assert_eq!(places(cx), [-100., -400.]);
    let modifiers = Modifiers::control();
    let event = ModifiersChangedEvent {
        modifiers,
        capslock: Default::default(),
    };
    send(cx, PlatformInput::ModifiersChanged(event));
    draw(cx, "");
    assert!(!view.read_with(cx, |app, _| app.scroll_lock.on()));
    scroll(cx, 0, 0.);
    assert_eq!(places(cx), [0., -400.]);

    // The names of buttons wait as long as the setting says.
    let usual = if cfg!(target_os = "macos") { 1500 } else { 500 };
    assert_eq!(tip_delay::delay().as_millis(), usual);
    set(cx, "workbench.hover.delay", json!(0));
    assert_eq!(tip_delay::delay().as_millis(), 0);
    hover(cx, 24., 106.);
    draw(cx, "");
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    draw(cx, "window-parts-hint");

    // The next window has the bar as it was, and the rest behind it.
    run(cx, maximized::MAXIMIZE);
    let project = view
        .downgrade()
        .update_in(cx, |app, _, _| {
            app.finish_session(false).unwrap();
            app.session.take();
            app.workspace.project.clone()
        })
        .unwrap();
    let launch = Launch {
        project,
        files: vec![],
        extensions: vec![root.with_file_name("birds-extension")],
        disable_extensions: false,
    };
    let options = gpui::WindowOptions {
        show: cfg!(windows),
        focus: false,
        ..Default::default()
    };
    let (window, again) = cx
        .update(|cx| {
            gpui_kit::open_window(options, cx, move |w, cx| {
                cx.new(|cx| Workbench::new(launch, w, cx))
            })
        })
        .await
        .unwrap();
    let redraw = |cx: &mut AsyncApp| {
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    wait_until!(&again, cx, |app: &Workbench, _: &App| app
        .is_loaded("fixture.birds"));
    redraw(cx);
    wait_until!(&again, cx, |app: &Workbench, _: &App| app
        .secondary_maximized());
    again
        .downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.tabs.len(), 3);
            app.command(&Cmd(maximized::RESTORE), w, cx);
            assert!(app.sidebar_visible && !app.bottom_visible);
            app.finish_session(true).unwrap();
        })
        .unwrap();
    println!(
        "Verified the secondary side bar over the whole window and in new folders, edges that light up and are easy to grab, editors that scroll together, and the delay of tooltips."
    );
}
