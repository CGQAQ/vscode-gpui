//! New extensions start while the others run, and so do those that the user
//! turns on. A few kinds of extensions need a restart of all.
use super::signed_registry::archive;
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, Pixels};

const GUEST: &str = "late.guest";
const LABEL: &str = "late.label";
const FILES: [&str; 7] = [
    "package.json",
    "extension.js",
    "language.json",
    "snippets.json",
    "theme.json",
    "tour.md",
    "syntaxes/late.json",
];

fn fixture(name: &str) -> PathBuf {
    (Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test")).join(name)
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions = vec![fixture("late-watcher")];
    let files = FILES.map(|name| {
        let data = fs::read(fixture("late-fixture").join(name)).unwrap();
        (format!("extension/{name}"), data)
    });
    let entries: Vec<_> = (files.iter().map(|(name, data)| (&**name, &**data))).collect();
    fs::write(root.with_file_name("guest.vsix"), archive(&entries)).unwrap();
    // What it adds is only read when the extension host starts.
    let manifest = json!({
        "publisher":"late", "name":"label", "version":"1.0.0", "engines":{"vscode":"*"},
        "contributes":{"resourceLabelFormatters":[{
            "scheme":"late", "formatting":{"label":"${path}", "separator":"/"}
        }]}
    });
    let manifest = serde_json::to_vec(&manifest).unwrap();
    let label = archive(&[("extension/package.json", &manifest)]);
    fs::write(root.with_file_name("label.vsix"), label).unwrap();
    fs::write(root.join("a.late"), "room one\nroom two ;; a note\n").unwrap();
}

/// Whether this part of the text has the color of keywords.
fn is_keyword(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    range: std::ops::Range<usize>,
) -> bool {
    let (image, scale) = handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let image = w.render_to_image().unwrap();
            let scale = image.width() as f32 / f32::from(w.viewport_size().width);
            (image, scale)
        })
        .unwrap();
    let bounds = view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc()?;
        doc.editor.read(cx).range_to_bounds(&range)
    });
    let Some(bounds) = bounds else { return false };
    let pixel = |v: Pixels| (f32::from(v) * scale) as u32;
    (pixel(bounds.top())..pixel(bounds.bottom())).any(|y| {
        (pixel(bounds.left())..pixel(bounds.right())).any(|x| {
            let found = image.get_pixel(x, y).0;
            let wanted = [0xC5, 0x86, 0xC0];
            (0..3).all(|i| found[i].abs_diff(wanted[i]) < 18)
        })
    })
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    root: &Path,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    // What the extension that ran before says about the others.
    macro_rules! report {
        () => {{
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.toast = None;
                    app.invoke_binding("watcher.report", None, None, w, cx);
                })
                .unwrap();
            let read = |app: &Workbench| {
                let (_, text) = app.toast.as_ref()?;
                let report: Value = serde_json::from_str(text).ok()?;
                report["started"].is_i64().then_some(report)
            };
            wait_for!(|app: &Workbench, _: &App| read(app).is_some());
            view.read_with(cx, |app, _| read(app).unwrap())
        }};
    }
    let install = |cx: &mut AsyncApp, name: &str| {
        let file = root.with_file_name(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.install_files(vec![file], w, cx))
            .unwrap();
    };
    let turn = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.request_enablement(id, w, cx))
            .unwrap();
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let process = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.host.as_ref().and_then(|h| h.process_id()))
    };
    // Tests hold back a restart for as long as they run.
    let tests = |cx: &mut AsyncApp, running: bool| {
        view.update(cx, |app, _| app.testing.running = running);
    };
    let still = |app: &Workbench| {
        app.gallery.installing.is_none()
            && app.gallery.pending_install.is_none()
            && app.gallery.turned_on.is_none()
    };
    let says = |app: &Workbench, text: &str| app.toast.iter().any(|(_, own)| own.contains(text));

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("late.watcher"));
    let (first, start) = (process(cx), report!());
    assert!(start["seen"].as_array().unwrap().is_empty() && start["size"].is_null());

    // The others go on, and hear of the new one.
    tests(cx, true);
    let trust = "Trust and install late.guest 1.0.0?";
    expect(cx, trust, "Install for Workspace");
    install(cx, "guest.vsix");
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx)
        && still(app)
        && app.is_installed(GUEST)
        && app.is_loaded(GUEST));
    let after = report!();
    assert_eq!((process(cx), &after["started"]), (first, &start["started"]));
    assert_eq!(after["seen"], json!(["setting 7", "extensions 1"]));
    assert_eq!(after["size"], 7);
    assert!(view.read_with(cx, |app, _| app.testing.running));

    // All that it has is here: a language with its colors, a view and a command.
    let file = root.join("a.late");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.toast = None;
            app.open_file(&file, None, w, cx);
            app.invoke_binding("workbench.view.extension.guests", None, None, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app
        .tabs
        .get(app.active)
        .and_then(Tab::doc)
        .is_some_and(|doc| doc.language() == "late"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.invoke_binding("guest.hello", None, None, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| says(app, "Hello from the guest with 7"));
    let mut colored = false;
    for _ in 0..60 {
        colored = is_keyword(handle, view, cx, 9..13);
        if colored {
            break;
        }
        let pause = Duration::from_millis(80);
        cx.background_executor().timer(pause).await;
    }
    draw(cx, "late-extensions");
    assert!(colored && !is_keyword(handle, view, cx, 14..17));
    tests(cx, false);

    // Without it, all have to start again. It comes back while they run.
    expect(cx, "Disable late.guest for this workspace?", "Disable");
    turn(cx, GUEST);
    wait_for!(|app: &Workbench, _: &App| app.explicitly_disabled(GUEST)
        && !app.is_loaded(GUEST)
        && app.is_loaded("late.watcher"));
    let (second, without) = (process(cx), report!());
    assert!(second != first && without["size"].is_null());
    tests(cx, true);
    expect(cx, "Enable late.guest for this workspace?", "Enable");
    turn(cx, GUEST);
    wait_for!(|app: &Workbench, _: &App| still(app)
        && app.is_loaded(GUEST)
        && !app.explicitly_disabled(GUEST));
    let with = report!();
    assert_eq!(
        (process(cx), &with["started"]),
        (second, &without["started"])
    );
    assert_eq!(with["size"], 7);

    // This one needs a restart, which has to wait for the tests.
    let next = "Trust and install late.label 1.0.0?";
    expect(cx, next, "Install for Workspace");
    install(cx, "label.vsix");
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx)
        && still(app)
        && says(app, "Stop active tasks, tests and debugging"));
    assert_eq!(process(cx), second);
    assert!(view.read_with(cx, |app, _| !app.is_installed(LABEL)
        && app.is_loaded(GUEST)));
    tests(cx, false);
    expect(cx, next, "Install for Workspace");
    install(cx, "label.vsix");
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx)
        && still(app)
        && app.is_loaded(LABEL)
        && app.is_loaded(GUEST));
    assert!(process(cx) != second && report!()["started"] != with["started"]);
    println!(
        "Verified a new extension and one that is turned on again while the others run and tests hold back a restart, and one that needs the restart."
    );
}
