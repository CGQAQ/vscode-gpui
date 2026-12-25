//! Report Issue in its short form, with screenshots of the window, and the
//! repositories that a report can go to, and the window of a report. No
//! browser opens here.
use super::{editor_windows_probe::picture, *};
use crate::workbench::{
    developer::report::{self, Class, Picture},
    notices::model::Owner,
};
use gpui::AsyncApp;

const PLACES: &str = "issueReporter.additionalRepositories";
const LAYOUT: &str = "issueReporter.wizard.layout";
const PLACE: &str = "issueReporter.wizard.openLocation";
/// Only here a picture can be taken for sure. A window on a Mac may be out of
/// reach for a check.
const PICTURES: bool = cfg!(windows);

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
    fn form(app: &Workbench) -> &report::Form {
        app.developer.report.as_ref().unwrap()
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let count = |cx: &mut AsyncApp| view.read_with(cx, |app, _| form(app).pictures.list.len());
    let has = |count: usize| {
        move |app: &Workbench, _: &App| {
            let report = app.developer.report.as_ref();
            report.is_some_and(|form| form.pictures.list.len() == count && !form.pictures.busy())
        }
    };
    let said = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let list = &app.notices.list;
            let notice = list.owned(Owner::Report).and_then(|id| list.get(id));
            notice.map(|notice| notice.text.raw.clone())
        })
    };
    let open_page = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_report_page(w, cx))
            .unwrap();
        draw(cx, "");
        view.read_with(cx, |app, _| form(app).opened.clone())
    };

    cx.update(answers::install);
    set(cx, PLACE, json!("editor"));
    set(cx, LAYOUT, json!("simple"));
    set(cx, PLACES, json!(["octo/private", "Octo/Private"]));
    let before = view.read_with(cx, |app, _| app.active);
    run(cx, report::OPEN);
    wait_for!(|app: &Workbench, _: &App| app.report_open());
    if PICTURES {
        // The window as it was, with all its dots.
        assert_eq!(count(cx), 1);
        let picture = view.read_with(cx, |app, _| form(app).pictures.list[0].clone());
        assert_eq!(picture.name(), "Screenshot 1");
        let dots = image::load_from_memory(picture.image.bytes()).unwrap();
        let dots = dots.into_rgba8();
        let size = view
            .downgrade()
            .update_in(cx, |_, w, _| {
                w.viewport_size().to_device_pixels(w.scale_factor())
            })
            .unwrap();
        assert_eq!(dots.width(), u32::from(size.width));
        assert_eq!(dots.height(), u32::from(size.height));
        let colors: std::collections::HashSet<_> = dots.pixels().map(|dot| dot.0).collect();
        assert!(colors.len() > 50, "The picture is empty: {}", colors.len());
        fs::create_dir_all("target/smoke").unwrap();
        fs::write("target/smoke/window-picture.png", picture.image.bytes()).unwrap();
    }
    draw(cx, "report-simple-empty");
    assert_eq!(open_page(cx), None, "The description is missing");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let words = form(app).words.clone();
            let text = "The lines of the list are red. I opened it twice.";
            words.update(cx, |input, cx| input.set_value(text, w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| form(app).text(cx).contains("VS Code API version: 1."));
    draw(cx, "report-simple");
    view.read_with(cx, |app, cx| {
        assert_eq!(form(app).heading(cx), "The lines of the list are red");
        assert_eq!(form(app).facts(), Some(true));
        assert!(form(app).text(cx).contains("System Info"));
        assert!(!form(app).text(cx).contains("<summary>Log</summary>"));
    });
    // The facts are one choice, and the log is no part of it.
    for on in [false, true] {
        view.update(cx, |app, cx| {
            app.toggle_report_facts(cx);
            let text = form(app).text(cx);
            assert_eq!(form(app).facts(), Some(on));
            assert_eq!(text.contains("<details>"), on);
            assert!(!text.contains("<summary>Log</summary>"));
        });
    }
    view.update(cx, |app, cx| app.toggle_report_facts(cx));
    let address = open_page(cx).unwrap();
    assert!(
        address.starts_with(
            "https://github.com/CGQAQ/vscode-gpui/issues/new?title=The+lines+of+the+list+are+red&"
        ),
        "{address}"
    );
    if PICTURES {
        assert!(said(cx).unwrap().contains("are not on the page yet"));
        // The key takes a picture of another tab while the report is open.
        view.downgrade()
            .update_in(cx, |app, w, cx| app.activate(before, w, cx))
            .unwrap();
        draw(cx, "");
        key(cx, "cmd-shift-s");
        wait_for!(has(2));
        assert_eq!(
            said(cx).unwrap(),
            "The screenshot is in the report about Code GPUI. It has 2 now."
        );
        for more in 3..=5 {
            run(cx, report::TAKE);
            wait_for!(has(more));
        }
        run(cx, report::TAKE);
        let toast = view.read_with(cx, |app, _| app.toast.clone()).unwrap().1;
        assert!(toast.contains("room for 5 screenshots"), "{toast}");
        view.update(cx, |app, cx| {
            app.remove_report_picture(4, cx);
            app.copy_report_picture(5, cx);
        });
        let names = view.read_with(cx, |app, _| {
            let list = form(app).pictures.list.iter();
            list.map(Picture::name).collect::<Vec<_>>()
        });
        assert_eq!(names.last().unwrap(), "Screenshot 5");
        assert_eq!(names.len(), 4);
        let copied = cx.update(|cx| clipboard::get(cx)).unwrap();
        assert!(
            (copied.entries().iter()).any(|entry| matches!(entry, gpui::ClipboardEntry::Image(_)))
        );
    }

    // A report that has begun keeps its form. The next one is another.
    set(cx, LAYOUT, json!("detailed"));
    run(cx, report::OPEN);
    view.read_with(cx, |app, _| assert!(form(app).simple));
    // The pictures are read in the background.
    draw(cx, "");
    cx.background_executor().timer(Duration::from_secs(1)).await;
    draw(cx, "report-pictures");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.clear_report(w, cx))
        .unwrap();
    view.read_with(cx, |app, _| {
        assert!(!form(app).simple && form(app).class == Class::Bug);
        assert!(form(app).pictures.list.is_empty());
        assert!(app.notices.list.owned(Owner::Report).is_none());
    });
    draw(cx, "report-detailed");

    // Reports about the app can go to another repository.
    let choose = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.pick_report_target(w, cx))
            .unwrap();
        draw(cx, "report-targets");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.query
                    .update(cx, |input, cx| input.replace_all(query, w, cx));
            })
            .unwrap();
        draw(cx, "");
        key(cx, "enter");
        draw(cx, "");
        view.read_with(cx, |app, _| form(app).address().unwrap())
    };
    let own = "https://github.com/CGQAQ/vscode-gpui/issues/new";
    let other = "https://github.com/octo/private/issues/new";
    assert_eq!(choose(cx, "octo"), other);
    assert_eq!(choose(cx, "Code GPUI"), own);
    assert_eq!(choose(cx, "octo"), other);
    draw(cx, "report-repository");
    // A wrong name drops the list, and says so.
    set(
        cx,
        PLACES,
        json!(["octo/private", "https://github.com/a/b"]),
    );
    run(cx, report::OPEN);
    let (level, text) = view.read_with(cx, |app, _| app.toast.clone()).unwrap();
    assert_eq!(level, "warn");
    assert!(text.starts_with("The issueReporter.additionalRepositories setting must be"));
    view.read_with(cx, |app, _| {
        assert_eq!(form(app).address().as_deref(), Some(own));
    });
    assert!(view.read_with(cx, |app, _| app.auxiliary_windows().is_empty()));
    run(cx, "close");
    assert!(!view.read_with(cx, |app, _| app.report_open()));

    // A new report has a window of its own.
    set(cx, PLACE, json!("window"));
    let tabs = view.read_with(cx, |app, _| app.tabs.len());
    let (main, area) = view
        .downgrade()
        .update_in(cx, |_, w, _| {
            (
                w.viewport_size().to_device_pixels(w.scale_factor()),
                w.bounds(),
            )
        })
        .unwrap();
    run(cx, report::OPEN);
    wait_for!(|app: &Workbench, _: &App| {
        (app.auxiliary_windows().first()).is_some_and(|found| found.window.is_some())
    });
    let found = view
        .read_with(cx, |app, _| app.auxiliary_windows())
        .remove(0);
    assert!(found.compact);
    assert_eq!(found.groups, [["Issue Reporter"]]);
    let window = found.window.unwrap();
    picture(cx, window, "report-window");
    let owner = view.clone();
    let (focused, own) = window
        .update(cx, |_, w, cx| {
            let first = form(owner.read(cx)).first(cx);
            (first.is_focused(w), w.bounds())
        })
        .unwrap();
    assert!(focused);
    assert!(own.left() >= area.left() - px(1.), "{own:?} in {area:?}");
    if PICTURES {
        // Its screenshots still show the main window.
        let owner = view.clone();
        window
            .update(cx, |_, w, cx| {
                owner.update(cx, |app, cx| app.take_report_picture(Duration::ZERO, w, cx));
            })
            .unwrap();
        draw(cx, "");
        wait_for!(has(1));
        let shot = view.read_with(cx, |app, _| form(app).pictures.list[0].clone());
        let dots = image::load_from_memory(shot.image.bytes()).unwrap();
        assert_eq!(dots.width(), u32::from(main.width));
        assert_eq!(dots.height(), u32::from(main.height));
    }
    // It is there once, and goes with its window.
    run(cx, report::OPEN);
    assert_eq!(
        view.read_with(cx, |app, _| app.auxiliary_windows().len()),
        1
    );
    window
        .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd("close")), cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.auxiliary_windows().is_empty());
    view.read_with(cx, |app, _| {
        assert!(!app.report_open());
        assert_eq!(app.tabs.len(), tabs);
    });
    println!(
        "Verified the short form of the issue report, screenshots of the window, titles from the description, additional repositories and a window of its own."
    );
}
