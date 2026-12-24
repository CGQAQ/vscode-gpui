//! Git asks for messages in an editor, and for names, passwords and
//! fingerprints above it. No server and no real password is part of this.
use super::{answers, terminals::profiles, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::git_fixture::{run, start, write};
use std::process::Child;

const SECRET: &str = "correct-horse-7";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("asking");
    fs::create_dir(&base).unwrap();
    run(&base, &["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
    ] {
        run(&base, &["config", name, value]);
    }
    write(&base, "one\n");
    fs::write(base.join("file"), "two\n").unwrap();
    run(&base, &["add", "--all"]);
    // A shell that is the same on each computer.
    let profile = root.with_file_name("asking-profile");
    fs::create_dir(&profile).unwrap();
    #[cfg(windows)]
    let shell = json!({"path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"]});
    #[cfg(unix)]
    let shell = json!({"path": "/bin/sh"});
    let settings = json!({
        (profiles::key("defaultProfile")): "Fixture",
        (profiles::key("profiles")): {"Fixture": shell},
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

/// Whether any file of this window has the text.
fn is_written(folder: &Path, text: &str) -> bool {
    let entries = folder.read_dir().into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).any(|path| {
        if path.is_dir() {
            return is_written(&path, text);
        }
        let bytes = fs::read(&path).unwrap_or_default();
        let has = bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes());
        if has {
            println!("{} has it.", path.display());
        }
        has
    })
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    cx.update(answers::install);
    let base = workspace::canonicalize(root.with_file_name("asking")).unwrap();
    let git = |args: &[&str]| run(&base, args);
    let last = || git(&["log", "-1", "--format=%B"]);
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    macro_rules! done {
        () => {
            wait_for!(|app: &Workbench, cx: &App| app.git_update.is_none() && answers::done(cx))
        };
    }
    // Wait for a question, type, and press Enter.
    macro_rules! answer {
        ($placeholder:expr, $prompt:expr, $secret:expr, $text:expr, $picture:expr) => {{
            wait_for!(|app: &Workbench, _: &App| {
                app.picker
                    .as_ref()
                    .is_some_and(|p| p.prompt() == $placeholder)
            });
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let options = &app.picker.as_ref().unwrap().input().unwrap().options;
                    assert_eq!(options.prompt.as_deref(), $prompt);
                    assert_eq!(options.password, $secret);
                    let query = app.query.clone();
                    query.update(cx, |query, cx| query.replace_all($text, w, cx));
                })
                .unwrap();
            draw(cx, $picture);
            key(cx, "enter");
            draw(cx, "");
        }};
    }
    // Let the window go on until this Git has ended.
    macro_rules! ended {
        ($child:expr) => {{
            let mut child: Child = $child;
            let mut left = 200;
            while child.try_wait().unwrap().is_none() {
                left -= 1;
                assert!(left > 0, "Git has not ended.");
                draw(cx, "");
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            let output = child.wait_with_output().unwrap();
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
            (output.status.success(), stdout, stderr)
        }};
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let toast = |cx: &mut AsyncApp| {
        let toast = view.update(cx, |app, _| app.toast.take());
        toast.map(|(_, text)| text).unwrap_or_default()
    };
    let shown = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc)?;
        let path = doc.path.as_ref()?;
        path.ends_with(".git/COMMIT_EDITMSG")
            .then(|| doc.text.to_string())
    };
    let begin = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |state, cx| {
                    state.set_selected_range(0..0, cx);
                    state.insert(text, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };

    // A commit without a message opens an editor.
    wait_for!(|app: &Workbench, _: &App| app.host.is_some());
    wait_for!(|_: &Workbench, _: &App| {
        let modes = document::languages::list();
        modes.iter().any(|mode| mode.id == "git-commit")
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.git.branch == "main" && app.git.changes.iter().any(|change| change.staged)
    });
    command(cx, "workbench.view.scm");
    command(cx, "git.commit");
    wait_for!(|app: &Workbench, _: &App| {
        shown(app).is_some_and(|text| text.contains("# Please enter the commit message"))
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active].doc().unwrap().language() == "git-commit"
    });
    view.read_with(cx, |app, _| {
        assert!(app.edits_message() && app.git_helpers.is_editing());
        assert!(app.git_update.is_some());
    });
    begin(cx, "Say two\n\nWith a reason.\n");
    for _ in 0..10 {
        draw(cx, "");
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    draw(cx, "git-asking-message");
    command(cx, "git.stash");
    assert_eq!(toast(cx), "Finish the commit message first.");
    // The list still shows what happens to the files.
    fs::write(base.join("new"), "new\n").unwrap();
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);
    fs::remove_file(base.join("new")).unwrap();
    command(cx, "git.commitMessageAccept");
    done!();
    assert_eq!(last(), "Say two\n\nWith a reason.");
    view.read_with(cx, |app, _| {
        assert!(shown(app).is_none() && !app.git_helpers.is_editing());
    });

    // The changes stand below the message, and nothing happens without one.
    set(cx, "git.verboseCommit", json!(true));
    command(cx, "git.commitAmend");
    wait_for!(|app: &Workbench, _: &App| {
        shown(app).is_some_and(|text| text.starts_with("Say two") && text.contains("\n+two"))
    });
    command(cx, "git.commitMessageDiscard");
    done!();
    assert_eq!(
        toast(cx),
        "Commit operation was cancelled due to empty commit message."
    );
    assert_eq!(last(), "Say two\n\nWith a reason.");

    // A tab that somebody saves and closes is as good as the button.
    command(cx, "git.commitAmend");
    wait_for!(|app: &Workbench, _: &App| shown(app).is_some());
    begin(cx, "Better: ");
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| app.tabs.iter().all(|tab| !tab.dirty()));
    key(cx, "cmd-w");
    done!();
    assert_eq!(last(), "Better: Say two\n\nWith a reason.");

    // Terminals ask for passwords here at first, but not for messages.
    let env = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.git_env_of_terminal(w, cx))
            .unwrap()
    };
    let has = |env: &[(&str, String)], name: &str| env.iter().any(|(key, _)| *key == name);
    let usual = env(cx);
    assert!(has(&usual, "GIT_ASKPASS"));
    assert!(!has(&usual, "GIT_EDITOR") && !has(&usual, "SSH_ASKPASS"));
    set(cx, "git.terminalGitEditor", json!(true));
    let with_editor = env(cx);
    assert!(has(&with_editor, "GIT_EDITOR"));
    let commit = start(&base, with_editor.clone(), &["commit", "--allow-empty"], "");
    wait_for!(|app: &Workbench, _: &App| shown(app).is_some());
    begin(cx, "From a terminal");
    command(cx, "git.commitMessageAccept");
    let (ok, _, stderr) = ended!(commit);
    assert!(ok, "{stderr}");
    assert_eq!(last(), "From a terminal");

    // A real shell has the names too.
    command(cx, "terminalNew");
    wait_for!(|app: &Workbench, _: &App| app.active_terminal().is_some());
    let shell = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let line = if cfg!(windows) {
        "echo [%GIT_ASKPASS%]\r"
    } else {
        "echo [$GIT_ASKPASS]\r"
    };
    shell.update(cx, |term, cx| term.send_text(line.into(), cx));
    wait_for!(|_: &Workbench, cx: &App| {
        let text = shell.read(cx).contents().replace('\n', "");
        text.contains("/git/askpass.sh]")
    });
    command(cx, "workbench.action.terminal.killAll");

    // A name, and then a password that nobody sees.
    let host = "protocol=https\nhost=example.invalid\n\n";
    let fill =
        |env: &[(&'static str, String)]| start(&base, env.to_vec(), &["credential", "fill"], host);
    let prompt = Some("Git: https://example.invalid");
    let login = fill(&usual);
    answer!("Username", prompt, false, "me", "git-asking-name");
    let prompt = Some("Git: https://me@example.invalid");
    answer!("Password", prompt, true, SECRET, "git-asking-password");
    let (ok, stdout, stderr) = ended!(login);
    assert!(ok, "{stderr}");
    assert!(stdout.contains("username=me\n"), "{stdout}");
    assert!(stdout.contains(&format!("password={SECRET}\n")));
    view.read_with(cx, |app, cx| {
        assert_eq!(app.query.read(cx).value(), "");
        assert!(app.output.iter().all(|line| !line.contains(SECRET)));
    });

    // Escape is an answer as well.
    let login = fill(&usual);
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    key(cx, "escape");
    let (ok, stdout, _) = ended!(login);
    assert!(!ok && stdout.is_empty(), "{stdout}");

    // The question goes with the Git that has asked.
    let mut login = fill(&usual);
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    login.kill().unwrap();
    login.wait().unwrap();
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());

    // SSH starts its own program for the same. An alias stands in for it.
    let asks_ssh = view
        .downgrade()
        .update_in(cx, |app, w, cx| app.git_env(w, cx))
        .unwrap();
    assert!(has(&asks_ssh, "SSH_ASKPASS") && has(&asks_ssh, "GIT_EDITOR"));
    let ssh = |prompt: &str| {
        let alias = "alias.ask=!f() { \"$SSH_ASKPASS\" \"$1\"; }; f";
        start(&base, asks_ssh.clone(), &["-c", alias, "ask", prompt], "")
    };
    let passphrase = ssh("Enter passphrase for key '/c/Users/me/.ssh/id_ed25519': ");
    let prompt = Some("SSH Key: /c/Users/me/.ssh/id_ed25519");
    answer!("Passphrase", prompt, true, SECRET, "");
    let (ok, stdout, stderr) = ended!(passphrase);
    assert!(ok, "{stderr}");
    assert_eq!(stdout.trim_end(), SECRET);
    let trust = ssh(
        "The authenticity of host 'example.invalid (192.0.2.1)' can't be established.\nED25519 key fingerprint is SHA256:abc/def.\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ",
    );
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "git-asking-trust");
    key(cx, "down");
    key(cx, "enter");
    let (_, stdout, _) = ended!(trust);
    assert_eq!(stdout.trim_end(), "no");

    // The settings decide who asks.
    set(cx, "git.useIntegratedAskPass", json!(false));
    assert!(!has(&env(cx), "GIT_ASKPASS"));
    set(cx, "git.useEditorAsCommitInput", json!(false));
    assert!(env(cx).is_empty());

    assert!(!is_written(root.parent().unwrap(), SECRET));

    println!(
        "Verified commit messages in an editor, also for a terminal, names and passwords that Git asks for, and the trust in a server."
    );
}
