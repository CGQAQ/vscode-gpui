//! The welcome page: walkthroughs of Code GPUI and of an extension, what
//! completes their steps, and what is kept.
use super::*;
use crate::{
    workbench::{developer::tool::Kind, walkthroughs},
    workspace::Project,
};
use gpui::AsyncApp;

const TOUR: &str = "fixture.walkthroughs#start";

/// A window without a folder.
pub(super) fn launch() -> Launch {
    Launch::from_args([
        "--extension".into(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("host/test/walkthroughs-fixture")
            .into_os_string(),
    ])
    .unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let show = |cx: &mut AsyncApp, id: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_guide(id, w, cx))
            .unwrap();
        draw(cx, "");
    };
    // The page with the keyboard and its step.
    let page = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| match app.tabs.get(app.active) {
            Some(Tab::Tool(page)) => {
                let step = page.selected.rsplit('#').next().unwrap_or("").to_owned();
                (page.title().to_owned(), step)
            }
            _ => (String::new(), String::new()),
        })
    };
    let done = |app: &Workbench, guide: &str| {
        let guide = app.guides.find(guide).unwrap();
        let steps = guide.steps.iter().filter(|step| app.guides.is_done(step));
        let names = steps.map(|step| step.id.rsplit('#').next().unwrap());
        names.collect::<Vec<_>>().join(" ")
    };
    // Click a link or a button of the page.
    let follow = |cx: &mut AsyncApp, href: &str| {
        view.read_with(cx, |app, _| app.empty_views.links.borrow_mut().clear());
        draw(cx, "");
        let at = view.read_with(cx, |app, _| app.empty_views.links.borrow()[href].center());
        click(cx, f32::from(at.x), f32::from(at.y));
        draw(cx, "");
    };
    let named = |title: &str, step: &str| (title.to_owned(), step.to_owned());

    // An empty window lists what there is, also that of the extension.
    wait_for!(|app: &Workbench, _: &App| app.guides.find(TOUR).is_some());
    draw(cx, "walkthroughs-start");
    run(cx, walkthroughs::OPEN);
    assert_eq!(page(cx), named("Welcome", ""));

    // The first step without a check mark is open. The arrows go on.
    show(cx, "Setup");
    let setup = "Walkthrough: Get Started with Code GPUI";
    assert_eq!(page(cx), named(setup, "theme"));
    draw(cx, "walkthroughs-setup");
    key(cx, "down");
    assert_eq!(page(cx).1, "languages");
    key(cx, "end");
    assert_eq!(page(cx).1, "folder");
    key(cx, "home");
    follow(cx, "command:workbench.action.selectTheme");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.picker, Some(Picker::Themes)));
        assert_eq!(done(app, "Setup"), "theme");
    });
    key(cx, "escape");
    assert_eq!(page(cx), named(setup, "theme"));
    // Escape leaves the walkthrough and then the page.
    key(cx, "escape");
    assert_eq!(page(cx), named("Welcome", ""));
    draw(cx, "walkthroughs-welcome");
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(app.tabs.is_empty()));

    // The steps of an extension with a drawing, a text and pictures.
    show(cx, TOUR);
    assert_eq!(page(cx), named("Walkthrough: Take the Tour", "hello"));
    // Pictures are read in the background.
    draw(cx, "");
    let wait = cx.background_executor().timer(Duration::from_millis(300));
    wait.await;
    draw(cx, "walkthroughs-drawing");
    key(cx, "down");
    draw(cx, "");
    draw(cx, "walkthroughs-text");
    follow(cx, "command:tour.ready");
    wait_for!(|app: &Workbench, _: &App| done(app, TOUR) == "ready");
    view.read_with(cx, |app, _| {
        // This step was not there before.
        assert!(app.guide_steps().contains(&format!("{TOUR}#later")));
    });
    // The arrows also work while a button has the keyboard.
    key(cx, "down");
    assert_eq!(page(cx).1, "speed");
    draw(cx, "");
    let wait = cx.background_executor().timer(Duration::from_millis(300));
    wait.await;
    draw(cx, "walkthroughs-picture");
    view.update(cx, |app, cx| {
        app.write_preference(false, "tour.speed", json!("fast"), cx)
            .unwrap();
        app.apply_settings(cx);
        assert_eq!(done(app, TOUR), "ready speed");
    });
    // A step without a button is done once somebody sees it.
    key(cx, "down");
    view.read_with(cx, |app, _| {
        assert_eq!(done(app, TOUR), "ready speed outside")
    });
    key(cx, "home");
    follow(cx, "command:tour.hello?%5B%22you%22%5D");
    wait_for!(|app: &Workbench, _: &App| done(app, TOUR) == "hello ready speed outside");
    // Take a check mark away again.
    view.update(cx, |app, cx| {
        app.finish_step(&format!("{TOUR}#hello"), false, cx);
        assert_eq!(done(app, TOUR), "ready speed outside");
    });

    // A view of the extension comes to the screen.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.present_view("tour.places", true, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| done(app, TOUR).ends_with(" later"));

    // An extension asks for a step beside. The page that is there shows it.
    execute(cx, "tour.open");
    wait_for!(|app: &Workbench, _: &App| {
        matches!(&app.tabs[app.active], Tab::Tool(page) if page.selected.ends_with("#speed"))
    });
    view.read_with(cx, |app, _| assert_eq!(app.groups.grid_len(), 1));

    // The next unfinished one, and finishing all steps at once.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.next_guide().is_some());
            app.finish_guide(w, cx);
            assert_eq!(done(app, TOUR), "hello ready speed outside later");
        })
        .unwrap();
    assert_eq!(page(cx), named("Welcome", ""));

    // The list of all walkthroughs.
    run(cx, walkthroughs::LIST);
    draw(cx, "walkthroughs-list");
    for letter in ["l", "e", "a", "r", "n"] {
        key(cx, letter);
    }
    key(cx, "enter");
    assert_eq!(page(cx).0, "Walkthrough: Learn the Fundamentals");
    draw(cx, "walkthroughs-beginner");
    run(cx, walkthroughs::ACCESS);
    let access = "Walkthrough: Get Started with Accessibility Features";
    assert_eq!(page(cx), named(access, "help"));
    draw(cx, "walkthroughs-access");

    // Opening a folder from a walkthrough goes on with it there, once.
    let folder = Project::single(env!("CARGO_MANIFEST_DIR").into());
    let old = view.update(cx, |app, cx| {
        app.keep_guide(&folder, cx);
        std::mem::replace(&mut app.workspace.project, folder)
    });
    for _ in 0..2 {
        key(cx, "escape");
    }
    for title in [access, ""] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.tabs.is_empty());
                app.open_startup_editor(w, cx);
            })
            .unwrap();
        assert_eq!(page(cx).0, title);
        if !title.is_empty() {
            key(cx, "escape");
            key(cx, "escape");
        }
    }
    view.update(cx, |app, _| app.workspace.project = old);

    // The profile keeps the check marks, and one command takes them away.
    let kept = || walkthroughs::Guides::default();
    let theme =
        |guides: &walkthroughs::Guides| guides.is_done(&guides.find("Setup").unwrap().steps[0]);
    assert!(theme(&kept()));
    run(cx, walkthroughs::RESET);
    assert!(!theme(&kept()));
    view.read_with(cx, |app, _| assert!(!theme(&app.guides)));

    // After somebody installed an extension, its walkthrough opens.
    for _ in 0..2 {
        key(cx, "escape");
    }
    view.read_with(cx, |app, _| assert!(app.tabs.is_empty()));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.write_preference(false, walkthroughs::ON_INSTALL, json!(false), cx)
                .unwrap();
            app.guide_installed("fixture.walkthroughs", cx);
            app.open_installed_guide(w, cx);
            assert!(app.tabs.is_empty());
            app.write_preference(false, walkthroughs::ON_INSTALL, json!(true), cx)
                .unwrap();
            app.guide_installed("fixture.walkthroughs", cx);
            app.open_installed_guide(w, cx);
        })
        .unwrap();
    draw(cx, "");
    assert_eq!(page(cx).0, "Walkthrough: Take the Tour");

    // A new page opens beside a file, and the file keeps the keyboard.
    for _ in 0..2 {
        key(cx, "escape");
    }
    run(cx, "new");
    execute(cx, "tour.open");
    wait_for!(|app: &Workbench, _: &App| app.tool_page(Kind::Welcome).is_some());
    let editing = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.groups.grid_len(), 2);
            let editor = app.tabs[app.active].editor().unwrap();
            editor.focus_handle(cx).is_focused(w)
        })
        .unwrap();
    assert!(editing);
    // Little room puts pictures and lists below each other.
    draw(cx, "walkthroughs-beside");
    run(cx, walkthroughs::OPEN);
    draw(cx, "walkthroughs-narrow");
    println!(
        "Verified the welcome page: walkthroughs of the app and of an extension, their steps, pictures and texts, what completes them, and what is kept."
    );
}
