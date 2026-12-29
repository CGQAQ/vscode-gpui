//! Messages of extensions and of the editor: toasts, their list, answers,
//! progress, and who may disturb.
use super::*;
use crate::workbench::notices::{self, NoticeAction, model::Notice};
use gpui::{
    AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point,
};

const MAIN: &str = r"
const { commands, window } = require('vscode');
exports.activate = context => {
  let finish, step;
  const command = (id, run) => context.subscriptions.push(commands.registerCommand('notices.' + id, run));
  command('info', () => { window.showInformationMessage('The build is ready. See [its log](command:notices.log).'); });
  command('log', () => { window.showInformationMessage('Followed a link'); });
  command('warn', () => { window.showWarningMessage('Two files have warnings'); });
  command('error', () => { window.showErrorMessage('The build has failed. '.repeat(6) + 'That is all'); });
  command('ask', async () => {
    const answer = await window.showWarningMessage('Which color do you want?', 'Red', 'Blue');
    window.showInformationMessage('Answer: ' + answer);
  });
  command('work', () => window.withProgress({ location: 15, title: 'Packing', cancellable: true }, (progress, token) =>
    new Promise(done => {
      step = increment => progress.report({ message: 'part ' + increment, increment });
      finish = done;
      token.onCancellationRequested(() => { window.showInformationMessage('Packing was cancelled'); done(); });
    })));
  command('step', () => step(40));
  command('finish', () => finish());
  command('window', () => window.withProgress({ location: 10, title: 'Indexing' }, () =>
    new Promise(done => { finish = done; })));
};
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notices");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.txt"), "one\ntwo\nthree\n").unwrap();
    let extension = root.with_file_name("notices-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({"name":"notices","displayName":"Notice Maker","publisher":"fixture",
        "version":"1.0.0","engines":{"vscode":"*"},"main":"./main.cjs","activationEvents":["*"]});
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(extension.join("main.cjs"), MAIN).unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.txt").into()],
        extensions: vec![extension],
    }
}

fn texts<'a>(items: impl Iterator<Item = &'a Notice>) -> Vec<&'a str> {
    items.map(|item| item.text.shown.as_str()).collect()
}

fn toasts(app: &Workbench) -> Vec<&str> {
    texts(app.notices.list.toasts())
}

fn all(app: &Workbench) -> Vec<&str> {
    texts(app.notices.list.items().iter())
}

fn tip(app: &Workbench) -> String {
    app.notices.list.bell(app.notices.is_muted()).tip
}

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
    let send = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| app.execute(&format!("notices.{id}")));
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let act = |cx: &mut AsyncApp, action: NoticeAction| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notice_action(&action, w, cx))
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
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let mouse = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, x: f32, y: f32| {
        let position = point(px(x), px(y));
        mouse(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
        );
    };
    // A link in a text needs a picture between both halves of a click.
    let click = |cx: &mut AsyncApp, x: f32, y: f32| {
        hover(cx, x, y);
        let (position, button) = (point(px(x), px(y)), MouseButton::Left);
        let down = MouseDownEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        mouse(cx, PlatformInput::MouseDown(down));
        mouse(cx, PlatformInput::MouseUp(up));
    };
    let in_editor = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap();
                editor.focus_handle(cx).is_focused(w)
            })
            .unwrap()
    };
    let size = view
        .downgrade()
        .update_in(cx, |_, w, _| w.viewport_size())
        .unwrap();
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    wait_for!(|app: &Workbench, _: &App| app
        .extension_runtime
        .get("fixture.notices")
        .is_some_and(|it| it.status == "Active"));
    run(cx, notices::CLEAR_ALL);
    view.read_with(cx, |app, _| {
        assert_eq!(all(app), [""; 0]);
        assert_eq!(tip(app), "No Notifications");
    });

    // A message shows up, and its link runs a command.
    send(cx, "info");
    wait_for!(|app: &Workbench, _: &App| toasts(app) == ["The build is ready. See its log."]);
    draw(cx, "notifications-info");
    assert!(in_editor(cx));
    let [bottom, right] = [height - 22. - 7., width - 7.];
    let left = right - 450.;
    click(cx, left + 33. + 160., bottom - 21.);
    wait_for!(|app: &Workbench, _: &App| toasts(app).contains(&"Followed a link"));
    draw(cx, "");
    // Escape hides both. The bell remembers them.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    press(cx, "escape");
    view.read_with(cx, |app, _| {
        assert!(!app.notices.list.has_toasts());
        assert_eq!(tip(app), "2 New Notifications");
    });
    draw(cx, "notifications-bell");

    // The answer to a question, with the mouse and with keys.
    send(cx, "ask");
    wait_for!(|app: &Workbench, _: &App| toasts(app) == ["Which color do you want?"]);
    draw(cx, "notifications-question");
    click(cx, right - 26., bottom - 24.);
    wait_for!(|app: &Workbench, _: &App| all(app).contains(&"Answer: Blue"));
    // Messages of the same moment don't all appear in the corner.
    let later = cx.background_executor().clone();
    later.timer(Duration::from_secs(1)).await;
    send(cx, "ask");
    wait_for!(|app: &Workbench, _: &App| toasts(app).contains(&"Which color do you want?"));
    draw(cx, "");
    run(cx, notices::FOCUS_TOASTS);
    press(cx, "tab");
    draw(cx, "notifications-focus");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| all(app).contains(&"Answer: Red"));
    // Closing it is an answer as well.
    later.timer(Duration::from_secs(1)).await;
    run(cx, notices::CLEAR_ALL);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    send(cx, "ask");
    wait_for!(|app: &Workbench, _: &App| toasts(app) == ["Which color do you want?"]);
    draw(cx, "");
    run(cx, notices::FOCUS_TOASTS);
    press(cx, "delete");
    wait_for!(|app: &Workbench, _: &App| all(app) == ["Answer: undefined"]);
    draw(cx, "");
    draw(cx, "");

    // The list opens with a chord and closes with Escape.
    later.timer(Duration::from_secs(1)).await;
    send(cx, "warn");
    send(cx, "error");
    wait_for!(|app: &Workbench, _: &App| toasts(app).len() == 3);
    draw(cx, "notifications-toasts");
    press(cx, "cmd-k");
    press(cx, "cmd-shift-n");
    draw(cx, "notifications-list");
    let at = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let list = &app.notices.list;
            let ids = list.items().iter().map(|item| item.id);
            assert!(list.center() && !list.has_toasts());
            ids.into_iter().position(|id| Some(id) == list.at())
        })
    };
    assert_eq!(at(cx), Some(0));
    let open = |cx: &mut AsyncApp, ix: usize| {
        view.read_with(cx, |app, _| app.notices.list.items()[ix].expanded)
    };
    press(cx, "right");
    assert!(open(cx, 0));
    draw(cx, "notifications-expanded");
    press(cx, "left");
    assert!(!open(cx, 0));
    press(cx, "space");
    assert!(open(cx, 0));
    press(cx, "down");
    assert_eq!(at(cx), Some(1));
    press(cx, "end");
    assert_eq!(at(cx), Some(2));
    press(cx, "home");
    press(cx, "down");
    press(cx, "delete");
    assert_eq!(at(cx), Some(1));
    let error = view.read_with(cx, |app, _| {
        assert_eq!(all(app).len(), 2);
        app.notices.list.items()[0].id
    });
    act(cx, NoticeAction::Copy(error));
    let copied = cx.update(|cx| clipboard::get(cx).and_then(|item| item.text()));
    assert!(copied.unwrap().ends_with("has failed. That is all"));
    press(cx, "escape");
    assert!(in_editor(cx));
    assert_eq!(
        view.read_with(cx, |app, _| tip(app)),
        "No New Notifications"
    );

    // An extension shows how far it is.
    run(cx, notices::CLEAR_ALL);
    send(cx, "work");
    wait_for!(|app: &Workbench, _: &App| toasts(app) == ["Packing"]);
    draw(cx, "notifications-progress");
    send(cx, "step");
    wait_for!(|app: &Workbench, _: &App| toasts(app) == ["Packing: part 40"]);
    draw(cx, "notifications-percent");
    press(cx, "escape");
    draw(cx, "notifications-status");
    view.read_with(cx, |app, _| {
        let ids = app.parts.status.ids();
        assert!(ids.iter().any(|id| id.starts_with("progress-")), "{ids:?}");
        assert_eq!(tip(app), "1 New Notification (1 in progress)");
    });
    run(cx, notices::SHOW);
    run(cx, notices::CLEAR_ALL);
    draw(cx, "notifications-busy");
    view.read_with(cx, |app, _| {
        assert_eq!(all(app), ["Packing: part 40"]);
        let ids = app.parts.status.ids();
        assert!(!ids.iter().any(|id| id.starts_with("progress-")), "{ids:?}");
    });
    // The first button cancels it.
    run(cx, notices::ACCEPT);
    wait_for!(
        |app: &Workbench, _: &App| all(app) == ["Packing was cancelled"] && app.progress.is_empty()
    );
    run(cx, notices::HIDE);
    send(cx, "window");
    wait_for!(|app: &Workbench, _: &App| all(app).contains(&"Indexing"));
    view.read_with(cx, |app, _| assert!(!toasts(app).contains(&"Indexing")));
    draw(cx, "");
    send(cx, "finish");
    wait_for!(|app: &Workbench, _: &App| !all(app).contains(&"Indexing"));

    // Do Not Disturb lets only errors through.
    run(cx, notices::CLEAR_ALL);
    run(cx, notices::DISTURB);
    send(cx, "warn");
    send(cx, "error");
    wait_for!(|app: &Workbench, _: &App| all(app).len() == 2);
    draw(cx, "notifications-quiet");
    view.read_with(cx, |app, _| {
        assert!(toasts(app).len() == 1 && toasts(app)[0].starts_with("The build has failed"));
        assert_eq!(tip(app), "Do Not Disturb Mode is Enabled");
    });
    run(cx, notices::DISTURB);
    // One source can be quiet on its own.
    run(cx, notices::CLEAR_ALL);
    send(cx, "warn");
    wait_for!(|app: &Workbench, _: &App| toasts(app) == ["Two files have warnings"]);
    let (id, entries) = view.read_with(cx, |app, _| {
        let id = app.notices.list.items()[0].id;
        (id, app.more_entries(id))
    });
    assert_eq!(
        entries[0].0,
        "Turn Off Info and Warning Notifications from 'Notice Maker'"
    );
    act(cx, entries[0].1.clone());
    view.read_with(cx, |app, _| {
        assert!(toasts(app).is_empty());
        let title = &app.more_entries(id)[0].0;
        assert_eq!(title, "Turn On All Notifications from 'Notice Maker'");
        assert_eq!(
            app.listed_sources(),
            [("fixture.notices", "Notice Maker", true)]
        );
    });
    send(cx, "log");
    wait_for!(|app: &Workbench, _: &App| all(app).contains(&"Followed a link"));
    view.read_with(cx, |app, _| assert!(toasts(app).is_empty()));
    run(cx, notices::DISTURB_BY);
    draw(cx, "notifications-sources");
    press(cx, "space");
    press(cx, "enter");
    view.read_with(cx, |app, _| assert!(!app.listed_sources()[0].2));

    // The bell follows the messages to other corners.
    run(cx, notices::CLEAR_ALL);
    run(cx, notices::PLACES[2].1);
    send(cx, "warn");
    wait_for!(|app: &Workbench, _: &App| toasts(app).len() == 1);
    draw(cx, "notifications-top");
    view.read_with(cx, |app, _| {
        let ids = app.parts.status.ids();
        assert!(!ids.iter().any(|id| id == "notifications"));
        assert_eq!(app.bell_in_title(), Some(true));
    });
    run(cx, notices::TOGGLE);
    draw(cx, "notifications-top-list");
    run(cx, notices::TOGGLE);
    set(cx, "workbench.notifications.showInTitleBar", json!(false));
    view.read_with(cx, |app, _| assert_eq!(app.bell_in_title(), Some(false)));
    run(cx, notices::PLACES[1].1);
    run(cx, notices::SHOW);
    draw(cx, "notifications-left-list");
    view.read_with(cx, |app, _| {
        assert_eq!(app.parts.status.ids()[1], "notifications");
    });
    run(cx, notices::HIDE);
    run(cx, notices::PLACES[0].1);

    // A key for the first button, for those who hear the message.
    set(cx, "editor.accessibilitySupport", json!("on"));
    run(cx, notices::CLEAR_ALL);
    send(cx, "ask");
    wait_for!(|app: &Workbench, _: &App| toasts(app).len() == 1);
    draw(cx, "");
    press(cx, "cmd-shift-a");
    wait_for!(|app: &Workbench, _: &App| all(app) == ["Answer: Red"]);
    set(cx, "editor.accessibilitySupport", json!("off"));
    // It goes away on its own, but only from the corner.
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| toasts(app).is_empty());
    view.read_with(cx, |app, _| assert_eq!(all(app), ["Answer: Red"]));
    println!(
        "Verified toasts, their list, answers, links and progress of extensions, Do Not Disturb, keys, a copy and the bell in three corners."
    );
}
