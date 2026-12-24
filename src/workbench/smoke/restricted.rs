//! The bar of Restricted Mode, and what a connection that costs by volume
//! changes in the window.
use super::*;
use crate::workbench::{developer::tool::Kind, metered, parts::banner};
use gpui::AsyncApp;
use picker::Picker;

pub(super) fn launch(root: &Path) -> Launch {
    arrange_probe::launch(root)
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
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &'static str, value: Value| {
        view.update(cx, |app, cx| app.set_preference(false, name, value, cx));
        draw(cx, "");
    };
    let trust = |cx: &mut AsyncApp, trusted: bool| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.set_trust(trusted, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let at = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                let bar = &app.parts.banner;
                (bar.focus.is_focused(w), bar.at.clone().unwrap_or_default())
            })
            .unwrap()
    };
    let shown = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.banner_shown());
    let width = view
        .downgrade()
        .update_in(cx, |_, w, _| f32::from(w.viewport_size().width))
        .unwrap();
    cx.update(answers::install);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.arrange"));
    assert!(!shown(cx));

    // The keys go through the bar and out of it again.
    trust(cx, false);
    assert!(shown(cx));
    draw(cx, "restricted-bar");
    run(cx, banner::SHOW);
    assert_eq!(at(cx), (true, "".into()));
    for (name, item) in [
        ("right", "banner-manage"),
        ("down", "banner-help"),
        ("right", "banner-close"),
        ("right", "banner-manage"),
        ("left", "banner-close"),
        ("up", "banner-help"),
        ("escape", ""),
    ] {
        press(cx, name);
        assert_eq!(at(cx), (true, item.into()), "{name}");
    }
    press(cx, "right");
    draw(cx, "restricted-link");
    press(cx, "escape");
    press(cx, "escape");
    assert!(!at(cx).0);

    // Closed means closed, unless the setting says something else.
    click(cx, width - 20., 48.);
    draw(cx, "restricted-closed");
    assert!(!shown(cx));
    run(cx, banner::SHOW);
    assert!(!at(cx).0);
    trust(cx, true);
    trust(cx, false);
    assert!(!shown(cx));
    set(cx, banner::SETTING, json!("always"));
    assert!(shown(cx));
    set(cx, banner::SETTING, json!("never"));
    assert!(!shown(cx));
    set(cx, banner::SETTING, json!("always"));

    // An earlier answer counts at the next start, unless the user's settings
    // want the question again.
    let question = "Do you trust the authors of this workspace?";
    let start = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.init_trust(w, cx))
            .unwrap();
        draw(cx, "");
    };
    start(cx);
    cx.update(|cx| {
        let settings = json!({"security.workspace.trust.startupPrompt": "always"});
        let dir = recent::profile(cx).unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
        answers::expect(cx, question, "Restricted Mode");
    });
    start(cx);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    draw(cx, "");
    assert!(shown(cx));
    cx.update(|cx| answers::expect(cx, question, "Trust Workspace"));
    start(cx);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && app.trust.trusted);
    trust(cx, false);
    // Manage opens the page, where Ctrl+Enter is the answer.
    run(cx, banner::SHOW);
    press(cx, "right");
    press(cx, "enter");
    assert!(view.read_with(cx, |app, _| app.tool_shown(Kind::Trust)));
    press(cx, "cmd-enter");
    assert!(view.read_with(cx, |app, _| app.trust.trusted));
    run(cx, "close");
    assert!(!shown(cx) && !at(cx).0);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.arrange"));

    // The system says that the connection costs by volume.
    let paused = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let item = app.parts.status.ids().iter().any(|id| id == "metered");
            assert_eq!(app.is_metered(), item);
            item
        })
    };
    let choose = |cx: &mut AsyncApp, current: &str, keys: &[&'static str]| {
        run(cx, metered::CONFIGURE);
        view.read_with(cx, |app, _| {
            assert!(matches!(app.picker, Some(Picker::Metered(_))));
            let titles: Vec<_> = app.choices.iter().map(|row| row.title.as_str()).collect();
            assert_eq!(titles, ["Auto", "On", "Off"]);
            assert_eq!(titles[app.selected], current);
        });
        draw(cx, "metered-list");
        for name in keys {
            press(cx, name);
        }
    };
    assert!(!paused(cx));
    view.update(cx, |app, cx| app.simulate_metered(true, cx));
    draw(cx, "metered-item");
    assert!(paused(cx));
    choose(cx, "Auto", &["up", "enter"]);
    assert!(!paused(cx));
    choose(cx, "Off", &["up", "enter"]);
    assert!(paused(cx));
    view.update(cx, |app, cx| app.simulate_metered(false, cx));
    draw(cx, "");
    assert!(paused(cx));
    choose(cx, "On", &["up", "enter"]);
    assert!(!paused(cx));
    println!(
        "Verified the bar of a window in Restricted Mode with its links, keys and setting, and a metered connection with its list, its setting and its item in the status bar."
    );
}
