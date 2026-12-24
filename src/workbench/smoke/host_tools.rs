//! Running Extensions with a CPU profile, a frozen extension host, a debugger
//! address, and the two searches for the cause of a problem.
use super::*;
use crate::{
    installed,
    workbench::developer::{hunt, running, tool::Kind},
};
use gpui::AsyncApp;

const BUSY: &str = "local.busy";

fn package(file: &Path, name: &str, code: &str) {
    let manifest = json!({
        "publisher":"local", "name":name, "displayName":format!("Local {name}"),
        "version":"1.2.0", "engines":{"vscode":"*"}, "main":"./main.cjs",
        "activationEvents":["*"]
    });
    let mut zip = ZipWriter::new(fs::File::create(file).unwrap());
    let options = SimpleFileOptions::default();
    zip.start_file("extension/package.json", options).unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.start_file("extension/main.cjs", options).unwrap();
    zip.write_all(code.as_bytes()).unwrap();
    zip.finish().unwrap();
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    let busy = r"
const { commands } = require('vscode');
function burn(ms) { const end = Date.now() + ms; let n = 0; while (Date.now() < end) n += Math.sqrt(n + 1); return n; }
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('busy.work', () => { burn(400); }),
  commands.registerCommand('busy.freeze', () => { burn(9000); }),
  commands.registerCommand('busy.fail', () => { setTimeout(() => { throw new Error('no such stripe'); }); }),
);
";
    for (name, code) in [
        ("busy", busy),
        ("one", "exports.activate = () => {};"),
        ("two", "exports.activate = () => {};"),
    ] {
        let file = root.with_file_name(format!("{name}.vsix"));
        package(&file, name, code);
        installed::stage(&file, &dir).unwrap().install().unwrap();
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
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
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let logged = |app: &Workbench, text: &str| app.output.iter().any(|line| line.contains(text));
    let selected = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tool_page(Kind::Running).unwrap().selected.clone()
        })
    };
    let names = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let list = app.developer.running.list.iter();
            list.map(|ext| ext.id.clone()).collect::<Vec<_>>()
        })
    };

    // The list says who started, why and how long it took.
    run(cx, running::OPEN);
    let found = |app: &Workbench, done: &dyn Fn(&host::Running) -> bool| {
        let mut list = app.developer.running.list.iter();
        list.any(|ext| ext.id == BUSY && done(ext))
    };
    wait_for!(
        |app: &Workbench, _: &App| found(app, &|ext| ext.busy().is_some())
            && app.developer.running.list.len() >= 3
    );
    execute(cx, "busy.fail");
    wait_for!(|app: &Workbench, _: &App| found(app, &|ext| ext.errors == 1));
    view.read_with(cx, |app, _| {
        let list = &app.developer.running.list;
        let busy = list.iter().find(|ext| ext.id == BUSY).unwrap();
        assert_eq!(busy.name, "Local busy");
        assert_eq!(
            busy.reason().unwrap(),
            "Activated by local.busy on start-up"
        );
        assert!(busy.time().starts_with("Startup Activation: "));
        assert_eq!(busy.trouble().unwrap(), "1 uncaught error: no such stripe");
        assert!(app.is_loaded(BUSY), "The host goes on after an error");
    });
    view.update(cx, |app, _| app.toast = None);
    let order = names(cx);
    press(cx, "down");
    assert_eq!(selected(cx), order[0]);
    press(cx, "end");
    assert_eq!(selected(cx), *order.last().unwrap());
    press(cx, "home");
    press(cx, "down");
    assert_eq!(selected(cx), order[1]);
    draw(cx, "host-running");
    press(cx, "enter");
    view.read_with(cx, |app, _| {
        let Tab::Extension(page) = &app.tabs[app.active] else {
            panic!("No page of the extension");
        };
        assert_eq!(page.listing.id, order[1]);
    });

    // A closed page comes back.
    run(cx, running::OPEN);
    run(cx, "close");
    assert!(view.read_with(cx, |app, _| app.tool_page(Kind::Running).is_none()));
    run(cx, "reopenClosed");
    assert!(view.read_with(cx, |app, _| app.tool_page(Kind::Running).is_some()));

    // A profile says which extension was busy.
    run(cx, running::START);
    wait_for!(|app: &Workbench, _: &App| app.developer.running.profile.since.is_some());
    execute(cx, "busy.work");
    draw(cx, "host-profiling");
    view.read_with(cx, |app, _| {
        assert!(app.developer.offers(running::STOP) && !app.developer.offers(running::START));
    });
    run(cx, "close");
    run(cx, running::END);
    assert!(view.read_with(cx, |app, _| app.tool_page(Kind::Running).is_some()));
    wait_for!(|app: &Workbench, _: &App| app.developer.running.profile.known);
    draw(cx, "host-profiled");
    assert_eq!(names(cx)[0], BUSY);
    let file = root.with_file_name("CPU.cpuprofile");
    view.read_with(cx, |app, _| app.save_host_profile(&file));
    wait_for!(|app: &Workbench, _: &App| app.developer.running.profile.file.is_some());
    assert!(fs::read_to_string(&file).unwrap().contains("\"samples\""));
    run(cx, running::SHOW);
    let opened = view.read_with(cx, |app, _| app.active_path().map(Path::to_owned));
    assert_eq!(opened, crate::workspace::canonicalize(&file).ok());
    run(cx, "close");

    // One extension keeps the host from answering.
    run(cx, running::OPEN);
    execute(cx, "busy.freeze");
    wait_for!(|app: &Workbench, _: &App| app.developer.running.silent().is_some());
    view.update(cx, |app, _| app.toast = None);
    draw(cx, "host-silent");
    wait_for!(|app: &Workbench, _: &App| app.developer.running.slow.is_some());
    wait_for!(
        |app: &Workbench, _: &App| found(app, &|ext| ext.stuck.is_some())
            && app.developer.running.silent().is_none()
    );
    assert_eq!(names(cx)[0], BUSY);
    view.update(cx, |app, _| app.toast = None);
    draw(cx, "host-slow");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.answer_tool_card("slow-extension", w, cx);
            assert_eq!(app.developer.card(), None);
        })
        .unwrap();

    run(cx, running::DEBUG);
    wait_for!(|app: &Workbench, _: &App| {
        let address = app.developer.running.debugger.as_deref();
        address.is_some_and(|text| text.starts_with("127.0.0.1:"))
    });
    view.read_with(cx, |app, _| app.stop_host_debugger());
    wait_for!(|app: &Workbench, _: &App| app.developer.running.debugger.is_none());
    run(cx, running::LATENCY);
    wait_for!(|app: &Workbench, _: &App| logged(app, "The extension host answered in "));

    // Bisect names the extension after a few questions. Here one of them
    // causes the problem, so it is there while that one is loaded.
    let count = view.read_with(cx, |app, _| app.extensions.len());
    assert!(count >= 3);
    let ready =
        |app: &Workbench, _: &App| app.extensions.len() + app.gallery.inactive.len() == count;
    let answer = |cx: &mut AsyncApp, bad: bool| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let (_, buttons) = app.developer.card().unwrap();
                app.toast = None;
                app.answer_tool_card(buttons[usize::from(bad)].0, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    expect(cx, "Extension Bisect", "Start Bisect");
    run(cx, hunt::START);
    wait_for!(|app: &Workbench, _: &App| app.developer.is_bisecting());
    wait_for!(ready);
    view.read_with(cx, |app, _| {
        assert!(app.extensions.is_empty());
        assert_eq!(
            app.disabled_reason(BUSY).as_deref(),
            Some("Off during Extension Bisect")
        );
        assert!(!app.explicitly_disabled(BUSY), "Nothing is written");
    });
    view.update(cx, |app, _| app.toast = None);
    draw(cx, "host-bisect");
    expect(cx, "Extension Bisect", "Keep Disabled");
    for _ in 0..8 {
        wait_for!(ready);
        let bad = view.read_with(cx, |app, _| app.is_loaded("local.two"));
        answer(cx, bad);
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        if view.read_with(cx, |app, _| app.explicitly_disabled("local.two")) {
            break;
        }
    }
    wait_for!(
        |app: &Workbench, _: &App| app.explicitly_disabled("local.two")
            && app.is_loaded(BUSY)
            && app.is_loaded("local.one")
            && !app.developer.is_bisecting()
    );
    assert!(cx.update(|cx| answers::done(cx)));

    // Not an extension: then own settings are off as well.
    let size = |app: &Workbench| app.settings.at(None, "editor.tabSize", "rust").clone();
    view.update(cx, |app, cx| {
        app.write_preference(false, "editor.tabSize", json!(7), cx)
            .unwrap();
    });
    expect(cx, "Troubleshoot Issue", "Troubleshoot Issue");
    run(cx, hunt::TROUBLE);
    wait_for!(|app: &Workbench, _: &App| app.developer.is_troubleshooting());
    wait_for!(ready);
    view.read_with(cx, |app, _| {
        assert!(app.extensions.is_empty());
        assert_eq!(size(app), json!(7));
    });
    answer(cx, true);
    wait_for!(ready);
    view.read_with(cx, |app, _| {
        assert!(app.developer.is_plain());
        assert_eq!(size(app), Value::Null);
    });
    draw(cx, "host-troubleshoot");
    expect(cx, "Troubleshoot Issue", "OK");
    answer(cx, false);
    wait_for!(|app: &Workbench, _: &App| !app.developer.is_hunting() && app.is_loaded(BUSY));
    view.read_with(cx, |app, _| {
        assert_eq!(size(app), json!(7));
        assert!(logged(
            app,
            "Troubleshoot Issue: Your own settings or keyboard shortcuts cause the problem."
        ));
        assert!(!app.explicitly_disabled(BUSY));
    });
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified the running extensions, a profile of the extension host, a frozen host with the extension to blame, a debugger address, Extension Bisect and Troubleshoot Issue."
    );
}
