//! Git of a folder on "another computer" runs there. Its hooks say so, and
//! what it asks comes to this window.
use super::{answers, pairs_probe::editor, *};
use crate::{
    remote,
    workbench::{distant::Reach, notices::model::Owner},
};
use gpui::AsyncApp;
use source_control::{changes::*, git_fixture::run, merge};

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\n";
const SECRET: &str = "correct-horse-7";
/// Git tells its hooks where it runs.
const WHERE: &str =
    "#!/bin/sh\necho \"$CODE_GPUI_SIDE\" >> \"$(git rev-parse --git-common-dir)/side\"\n";
const ASK: &str = "#!/bin/sh\nprintf 'protocol=https\\nhost=example.invalid\\n\\n' | git credential fill > \"$(git rev-parse --git-common-dir)/login\"\n";

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let there = there.join("files");
    let path = there.to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+managed", &path).unwrap(), there)
}

fn hook(there: &Path, name: &str, text: &str) {
    let path = there.join(".git/hooks").join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Restricted Mode");
    let (folder, there) = folder();
    let origin = there.with_file_name("origin.git");
    for path in [&there, &origin] {
        fs::create_dir_all(path).unwrap();
    }
    run(&origin, &["init", "--bare", "--template=", "-b", "main"]);
    run(&there, &["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("credential.helper", ""),
        ("user.name", "Far"),
        ("user.email", "far@example.invalid"),
        ("remote.origin.url", "../origin.git"),
        ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"),
    ] {
        run(&there, &["config", name, value]);
    }
    for name in ["notes.txt", "other.txt"] {
        fs::write(there.join(name), TEXT).unwrap();
    }
    // The server for the tests writes it, too.
    fs::write(there.join("side.txt"), "there\n").unwrap();
    run(&there, &["add", "--all"]);
    run(&there, &["commit", "-m", "First"]);
    run(&there, &["checkout", "-b", "side"]);
    fs::write(there.join("other.txt"), TEXT.replace("three", "side")).unwrap();
    run(&there, &["commit", "-am", "Aside"]);
    run(&there, &["checkout", "main"]);
    fs::write(there.join("notes.txt"), TEXT.replace("two", "2")).unwrap();
    fs::write(there.join("new.txt"), "new\n").unwrap();
    hook(&there, "pre-commit", WHERE);
    hook(&there, "pre-push", ASK);
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test");
    let own = there.with_file_name("server/extensions/fixture.git-api-1.0.0");
    fs::create_dir_all(&own).unwrap();
    for name in ["package.json", "extension.cjs"] {
        fs::copy(tests.join("git-api-fixture").join(name), own.join(name)).unwrap();
    }
    let finder = tests.join("remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![finder],
        disable_extensions: false,
    }
}

/// The names of the groups in capitals, and the files below them.
fn listed(app: &Workbench) -> Vec<String> {
    let text = |row: &Row| match &row.key {
        Key::Group(group) => app.change_group(*group).0.to_uppercase(),
        Key::Repository | Key::Folder(..) => row.names.clone(),
        Key::Message(_) => "message".into(),
        Key::File(_, path) => path.file_name().unwrap().to_string_lossy().into_owned(),
    };
    app.changes.rows.iter().map(text).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let (folder, there) = &folder();
    let git = |args: &[&str]| run(there, args);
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
    macro_rules! rows {
        ($rows:expr) => {{
            let rows = $rows;
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, |app, _| listed(app) == rows) {
                    break;
                }
                let pause = cx.background_executor().timer(Duration::from_millis(40));
                pause.await;
            }
            view.read_with(cx, |app, _| {
                assert_eq!(listed(app), rows, "{:?} {:?}", app.git.changes, app.output)
            });
        }};
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &'static str| {
        for name in keys.split(' ') {
            key(cx, name);
            draw(cx, "");
        }
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = folder.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
    };
    let show = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_side(Sidebar::Git, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let trust = |cx: &mut AsyncApp, trusted: bool| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.set_trust(trusted, w, cx))
            .unwrap();
    };
    // Fill the field of a question above the editor.
    macro_rules! answer {
        ($prompt:expr, $text:expr, $picture:expr) => {{
            wait_for!(|app: &Workbench, _: &App| {
                app.picker.as_ref().is_some_and(|p| p.prompt() == $prompt)
            });
            draw(cx, $picture);
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let query = app.query.clone();
                    query.update(cx, |query, cx| query.replace_all($text, w, cx));
                })
                .unwrap();
            draw(cx, "");
            key(cx, "enter");
            draw(cx, "");
        }};
    }
    let title = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.map(|doc| doc.title.clone())
    };

    // Without trust nothing runs over there.
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    show(cx);
    draw(cx, "remote-git-restricted");
    view.read_with(cx, |app, _| {
        assert!(!app.git_may_run() && app.git.branch.is_empty());
        assert!(app.repositories.all.is_empty());
    });

    trust(cx, true);
    rows!(["CHANGES", "new.txt", "notes.txt"]);
    view.read_with(cx, |app, _| assert_eq!(app.git.branch, "main"));

    // The editor knows what is different, and who wrote the rest.
    open(cx, "notes.txt");
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("notes.txt"));
    let file = folder.join("notes.txt");
    wait_for!(|app: &Workbench, _: &App| {
        let session = app.gutters.of(&file);
        session.is_some_and(|s| !s.stale && s.marks.len() == 1)
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.blame
            .status
            .as_deref()
            .is_some_and(|text| text.contains("Synthetic"))
    });
    draw(cx, "remote-git-changes");

    // Somebody changes a file over there.
    fs::write(there.join("late.txt"), "late\n").unwrap();
    rows!(["CHANGES", "late.txt", "new.txt", "notes.txt"]);
    fs::remove_file(there.join("late.txt")).unwrap();
    rows!(["CHANGES", "new.txt", "notes.txt"]);

    // A comparison follows what is staged.
    command(cx, "git.openChange");
    wait_for!(|app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(..))));
    draw(cx, "remote-git-comparison");
    command(cx, "git.stageChange");
    done!();
    rows!(["STAGED CHANGES", "notes.txt", "CHANGES", "new.txt"]);
    assert_eq!(git(&["diff", "--cached", "--name-only"]), "notes.txt");
    command(cx, NEXT_INPUT);
    press(cx, "s e c o n d cmd-enter");
    done!();
    rows!(["CHANGES", "new.txt"]);
    assert_eq!(git(&["log", "-1", "--format=%s"]), "second");
    let side = || fs::read_to_string(there.join(".git/side")).unwrap();
    assert_eq!(side(), "there\n");

    // Without a message Git opens an editor, here and not there.
    open(cx, "new.txt");
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("new.txt"));
    command(cx, "git.stage");
    done!();
    command(cx, "git.commit");
    wait_for!(|app: &Workbench, _: &App| {
        app.edits_message() && title(app).as_deref() == Some("COMMIT_EDITMSG")
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = editor(app).clone();
            editor.update(cx, |state, cx| {
                state.set_selected_range(0..0, cx);
                state.insert("Third\n\nWith a reason.\n", w, cx);
            });
        })
        .unwrap();
    draw(cx, "remote-git-message");
    command(cx, "git.commitMessageAccept");
    done!();
    wait_for!(|app: &Workbench, _: &App| listed(app).is_empty());
    assert_eq!(
        git(&["log", "-1", "--format=%B"]),
        "Third\n\nWith a reason."
    );
    assert_eq!(side(), "there\nthere\n");

    // Its program asks for a name and a password in this window.
    let question =
        "The branch \"main\" has no remote branch. Would you like to publish this branch?";
    cx.update(|cx| answers::expect(cx, question, "OK"));
    command(cx, "git.push");
    answer!("Username", "far", "remote-git-name");
    answer!("Password", SECRET, "remote-git-password");
    done!();
    let login = fs::read_to_string(there.join(".git/login")).unwrap();
    assert!(
        login.contains(&format!("username=far\npassword={SECRET}")),
        "{login}"
    );
    let pushed = run(
        &there.with_file_name("origin.git"),
        &["log", "-1", "--format=%s", "main"],
    );
    assert_eq!(pushed, "Third");

    // History of the file and of the branch.
    open(cx, "notes.txt");
    wait_for!(|app: &Workbench, _: &App| title(app).as_deref() == Some("notes.txt"));
    command(cx, "timeline.focus");
    wait_for!(|app: &Workbench, _: &App| !app.timeline.loading() && app.timeline.rows.len() == 2);
    draw(cx, "remote-git-timeline");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_timeline_item(app.timeline.version, 0, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Diff(editor, _)) if editor.title.contains("notes.txt"))
    });

    // Without a line nothing runs here instead. The next one brings news.
    view.read_with(cx, |app, _| app.execute("remote-test.cut"));
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() != Reach::Here);
    let commits = || git(&["rev-list", "--count", "HEAD"]);
    fs::write(there.join("other.txt"), TEXT.replace("three", "3")).unwrap();
    command(cx, "git.stageAll");
    let said = |app: &Workbench, words: &str| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.raw.contains(words))
    };
    view.read_with(cx, |app, _| {
        assert!(said(app, "Waiting for Git on "));
        assert_eq!(app.git.branch, "main");
    });
    draw(cx, "remote-git-cut");
    let told = |app: &Workbench| {
        let id = app.notices.list.owned(Owner::Connection)?;
        Some((id, app.notices.list.get(id)?.text.raw.to_string()))
    };
    wait_for!(|app: &Workbench, _: &App| {
        told(app).is_some_and(|(_, text)| text.starts_with("Attempting to reconnect in "))
    });
    view.read_with(cx, |app, _| app.execute("remote-test.mend"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let (id, _) = told(app).unwrap();
            let buttons = &app.notices.list.get(id).unwrap().buttons;
            let ix = buttons.iter().position(|b| b.label == "Reconnect Now");
            app.press_notice(id, ix.unwrap(), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    show(cx);
    rows!(["CHANGES", "other.txt"]);
    assert_eq!(commits(), "3");

    // A merge stops, and its editor settles it.
    git(&["commit", "-am", "Fourth"]);
    wait_for!(|app: &Workbench, _: &App| listed(app).is_empty());
    command(cx, "git.merge");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    press(cx, "s i d e enter");
    done!();
    wait_for!(|app: &Workbench, _: &App| app.git.changes.iter().any(|change| change.conflict));
    command(cx, merge::OPEN);
    wait_for!(|app: &Workbench, _: &App| app.active_merge().is_some());
    draw(cx, "remote-git-merge");
    command(cx, merge::INCOMING);
    cx.update(|cx| answers::expect(cx, "Complete this file's merge?", "Save and Stage"));
    command(cx, merge::ACCEPT);
    done!();
    wait_for!(|app: &Workbench, _: &App| app.active_merge().is_none());
    let text = fs::read_to_string(there.join("other.txt")).unwrap();
    assert_eq!(text, TEXT.replace("three", "side"));
    assert_eq!(git(&["ls-files", "-u"]), "");

    // Two files over there, side by side.
    let [left, right] = ["notes.txt", "other.txt"].map(|name| folder.join(name));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.compare_files(left, right, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| match app.front_tab() {
        Some(Tab::Diff(diff, _)) => diff.title == "notes.txt ↔ other.txt",
        _ => false,
    });
    draw(cx, "remote-git-files");

    // An extension over there uses the API, and the window follows.
    let mut count = 0;
    macro_rules! js {
        ($source:expr) => {{
            count += 1;
            let file = there.with_file_name(format!("answer-{count}.json"));
            let args = json!([$source, null, file]);
            view.read_with(cx, |app, _| {
                app.send(json!({"type": "command", "id": "fixture.git.run", "args": args}));
            });
            for _ in 0..400 {
                draw(cx, "");
                if file.is_file() {
                    break;
                }
                let pause = cx.background_executor().timer(Duration::from_millis(40));
                pause.await;
            }
            let said = || view.read_with(cx, |app, _| format!("{:?}", app.output));
            let answer = fs::read(&file).unwrap_or_else(|_| panic!("{} {}", $source, said()));
            serde_json::from_slice::<Value>(&answer).unwrap()
        }};
    }
    let state = js!("async ({ api, kept, vscode }) => {
            const [{ uri }] = vscode.workspace.workspaceFolders;
            const { state } = kept.repository = await api.openRepository(uri);
            api.registerPushErrorHandler({ handlePushError: async () => false });
            const names = state.indexChanges.map(({ uri }) => uri.path.split('/').pop());
            return [process.env.CODE_GPUI_SIDE, api.repositories.length, state.HEAD.name, names];
        }");
    assert_eq!(state, json!(["there", 1, "main", ["other.txt"]]));
    wait_for!(|app: &Workbench, _: &App| app.git_api.offer.push_errors);
    assert_eq!(
        js!("({ kept }) => kept.repository.commit('By an extension')"),
        Value::Null
    );
    wait_for!(|app: &Workbench, _: &App| listed(app).is_empty());
    assert_eq!(
        git(&["log", "-1", "--format=%s %an"]),
        "By an extension Far"
    );
    assert_eq!(side(), "there\nthere\nthere\n");

    trust(cx, false);
    wait_for!(|app: &Workbench, _: &App| !app.git_may_run() && app.git.branch.is_empty());
    println!(
        "Verified Git on another computer: changes, blame and history of files, staging, commits with a message from an editor, a password, a conflict, a lost connection, an extension with the API of Git, and nothing without trust."
    );
}
