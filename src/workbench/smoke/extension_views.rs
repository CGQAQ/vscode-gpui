//! The lists of the Extensions view as views of their own: closed, sized,
//! moved, hidden and used with the keyboard. The registry is a function in
//! this process.
use super::*;
use crate::workbench::gallery::{commands, manage::Step, shelves::Shelf, updates};
use gpui::{AsyncApp, MouseMoveEvent, PlatformInput, point};
use std::sync::Mutex;

const HELPER: &str = "local.helper";
const THEME: &str = "code-gpui.paper-theme";
static REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn package(file: &Path) {
    let manifest = json!({
        "publisher":"local", "name":"helper", "displayName":"Zebra Helper", "version":"1.0.0",
        "description":"Counts the stripes of every zebra in a project and says when one is missing",
        "icon":"icon.png", "main":"main.js", "activationEvents":["*"], "engines":{"vscode":"*"}
    });
    let mut picture = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(64, 64, |x, _| match x / 8 % 2 {
        0 => image::Rgba([20, 20, 20, 255]),
        _ => image::Rgba([240, 240, 240, 255]),
    })
    .write_to(&mut picture, image::ImageFormat::Png)
    .unwrap();
    let mut zip = ZipWriter::new(fs::File::create(file).unwrap());
    for (name, data) in [
        ("package.json", serde_json::to_vec(&manifest).unwrap()),
        ("main.js", b"exports.activate = () => {}".to_vec()),
        ("icon.png", picture.into_inner()),
    ] {
        zip.start_file(format!("extension/{name}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap();
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions =
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/paper-theme")];
    fs::remove_dir_all(crate::installed::for_workspace(root).unwrap()).unwrap();
    package(&root.with_file_name("helper.vsix"));
    fs::create_dir_all(root.join(".vscode")).unwrap();
    let list = json!({"recommendations":["far.linter", "far.words"]});
    fs::write(root.join(".vscode/extensions.json"), list.to_string()).unwrap();
    crate::registry::mock_requests(|url| {
        REQUESTS.lock().unwrap().push(url.to_string());
        let entry = |name: String, count: u64| {
            json!({"namespace":"far", "name":name, "displayName":format!("Far {name}"),
                "version":"1.0.0", "description":"From the registry", "downloadCount":count,
                "averageRating":4.5, "reviewCount":12, "verified":true})
        };
        let answer = match url.path() {
            "/api/-/search" => {
                let list = (1..=20).map(|at| entry(format!("no{at}"), 2_500_000 / at));
                json!({"totalSize":90, "extensions":list.collect::<Vec<_>>()})
            }
            "/api/v2/-/query" => {
                let list = match url.query().is_some_and(|text| text.contains("universal")) {
                    true => vec![json!({
                        "namespace":"local", "name":"helper", "version":"2.0.0",
                        "engines":{"vscode":"*"}, "targetPlatform":"universal", "deprecated":true,
                        "files":{
                            "download":"https://open-vsx.org/api/helper.vsix",
                            "sha256":"https://open-vsx.org/api/helper.sha256"
                        }
                    })],
                    false => vec![],
                };
                json!({"offset":0, "totalSize":list.len(), "extensions":list})
            }
            path if path.starts_with("/api/far/") => {
                entry(path.split('/').nth(3).unwrap().to_owned(), 7)
            }
            _ => panic!("Unexpected registry request {url}"),
        };
        serde_json::to_vec(&answer).unwrap()
    });
}

/// Scroll to a row of a list, as the keyboard does.
pub(super) fn reveal(app: &mut Workbench, shelf: Shelf, id: &str) {
    let row = app.shelf_ids(shelf).iter().position(|own| *own == id);
    app.select_shelf_row(shelf, row.unwrap());
}

/// Where the chosen row was drawn.
pub(super) fn place(app: &Workbench, shelf: Shelf) -> (f32, f32) {
    let row = app.selected_shelf_row(shelf).unwrap() as f32;
    let area = app.gallery.shelves.bounds.borrow()[&shelf];
    let scroll = app.gallery.shelves.scroll(shelf).0.borrow();
    let moved = f32::from(scroll.base_handle.offset().y);
    let top = f32::from(area.origin.y) + crate::workbench::gallery::shelves::HEADER + moved;
    (
        f32::from(area.origin.x) + 90.,
        top + (row + 0.3) * shelf.row_height(),
    )
}

fn requests() -> Vec<String> {
    std::mem::take(&mut *REQUESTS.lock().unwrap())
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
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
    let set = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.search_for_extensions(text, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let shown = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.extension_shelves());
    let area = |cx: &mut AsyncApp, shelf: Shelf| {
        draw(cx, "");
        view.read_with(cx, |app, _| app.gallery.shelves.bounds.borrow()[&shelf])
    };
    let height = |cx: &mut AsyncApp, shelf: Shelf| f32::from(area(cx, shelf).size.height);
    let selected = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let state = &app.gallery.shelves;
            let row = state.selected.clone().map(|(shelf, id)| (Some(shelf), id));
            row.filter(|(shelf, _)| *shelf == state.body)
        })
    };
    let term = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| app.gallery.query.read(cx).value().to_string())
    };
    // The pointer rests on a row until its card shows.
    let point_at = async |cx: &mut AsyncApp, x: f32, y: f32| {
        for step in 0..2 {
            let position = point(px(x + step as f32), px(y));
            let event = MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Default::default(),
            };
            handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.dispatch_event(PlatformInput::MouseMove(event), cx);
                })
                .unwrap();
        }
        cx.background_executor()
            .timer(Duration::from_millis(900))
            .await;
        draw(cx, "");
    };

    // Without extensions the view has these lists. The popular ones wait.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(THEME));
    view.update(cx, |app, _| app.sidebar_width = 320.);
    run(cx, commands::INSTALL);
    let usual = [
        Shelf::Installed,
        Shelf::Session,
        Shelf::Popular,
        Shelf::Recommended,
    ];
    assert_eq!(shown(cx), usual);
    draw(cx, "extension-views-first");
    assert_eq!(requests(), [""; 0]);

    // The keyboard goes from header to header and opens the popular ones.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            w.focus(&app.gallery.shelves.focus(Shelf::Installed).head, cx)
        })
        .unwrap();
    draw(cx, "");
    key(cx, "down");
    draw(cx, "");
    key(cx, "down");
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| app.gallery.shelves.head
        == Some(Shelf::Popular)));
    key(cx, "right");
    wait_for!(|app: &Workbench, _: &App| app.gallery.shelves.popular.loaded);
    draw(cx, "extension-views-popular");
    let sent = requests();
    assert!(
        sent.len() == 1 && sent[0].contains("sortBy=downloadCount"),
        "{sent:?}"
    );
    key(cx, "left");
    draw(cx, "");
    key(cx, "enter");
    draw(cx, "");
    assert_eq!(requests(), [""; 0]);

    // The header of one view moves it above another, and the profile keeps it.
    let from = area(cx, Shelf::Recommended).origin;
    let to = area(cx, Shelf::Installed).origin;
    let [from, to] = [from, to].map(|at| (f32::from(at.x) + 60., f32::from(at.y) + 12.));
    drag(cx, from.0, from.1, to.0, to.1);
    draw(cx, "extension-views-moved");
    let moved = [
        Shelf::Recommended,
        Shelf::Installed,
        Shelf::Session,
        Shelf::Popular,
    ];
    assert_eq!(shown(cx), moved);
    view.update(cx, |app, cx| {
        app.shelf_action(Step::MoveDown, Shelf::Recommended.id(), cx);
        app.shelf_action(Step::MoveDown, Shelf::Recommended.id(), cx);
        app.shelf_action(Step::ToggleView, Shelf::Disabled.id(), cx);
    });
    let last = [
        Shelf::Installed,
        Shelf::Session,
        Shelf::Recommended,
        Shelf::Popular,
        Shelf::Disabled,
    ];
    assert_eq!(shown(cx), last);
    run(cx, "extensions.recommendedList.toggleVisibility");
    assert!(!shown(cx).contains(&Shelf::Recommended));
    view.update(cx, |app, cx| {
        let new = crate::workbench::gallery::shelves::Shelves::new(cx);
        assert!(new.hidden(Shelf::Recommended) && !new.hidden(Shelf::Disabled));
        app.shelf_action(Step::ToggleView, Shelf::Disabled.id(), cx);
    });
    // Its command brings it back, and gives it the keyboard.
    run(cx, "extensions.recommendedList.focus");
    assert_eq!(
        selected(cx),
        Some((Some(Shelf::Recommended), "far.linter".to_owned()))
    );
    key(cx, "down");
    draw(cx, "extension-views-recommended");
    assert_eq!(selected(cx).unwrap().1, "far.words");

    // An edge moves room between two views.
    let [above, below] = [Shelf::Recommended, Shelf::Popular].map(|shelf| height(cx, shelf));
    let edge = area(cx, Shelf::Popular).origin;
    let (x, y) = (f32::from(edge.x) + 100., f32::from(edge.y));
    drag(cx, x, y, x, y + 40.);
    let now = [Shelf::Recommended, Shelf::Popular].map(|shelf| height(cx, shelf));
    assert!(
        (now[0] - above - 40.).abs() < 2. && (below - now[1] - 40.).abs() < 2.,
        "{above} {below} {now:?}"
    );
    draw(cx, "extension-views-sized");

    // An installed extension replaces the popular ones.
    cx.update(|cx| {
        answers::expect(
            cx,
            "Trust and install local.helper 1.0.0?",
            "Install for Workspace",
        )
    });
    let file = root.with_file_name("helper.vsix");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.install_files(vec![file], w, cx))
        .unwrap();
    let ready = |app: &Workbench, _: &App| {
        let runtime = app.extension_runtime.get(HELPER);
        app.is_loaded(HELPER)
            && runtime.is_some_and(|runtime| runtime.total.is_some())
            && app.gallery.icons.get(HELPER).is_some()
    };
    for _ in 0..40 {
        if view.read_with(cx, ready) {
            break;
        }
        draw(cx, "");
        cx.background_executor()
            .timer(Duration::from_millis(200))
            .await;
    }
    assert!(view.read_with(cx, ready));
    assert!(!shown(cx).contains(&Shelf::Popular));
    view.update(cx, |app, _| reveal(app, Shelf::Installed, HELPER));
    draw(cx, "");
    let (x, y) = view.read_with(cx, |app, _| place(app, Shelf::Installed));
    point_at(cx, x, y).await;
    draw(cx, "extension-views-card");

    // The lists of a search, and the keyboard between the field and the rows.
    set(cx, "@popular ");
    wait_for!(|app: &Workbench, _: &App| app.gallery.results.len() == 20);
    draw(cx, "");
    key(cx, "ctrl-down");
    draw(cx, "");
    assert_eq!(selected(cx).unwrap().1, "far.no1");
    run(cx, "list.focusDown");
    assert_eq!(selected(cx).unwrap().1, "far.no2");
    key(cx, "end");
    draw(cx, "extension-views-results");
    assert_eq!(selected(cx).unwrap().1, "far.no20");
    key(cx, "home");
    key(cx, "space");
    wait_for!(|app: &Workbench, _: &App| app.previewing("far.no1", false));
    draw(cx, "");
    // Space leaves the keyboard in the list, and Enter gives it to the page.
    key(cx, "down");
    assert_eq!(selected(cx).unwrap().1, "far.no2");
    key(cx, "ctrl-up");
    draw(cx, "");
    assert_eq!(selected(cx), None);
    view.update(cx, |app, _| reveal(app, Shelf::Registry, "far.no3"));
    draw(cx, "");
    let (x, y) = view.read_with(cx, |app, _| place(app, Shelf::Registry));
    point_at(cx, x, y).await;
    draw(cx, "extension-views-registry-card");
    requests();

    // A check also finds what nobody maintains any more.
    set(cx, "@deprecated");
    draw(cx, "extension-views-unchecked");
    assert_eq!(requests(), [""; 0]);
    run(cx, updates::CHECK);
    wait_for!(|app: &Workbench, _: &App| app.gallery.updates.checked);
    draw(cx, "extension-views-outdated");
    set(cx, "@deprecated");
    assert_eq!(shown(cx), [Shelf::Deprecated]);
    let ids = view.read_with(cx, |app, _| app.shelf_ids(Shelf::Deprecated).join(" "));
    assert_eq!(ids, HELPER);
    draw(cx, "extension-views-deprecated");
    set(cx, "@restartRequired");
    draw(cx, "extension-views-restart");

    // The folder keeps a search of what is installed, but none that is sent.
    set(cx, "@installed zeb");
    let memory = view.read_with(cx, |app, _| {
        serde_json::to_value(app.shelves_memory()).unwrap()
    });
    assert_eq!(memory["search"], "@installed zeb");
    requests();
    for (id, text, name) in [
        (commands::KEYMAPS, "@recommended:keymaps ", "Keymaps"),
        (
            commands::LANGUAGES,
            "@recommended:languages ",
            "Programming+Languages",
        ),
    ] {
        run(cx, id);
        assert_eq!(term(cx), text);
        wait_for!(|app: &Workbench, _: &App| !app.gallery.searching);
        let sent = requests();
        assert!(sent.len() == 1 && sent[0].contains(name), "{sent:?}");
    }
    let kept = view.read_with(cx, |app, _| {
        serde_json::to_value(app.shelves_memory()).unwrap()
    });
    assert_eq!(kept["search"], Value::Null);
    let old = serde_json::from_value(memory).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.recall_shelves(old, w, cx))
        .unwrap();
    draw(cx, "extension-views-recalled");
    assert_eq!(term(cx), "@installed zeb");
    assert_eq!(shown(cx), [Shelf::SearchInstalled]);
    assert_eq!(requests(), [""; 0]);
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified the views of Extensions: closed, moved, hidden, sized and used with the keyboard, with cards, popular and deprecated extensions."
    );
}
