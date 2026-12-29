//! The list of terminal profiles: those of the settings, of an extension and
//! the other shells of the computer. An extension can have the usual one.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use crate::workbench::{quick_access::Button, terminals::profiles};
use gpui::{App, AsyncApp};
use std::fs;

const LIST: &str = "terminalProfile";

pub(in crate::workbench) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("listed");
    fs::create_dir_all(&base).unwrap();
    let shell = match cfg!(windows) {
        true => json!({"path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"]}),
        false => json!({"path": "/bin/sh"}),
    };
    let mut another = shell.clone();
    another["icon"] = json!("rocket");
    another["color"] = json!("terminal.ansiMagenta");
    another["env"] = json!({"LISTED": "yes"});
    let settings = json!({
        (profiles::key("defaultProfile")): "Plain",
        (profiles::key("profiles")): {"Plain": shell, "Another": another},
    });
    let profile = root.with_file_name("profile-list-profile");
    fs::create_dir(&profile).unwrap();
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/profile-fixture"),
        ],
        disable_extensions: false,
    }
}

pub(in crate::workbench) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($what:literal, $ready:expr) => {{
            for _ in 0..1000 {
                if view.read_with(cx, $ready) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
            }
            let shown = view.read_with(cx, |app, cx| (app.terminal_texts(cx), app.output.clone()));
            assert!(view.read_with(cx, $ready), "{}: {shown:?}", $what);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let type_text = |cx: &mut AsyncApp, text: &'static str| {
        let query = view.read_with(cx, |app, _| app.query.clone());
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                query.update(cx, |query, cx| query.set_value(text, w, cx))
            })
            .unwrap();
        view.update(cx, |app, cx| app.filter(cx));
        draw(cx, "");
    };
    let place = |app: &Workbench, title: &str| {
        let row = app.choices.iter().position(|row| row.title == title);
        row.unwrap_or_else(|| panic!("{title} is not in the list"))
    };
    let choose = |cx: &mut AsyncApp, title: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = place(app, title);
                app.choose(row, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let shows = |text: &'static str| {
        move |app: &Workbench, cx: &App| {
            let texts = app.terminal_texts(cx);
            texts.iter().any(|shown| shown.contains(text))
        }
    };
    let count = |count: usize| move |app: &Workbench, _: &App| app.terminals.panes.len() == count;

    wait_for!("the profiles of extensions", |app, _| {
        app.terminals.offers.len() == 2
    });
    run(cx, LIST);
    draw(cx, "profile-list");
    view.read_with(cx, |app, _| {
        let groups = app.choices.iter().filter_map(|row| {
            let group = row.group.as_deref()?;
            Some(format!("{group}: {}", row.title))
        });
        let groups = groups.collect::<Vec<_>>();
        // This computer can have no other shells.
        let first = ["profiles: Plain", "contributed: Process Profile"];
        assert_eq!(groups[..2], first, "{groups:?}");
        assert_eq!(app.selected, 0);
        let row = |title| &app.choices[place(app, title)];
        assert!(row("Plain").detail.starts_with("Default · "));
        assert!(row("Another").tint.is_some() && row("Virtual Profile").tint.is_some());
        assert!(app.choices.iter().all(|row| row.glyph.is_some()));
        assert_ne!(row("Another").glyph, row("Plain").glyph);
        // Only programs can go into the settings.
        let buttons = |title| app.quick_buttons(row(title)).len();
        assert_eq!((buttons("Another"), buttons("Virtual Profile")), (1, 0));
    });

    // The gear makes a new profile of the settings, with a name of its own.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let row = place(app, "Another");
            app.press_quick_button(row, Button::Profile, w, cx);
        })
        .unwrap();
    draw(cx, "profile-list-taken");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.query.read(cx).value(), "Another")
    });
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_some(), "the name is taken")
    });
    type_text(cx, "Mine");
    draw(cx, "profile-list-name");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_none());
        let all = &app.settings.user[key_of("profiles").as_str()];
        assert_eq!(all["Mine"]["path"], all["Another"]["path"]);
        assert_eq!(all["Mine"]["env"], json!({"LISTED": "yes"}));
        assert_eq!(all["Mine"]["args"], all["Another"]["args"]);
    });

    // Those of extensions start from the list too.
    run(cx, LIST);
    choose(cx, "Process Profile");
    wait_for!(
        "the program of an extension",
        shows("Profile process ready")
    );
    wait_for!("one terminal", count(1));

    // One of them can be the usual one.
    run(cx, profiles::SELECT);
    choose(cx, "Virtual Profile");
    let usual = key_of("defaultProfile");
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.user[usual.as_str()], "Virtual Profile");
        assert_eq!(app.terminals.panes.len(), 1);
        let offers = app.shell_offers();
        assert!(offers.iter().all(|(_, is_usual)| !is_usual), "{offers:?}");
    });
    run(cx, "terminalNew");
    wait_for!("a terminal of an extension", shows("Profile ready"));
    wait_for!("two terminals", count(2));
    run(cx, LIST);
    draw(cx, "profile-list-usual");
    view.read_with(cx, |app, _| {
        assert_eq!(app.selected, place(app, "Virtual Profile"));
        assert_eq!(app.choices[app.selected].detail, "Default");
    });
    key(cx, "escape");

    // The menu has all of them, also for a split.
    let action = offers::NewShell::Offered {
        id: "fixture.virtual".into(),
        owner: "gpui.profile-fixture".into(),
        editor: false,
        split: true,
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| app.start_offered(&action, w, cx))
        .unwrap();
    wait_for!("three terminals", count(3));
    view.read_with(cx, |app, _| {
        let groups = app.terminals.layout.groups.iter().map(|group| group.len());
        assert_eq!(groups.collect::<Vec<_>>(), [1, 2]);
    });

    println!(
        "Verified the list of terminal profiles: its groups and icons, a new profile of the settings, and terminals of extensions as the usual ones and beside others."
    );
}

fn key_of(name: &str) -> String {
    profiles::key(name)
}
