//! The scroll bars of lists: when they show, and what a click in them does.
use super::*;
use gpui::{
    AsyncApp, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};
use list_commands::List;

const FILES: usize = 150;
const BY_PAGE: &str = "workbench.list.scrollByPage";
const WIDE: &str = "workbench.list.horizontalScrolling";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("list-bars");
    fs::create_dir_all(&base).unwrap();
    let long = "a-name-that-is-longer-than-the-side-bar-is-wide-".repeat(3);
    for ix in 0..FILES {
        let name = if ix == 1 { &long } else { "file" };
        fs::write(base.join(format!("{ix:03}-{name}.txt")), "").unwrap();
    }
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        files: vec![],
        extensions: vec![],
    }
}

type Scroll = fn(&Workbench) -> Option<&UniformListScrollHandle>;

fn files(app: &Workbench) -> Option<&UniformListScrollHandle> {
    app.scroll_of(List::Files)
}

fn settings(app: &Workbench) -> Option<&UniformListScrollHandle> {
    app.tabs.iter().find_map(|tab| match tab {
        Tab::Settings(page) => Some(&page.scroll),
        _ => None,
    })
}

/// Where a list is on the screen, how far it is, and how far it can be.
fn state(app: &Workbench, scroll: Scroll) -> (Bounds<Pixels>, Point<Pixels>, Point<Pixels>) {
    let Some(scroll) = scroll(app) else {
        return Default::default();
    };
    let state = scroll.0.borrow();
    let base = &state.base_handle;
    let contents = state.last_item_size.map(|size| size.contents);
    let most = contents.unwrap_or_default() - base.bounds().size;
    let offset = base.offset();
    (
        base.bounds(),
        point(-offset.x, -offset.y),
        point(most.width, most.height),
    )
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($test:expr) => {{
            wait_until!(view, cx, $test);
            draw(cx, "");
        }};
    }
    let set = |cx: &mut AsyncApp, name: &'static str, value: bool| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, json!(value), cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let go = |cx: &mut AsyncApp, position, pressed_button| {
        let event = MouseMoveEvent {
            position,
            pressed_button,
            modifiers: Modifiers::none(),
        };
        send(cx, PlatformInput::MouseMove(event));
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, position| {
        go(cx, position, None);
        let event = MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let release = |cx: &mut AsyncApp, position| {
        let event = MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseUp(event));
        draw(cx, "");
    };
    let click = |cx: &mut AsyncApp, position| {
        press(cx, position);
        release(cx, position);
    };
    let now = |cx: &mut AsyncApp, scroll| view.read_with(cx, |app, _| state(app, scroll));
    let top = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let scroll = files(app).unwrap();
            (scroll.0.borrow().base_handle).set_offset(Default::default());
        });
        draw(cx, "");
    };
    // A place in the bar at the right, as a part of its height.
    let beside = |area: Bounds<Pixels>, part: f32| {
        point(area.right() - px(4.), area.top() + area.size.height * part)
    };
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(1.5);

    wait_for!(|app: &Workbench, _: &App| app.workspace.rows().len() >= FILES);
    wait_for!(|app: &Workbench, _: &App| state(app, files).2.y > px(100.));
    let (area, at, most) = now(cx, files);
    assert_eq!(at.y, px(0.));
    let chosen = |app: &Workbench| app.explorer.selection.cursor.clone();
    let before = view.read_with(cx, |app, _| chosen(app));

    // It shows with the mouse over the list, and goes with it.
    go(cx, area.center(), None);
    draw(cx, "list-bars");
    // A click goes to its place, and the slider follows the mouse.
    click(cx, beside(area, 0.5));
    let (_, at, _) = now(cx, files);
    assert!((at.y / most.y - 0.5).abs() < 0.1, "{at:?} of {most:?}");
    press(cx, beside(area, 0.5));
    go(cx, beside(area, 0.75), Some(MouseButton::Left));
    let (_, further, _) = now(cx, files);
    assert!(further.y > at.y);
    release(cx, beside(area, 0.75));
    top(cx);

    // Or it goes a page on.
    set(cx, BY_PAGE, true);
    let page = area.size.height;
    click(cx, beside(area, 0.9));
    assert!(near(now(cx, files).1.y, page));
    click(cx, beside(area, 0.9));
    assert!(near(now(cx, files).1.y, page * 2.));
    draw(cx, "list-bars-page");
    click(cx, beside(area, 0.01));
    assert!(near(now(cx, files).1.y, page));
    click(cx, beside(area, 0.01));
    assert!(near(now(cx, files).1.y, px(0.)));
    // The slider itself still follows the mouse.
    press(cx, beside(area, 0.02));
    assert!(near(now(cx, files).1.y, px(0.)));
    go(cx, beside(area, 0.4), Some(MouseButton::Left));
    assert!(now(cx, files).1.y > page);
    release(cx, beside(area, 0.4));
    top(cx);
    // No row noticed any of that.
    assert_eq!(view.read_with(cx, |app, _| chosen(app)), before);

    // Long rows have a bar below.
    set(cx, WIDE, true);
    draw(cx, "");
    let (area, _, most) = now(cx, files);
    assert!(most.x > px(100.), "{most:?}");
    let below = |part: f32| {
        point(
            area.left() + (area.size.width - px(10.)) * part,
            area.bottom() - px(4.),
        )
    };
    click(cx, below(0.95));
    assert!(near(now(cx, files).1.x, area.size.width.min(most.x)));
    draw(cx, "list-bars-wide");
    click(cx, below(0.02));
    assert!(near(now(cx, files).1.x, px(0.)));
    assert_eq!(view.read_with(cx, |app, _| chosen(app)), before);

    // The other lists have the same bars.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("settings"), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| state(app, settings).2.y > px(100.));
    let (area, ..) = now(cx, settings);
    click(cx, beside(area, 0.9));
    assert!(near(now(cx, settings).1.y, area.size.height));
    draw(cx, "list-bars-settings");

    println!(
        "Verified the scroll bars of lists: under the mouse, by page or to the place of a click, with the slider in the hand and for long rows."
    );
}
