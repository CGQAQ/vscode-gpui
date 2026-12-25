//! New versions of the app from a server on this computer: checks, broken
//! downloads, the button in the title bar, the restart, metered connections,
//! copies that were not installed, the settings, and what is new after an
//! update.
use super::*;
use crate::{
    releases::{current, fake::Fake},
    workbench::{
        developer::tool::Kind,
        notices::model::Owner,
        updates::{self, State, probe},
    },
};
use gpui::AsyncApp;

const NEW: &str = "99.1.0";
const NONE: &str = "There are currently no updates available.";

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
    let state = |cx: &mut AsyncApp| cx.update(|cx| updates::state_name(cx));
    let is = |name: &'static str| move |_: &Workbench, cx: &App| updates::state_name(cx) == name;
    let offers = |cx: &mut AsyncApp| {
        let all = [
            updates::CHECK,
            updates::DOWNLOAD,
            updates::INSTALL,
            updates::RESTART,
        ];
        cx.update(|cx| all.map(|id| updates::offers(id, cx)))
    };
    let button = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.update_button(cx)
                .map(|button| (button.label, button.asks))
        })
    };
    let problem = |app: &Workbench, cx: &App| match app.update_facts(cx).0 {
        State::Idle(Some(Err(problem))) => Some(problem.to_string()),
        _ => None,
    };
    let problem_now = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| problem(app, cx));
    let title = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Tool(page)) if page.kind == Kind::Notes => page.title().to_owned(),
        _ => String::new(),
    };
    let expect = |cx: &mut AsyncApp, text: &str| cx.update(|cx| answers::expect(cx, text, "OK"));
    let answered = |_: &Workbench, cx: &App| answers::done(cx);

    cx.update(answers::install);
    let server = Fake::start(None).unwrap();
    cx.update(|cx| probe::begin(server.port, true, cx));
    draw(cx, "");
    assert_eq!((state(cx), button(cx)), ("idle", None));
    assert_eq!(offers(cx), [true, false, false, false]);
    // Nobody has asked, so nothing went online.
    assert!(server.shelf().asked.is_empty());

    // A private repository has no releases for the public.
    let question = ("No release found.", "Open Releases Page");
    cx.update(|cx| answers::expect(cx, question.0, question.1));
    run(cx, updates::CHECK);
    wait_for!(answered);
    // The page opens a moment after the answer.
    let mut page = vec![];
    for _ in 0..100 {
        page = cx.update(probe::opened);
        if !page.is_empty() {
            break;
        }
        let wait = cx.background_executor().timer(Duration::from_millis(40));
        wait.await;
    }
    assert_eq!(page, ["https://github.com/CGQAQ/vscode-gpui/releases"]);
    assert_eq!(button(cx), None);
    server.shelf().version = Some(current().to_string());
    expect(cx, NONE);
    run(cx, updates::CHECK);
    wait_for!(answered);
    server.shelf().version = Some("0.1.0".into());
    expect(cx, NONE);
    run(cx, updates::CHECK);
    wait_for!(answered);
    assert_eq!((state(cx), button(cx)), ("idle", None));

    // Trouble opens the card.
    server.shelf().status = Some(500);
    run(cx, updates::CHECK);
    wait_for!(|app: &Workbench, cx: &App| problem(app, cx).is_some());
    draw(cx, "update-error");
    assert_eq!(button(cx), Some(("Update", false)));
    press(cx, "escape");
    assert_eq!(button(cx), None);
    {
        let mut shelf = server.shelf();
        shelf.status = None;
        shelf.version = Some(NEW.into());
        shelf.sum = Some("0".repeat(64));
    }
    run(cx, updates::CHECK);
    let wrong = |app: &Workbench, cx: &App| {
        problem(app, cx).is_some_and(|text| text.contains("does not match its checksum"))
    };
    wait_for!(wrong);
    press(cx, "escape");
    {
        let mut shelf = server.shelf();
        shelf.sum = None;
        shelf.breaks = Some(1000);
    }
    run(cx, updates::CHECK);
    let broken = |app: &Workbench, cx: &App| {
        problem(app, cx).is_some_and(|text| text.contains("The connection broke"))
    };
    wait_for!(broken);
    press(cx, "escape");

    // The download goes on in the background, and nothing has started yet.
    {
        let mut shelf = server.shelf();
        shelf.breaks = None;
        shelf.waits = true;
    }
    run(cx, updates::CHECK);
    let half = |app: &Workbench, cx: &App| match app.update_facts(cx).0 {
        State::Downloading { progress, .. } => progress.done() >= 150_000,
        _ => false,
    };
    wait_for!(half);
    draw(cx, "");
    assert_eq!(button(cx), Some(("Downloading...", false)));
    assert_eq!(offers(cx), [false; 4]);
    run(cx, updates::INDICATOR);
    draw(cx, "update-downloading");
    press(cx, "escape");
    // Turning updates off stops it.
    set(cx, "update.mode", json!("none"));
    assert_eq!(state(cx), "cancelling");
    server.shelf().waits = false;
    wait_for!(is("disabled"));
    assert_eq!((offers(cx), button(cx)), ([false; 4], None));
    run(cx, updates::INDICATOR);
    draw(cx, "update-disabled");
    press(cx, "escape");

    // An app that looks by itself is quiet if there is no release. On a
    // metered connection it waits, unless somebody asks.
    let asked = || std::mem::take(&mut server.shelf().asked);
    server.shelf().version = None;
    asked();
    set(cx, "update.mode", json!("start"));
    wait_for!(|_: &Workbench, cx: &App| {
        !server.shelf().asked.is_empty() && updates::state_name(cx) == "idle"
    });
    assert_eq!((button(cx), problem_now(cx)), (None, None));
    server.shelf().version = Some(NEW.into());
    set(cx, "update.mode", json!("none"));
    let metered = |cx: &mut AsyncApp, on| {
        view.update(cx, |app, cx| app.simulate_metered(on, cx));
        draw(cx, "");
    };
    metered(cx, true);
    asked();
    set(cx, "update.mode", json!("start"));
    let long = Duration::from_millis(1200);
    cx.background_executor().timer(long).await;
    assert_eq!((state(cx), asked().len()), ("idle", 0));
    run(cx, updates::CHECK);
    wait_for!(is("available for download"));
    assert_eq!(asked(), ["/latest"]);
    metered(cx, false);
    wait_for!(is("ready"));
    cx.update(|cx| probe::begin(server.port, true, cx));
    set(cx, "update.mode", json!("none"));

    // With this setting the app looks by itself, and the next step is up to
    // the user.
    asked();
    set(cx, "update.enableWindowsBackgroundUpdates", json!(false));
    set(cx, "update.mode", json!("start"));
    wait_for!(is("available for download"));
    assert_eq!(asked(), ["/latest"]);
    assert_eq!(offers(cx), [false, true, false, false]);
    let menu = cx.update(|cx| updates::menu(cx));
    assert_eq!(
        menu,
        [(
            "Download Update (1)".to_owned(),
            updates::DOWNLOAD_NOW,
            true
        )]
    );
    set(cx, "update.titleBar", json!(false));
    assert_eq!(button(cx), None);
    set(cx, "update.titleBar", json!(true));
    draw(cx, "update-available");
    assert_eq!(button(cx), Some(("Update", true)));
    run(cx, updates::DOWNLOAD);
    wait_for!(is("ready"));
    assert_eq!(offers(cx), [false, false, false, true]);
    assert_eq!(updates::menu_step().unwrap().0, "Restart to Update");
    let hint = view.read_with(cx, |app, cx| app.manage_hint(cx));
    assert_eq!(hint, "Manage - New Code GPUI update available.");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_update_card(w, cx))
        .unwrap();
    draw(cx, "update-ready");
    press(cx, "escape");

    // The page of the new version shows what GitHub says about it.
    run(cx, updates::NEW_NOTES);
    assert_eq!(
        view.read_with(cx, |app, _| title(app)),
        "Release Notes: 99.1.0"
    );
    // The text is read in the background.
    let pause = async |cx: &mut AsyncApp| {
        let time = Duration::from_millis(400);
        cx.background_executor().timer(time).await;
        draw(cx, "");
    };
    pause(cx).await;
    draw(cx, "update-new-notes");
    assert!(cx.update(probe::started).is_empty());
    // An extension can't restart the app without the user.
    cx.update(|cx| answers::expect(cx, "Restart to update?", "Cancel"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.native_command(updates::RESTART, &Value::Null, w, cx)
        })
        .unwrap();
    wait_for!(answered);
    assert_eq!(state(cx), "ready");
    run(cx, updates::RESTART);
    wait_for!(is("ready"));
    cx.update(probe::close);
    let started = cx.update(probe::started);
    assert!(started.len() == 1 && started[0].is_file(), "{started:?}");
    assert!(cx.update(|cx| probe::returned(cx)));

    // A build of the sources can't replace itself.
    cx.update(|cx| probe::begin(server.port, false, cx));
    run(cx, updates::CHECK);
    wait_for!(is("available for download"));
    draw(cx, "");
    assert!(cx.update(probe::opened).is_empty());
    run(cx, updates::INDICATOR);
    let opened = cx.update(probe::opened);
    assert!(
        opened.len() == 1 && opened[0].ends_with("/releases/tag/v99.1.0"),
        "{opened:?}"
    );
    assert_eq!(state(cx), "idle");

    // An old app says so once.
    let reminder = |app: &Workbench| {
        let notices = &app.notices.list;
        let id = notices.owned(Owner::Version)?;
        let notice = notices.get(id)?;
        let buttons = notice.buttons.iter().map(|button| button.label.to_string());
        Some((notice.text.raw.clone(), buttons.collect::<Vec<_>>()))
    };
    view.update(cx, |app, cx| app.probe_reminder(59, cx));
    assert_eq!(view.read_with(cx, |app, _| reminder(app)), None);
    view.update(cx, |app, cx| app.probe_reminder(75, cx));
    draw(cx, "update-reminder");
    let (text, buttons) = view.read_with(cx, |app, _| reminder(app)).unwrap();
    assert!(text.contains(" is 2 months old. "), "{text}");
    assert_eq!(buttons, ["Check for Updates", "Open Download Page"]);
    set(cx, "update.showOutdatedBuildReminder", json!(false));
    assert_eq!(view.read_with(cx, |app, _| reminder(app)), None);
    set(cx, "update.showOutdatedBuildReminder", json!(true));
    view.update(cx, |app, cx| app.probe_reminder(75, cx));
    assert_eq!(view.read_with(cx, |app, _| reminder(app)), None);

    // The page of this version, and more of the past.
    run(cx, updates::NOTES);
    let own = format!("Release Notes: {}", current());
    assert_eq!(view.read_with(cx, |app, _| title(app)), own);
    pause(cx).await;
    draw(cx, "release-notes");
    let left = |app: &Workbench| app.updates.page.as_ref().unwrap().left;
    let before = view.read_with(cx, |app, _| left(app));
    view.update(cx, |app, cx| app.more_release_notes(cx));
    draw(cx, "");
    let after = view.read_with(cx, |app, _| left(app));
    assert!(before > after, "{before} {after}");
    let close = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.close(app.active, w, cx))
            .unwrap();
        draw(cx, "");
    };
    close(cx);
    let updated = |cx: &mut AsyncApp, before: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.probe_updated(before, w, cx))
            .unwrap();
        draw(cx, "");
        view.read_with(cx, |app, _| title(app))
    };
    assert_eq!(updated(cx, "0.500.0"), own);
    close(cx);
    set(cx, "update.showReleaseNotes", json!(false));
    assert_eq!(updated(cx, "0.500.0"), "");
    set(cx, "update.showPostInstallInfo", json!(true));
    assert_eq!(updated(cx, "0.500.0"), "");
    pause(cx).await;
    draw(cx, "update-new-in");
    assert!(view.read_with(cx, |app, _| app.updates.info.is_some()));
    press(cx, "escape");
    assert!(view.read_with(cx, |app, _| app.updates.info.is_none()));
    let info = json!({
        "markdown": "",
        "title": "A new look",
        "badge": "New",
        "features": [
            { "icon": "$(symbol-color)", "title": "Colors", "description": "All of them are **new**." },
            { "icon": "zap", "title": "Speed", "description": "Everything is faster, `really`." }
        ],
        "buttons": [
            { "label": "Later", "commandId": "none", "style": "secondary" },
            { "label": "Look", "commandId": "update.showCurrentReleaseNotes" }
        ]
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_update_info(&info.to_string(), w, cx)
        })
        .unwrap();
    pause(cx).await;
    draw(cx, "update-info");
    let size = view
        .downgrade()
        .update_in(cx, |_, w, _| w.viewport_size())
        .unwrap();
    // Its last button, in the corner of the card.
    click(cx, f32::from(size.width) - 51., 224.);
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| title(app)), own);
    assert!(view.read_with(cx, |app, _| app.updates.info.is_none()));
    assert!(answers_done(cx));
    println!(
        "Verified new versions of the app from a local server: checks, broken downloads, the button in the title bar, the restart, metered connections, copies that were not installed, reminders and release notes."
    );
}

fn answers_done(cx: &mut AsyncApp) -> bool {
    cx.update(|cx| answers::done(cx))
}
