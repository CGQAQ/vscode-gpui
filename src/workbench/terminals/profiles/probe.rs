//! Exercise private shell launches with disposable user and workspace settings.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::{
    model::found::{Found, MORE},
    *,
};
use crate::workbench::smoke::answers;
use gpui::AsyncApp;
use std::{fs, sync::OnceLock};

pub(in crate::workbench) static PROFILE: OnceLock<PathBuf> = OnceLock::new();

/// New terminals get a shell that keeps no history. The folder is for the
/// settings of the user.
pub(in crate::workbench) fn plain_shell(profile: &Path) {
    let shell = match cfg!(windows) {
        true => json!({"path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"]}),
        false => json!({"path": "/bin/sh"}),
    };
    let settings = json!({(key("defaultProfile")): "Plain", (key("profiles")): {"Plain": shell}});
    fs::create_dir(profile).unwrap();
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    PROFILE.set(profile.to_owned()).unwrap();
}

fn command(tag: &str) -> Value {
    let (path, args) = start();
    json!({"path":path,"args":args,"env":{"GPUI_TARGET":tag}})
}

fn start() -> (String, Vec<&'static str>) {
    #[cfg(unix)]
    let (path, args) = (
        "/bin/sh".to_owned(),
        vec![
            "-c",
            "printf 'profile:%s:%s\\n' \"$GPUI_TARGET\" \"$GPUI_GLOBAL\"; case \"$PWD\" in */profile-peer) echo dir-peer;; */hello-world) echo dir-api;; esac; exec cat",
        ],
    );
    #[cfg(windows)]
    let (path, args) = (
        std::env::var("ComSpec").unwrap(),
        vec![
            "/D",
            "/Q",
            "/K",
            "echo profile:%GPUI_TARGET%:%GPUI_GLOBAL% & if exist peer.txt (echo dir-peer) else (echo dir-api)",
        ],
    );
    (path, args)
}

pub(in crate::workbench) fn launch(root: &Path, file: &Path) -> Launch {
    let profile = root.with_file_name("profile-probe");
    fs::create_dir_all(&profile).unwrap();
    let settings = json!({
        "other":42,
        (key("profiles")):{"Private A":command("alpha"),"Private B":command("beta")},
        (key("env")):{"GPUI_GLOBAL":"base","GPUI_TARGET":"overridden"}
    });
    fs::write(
        profile.join("settings.json"),
        format!("// Keep this line\n{settings}\n"),
    )
    .unwrap();
    PROFILE.set(profile).unwrap();

    let peer = root.with_file_name("profile-peer");
    fs::create_dir_all(&peer).unwrap();
    fs::write(peer.join("peer.txt"), "").unwrap();
    let path = root.with_file_name("Profiles.code-workspace");
    let local = json!({
        "folders":[{"path":"hello-world","name":"API"},{"path":"profile-peer","name":"Peer"}],
        "settings":{
            (key("defaultProfile")):"Workspace Only",
            (key("profiles")):{"Workspace Only":command("wrong"),"Private A":command("wrong")},
            (key("env")):{"GPUI_GLOBAL":"wrong"}
        }
    });
    fs::write(&path, local.to_string()).unwrap();
    Launch::from_args([
        "--disable-extensions".into(),
        path.into_os_string(),
        file.to_owned().into_os_string(),
    ])
    .unwrap()
}

async fn ready(view: &Entity<Workbench>, cx: &mut AsyncApp, tag: &str, folder: &str) {
    for _ in 0..160 {
        if view.read_with(cx, |app, cx| {
            app.active_terminal().is_some_and(|t| {
                let t = t.read(cx);
                let text = t.contents();
                t.pid().is_some()
                    && text.contains(&format!("profile:{tag}:base"))
                    && text.contains(folder)
            })
        }) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(30))
            .await;
    }
    panic!("Expected private shell {tag} in {folder}");
}

pub(in crate::workbench) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    stroke: impl Fn(&mut AsyncApp, &'static str),
) {
    let open = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let choose = |cx: &mut AsyncApp, title: &str| {
        let (current, target) = view.read_with(cx, |app, _| {
            let target = app
                .choices
                .iter()
                .position(|row| row.title == title)
                .expect("Missing profile or folder");
            (app.selected, target)
        });
        for _ in 0..target.abs_diff(current) {
            stroke(cx, if target > current { "down" } else { "up" });
        }
        stroke(cx, "enter");
    };
    open(cx, SELECT);
    view.read_with(cx, |app, _| {
        assert!(app.trust.trusted);
        assert!(!app.choices.iter().any(|r| r.title == "Workspace Only"));
    });
    stroke(cx, "escape");
    view.read_with(cx, |app, _| {
        assert!(app.terminals.panes.is_empty() && app.picker.is_none())
    });
    open(cx, SELECT);
    draw(cx, "terminal-user-profiles");
    choose(cx, "Private A");
    let path = PROFILE.get().unwrap().join("settings.json");
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("// Keep this line")
    );
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.user[key("defaultProfile")], "Private A");
        assert_eq!(app.settings.user["other"], 42);
        assert!(app.terminals.panes.is_empty());
    });

    open(cx, "terminalNew");
    choose(cx, "Peer");
    draw(cx, "");
    ready(view, cx, "alpha", "dir-peer").await;
    draw(cx, "terminal-profile-peer");
    open(cx, "terminalProfile");
    choose(cx, "Private B");
    choose(cx, "API");
    draw(cx, "");
    ready(view, cx, "beta", "dir-api").await;
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.user[key("defaultProfile")], "Private A");
        assert_eq!(app.terminals.panes.len(), 2);
        assert!(
            app.terminals
                .panes
                .values()
                .any(|p| p.face.label.detail == "hello-world")
        );
    });
    // Restart and profile confirmation both re-read the literal launch data.
    let mut user = settings::read(&path, json!({})).unwrap();
    user[key("profiles")]["Private B"] = command("changed");
    fs::write(&path, user.to_string()).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let id = "workbench.action.terminal.relaunch";
            app.run_terminal_command(id, &Value::Null, w, cx)
        })
        .unwrap();
    view.read_with(cx, |app, _| {
        assert!(
            app.output
                .iter()
                .any(|s| s.contains("Terminal restart cancelled"))
        )
    });

    open(cx, "terminalProfile");
    choose(cx, "Private B");
    user[key("profiles")]["Private B"] = Value::Null;
    fs::write(&path, user.to_string()).unwrap();
    choose(cx, "API");
    view.read_with(cx, |app, _| {
        assert_eq!(app.terminals.panes.len(), 2);
        assert!(
            app.output
                .iter()
                .any(|s| s.contains("Terminal profile unavailable"))
        );
    });

    // Others can change this one, so it starts only after a question.
    let (path, args) = start();
    let question = format!(
        "This terminal profile uses a potentially unsafe path that can be modified by another user: \"{path}\". Are you sure you want to use it?"
    );
    *MORE.lock().unwrap() = Some(Found {
        name: "Open Shell".into(),
        paths: vec![path.into()],
        args,
        env: Some(("GPUI_TARGET", "open")),
        needs: None,
        is_open: true,
        is_extra: true,
    });
    view.read_with(cx, |app, _| {
        let offers = app.shell_offers();
        let is_offered = |name| offers.iter().any(|(own, _)| own.as_deref() == Some(name));
        assert!(is_offered("Private A") && !is_offered("Open Shell"));
    });
    cx.update(answers::install);
    for answer in ["Cancel", "Yes"] {
        cx.update(|cx| answers::expect(cx, &question, answer));
        open(cx, "terminalProfile");
        choose(cx, "Open Shell");
        assert!(cx.update(|cx| answers::done(cx)));
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        view.read_with(cx, |app, _| {
            assert_eq!(app.picker.is_some(), answer == "Yes");
            assert_eq!(app.terminals.panes.len(), 2);
        });
    }
    draw(cx, "terminal-profile-folder");
    choose(cx, "Peer");
    draw(cx, "");
    ready(view, cx, "open", "dir-peer").await;
    println!(
        "Verified user-only private shell profiles, keyboard selection, saved default, working directories, environments and stale launch rejection."
    );
}
