//! An extension uses Git through the API of VS Code, and adds to what the
//! window does: logins, rules for branches, commands and ways to publish.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    api::AfterCommit,
    git_fixture::{run, seed, start, write},
};

const SECRET: &str = "correct-horse-8";

pub(super) fn launch(root: &Path) -> Launch {
    let (own, ..) = seed(root.parent().unwrap());
    for (name, value) in [("core.autocrlf", "false"), ("commit.gpgsign", "false")] {
        run(&own, &["config", name, value]);
    }
    Launch {
        project: workspace::Project::open(vec![own]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/git-api-fixture"),
        ],
    }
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
    let base = workspace::canonicalize(root.parent().unwrap()).unwrap();
    let [own, peer, remote] = ["first", "other", "bare.git"].map(|name| base.join(name));
    let git = |args: &[&str]| run(&own, args);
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
    let mut count = 0;
    // Run this in the extension, and say what comes out.
    macro_rules! js {
        ($source:expr, $args:expr) => {{
            count += 1;
            let file = base.join(format!("answer-{count}.json"));
            let args = json!([$source, $args, file]);
            view.read_with(cx, |app, _| {
                app.send(json!({"type": "command", "id": "fixture.git.run", "args": args}));
            });
            let mut left = 400;
            while !file.is_file() {
                left -= 1;
                assert!(left > 0, "The extension does not answer: {}", $source);
                draw(cx, "");
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            let value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert!(value.get("failed").is_none(), "{value}");
            value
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
    let message = |app: &Workbench, cx: &App| app.git_commit.input.read(cx).value().to_string();
    let last = || git(&["log", "-1", "--format=%s"]);

    // An extension stages, writes the message of the window, and commits.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.git-api"));
    wait_for!(|app: &Workbench, _: &App| app.git.branch == "main");
    key(cx, "ctrl-shift-g");
    draw(cx, "");
    fs::write(own.join("file"), "by an extension\n").unwrap();
    let state = js!(
        "async ({ api, uri, kept, args }) => {
            const r = kept.repository = await api.openRepository(uri(args));
            await r.status();
            const before = r.state.workingTreeChanges.length;
            await r.add([args + '/file']);
            r.inputBox.value = 'From an extension';
            return [r.state.HEAD.name, r.state.HEAD.upstream.name, before, r.state.indexChanges.length, r.ui.selected];
        }",
        own
    );
    assert_eq!(state, json!(["main", "main", 1, 1, true]));
    wait_for!(|app: &Workbench, cx: &App| {
        message(app, cx) == "From an extension" && app.git.changes.iter().any(|one| one.staged)
    });
    draw(cx, "git-api-message");
    let text = js!(
        "async ({ kept: { repository: r } }) => {
            const text = r.inputBox.value;
            await r.commit(text);
            return [text, r.state.HEAD.ahead, r.state.indexChanges.length];
        }",
        ()
    );
    assert_eq!(text, json!(["From an extension", 1, 0]));
    assert_eq!(last(), "From an extension");
    wait_for!(|app: &Workbench, cx: &App| {
        message(app, cx).is_empty() && app.git.changes.is_empty() && app.git.tracking.ahead == 1
    });

    // What somebody types here is in the API too.
    command(cx, "workbench.scm.action.focusNextInput");
    for letter in ["o", "k"] {
        key(cx, letter);
        draw(cx, "");
    }
    view.read_with(cx, |app, cx| assert_eq!(message(app, cx), "ok"));
    let typed = js!(
        "async ({ kept: { repository: r } }) => {
            for (let i = 0; i < 40 && r.inputBox.value !== 'ok'; i++) await new Promise(next => setTimeout(next, 50));
            return r.inputBox.value;
        }",
        ()
    );
    assert_eq!(typed, "ok");

    // Git asks nobody when an extension knows the name and the password.
    js!(
        "({ api, vscode, uri, args: [root, password], kept }) => {
            const r = kept.repository;
            kept.calls = [];
            const tell = (...call) => { kept.calls.push(call); };
            r.onDidCommit(() => tell('commit'));
            r.onDidCheckout(() => tell('checkout'));
            api.onDidPublish(({ branch }) => tell('published', branch));
            api.registerCredentialsProvider({ getCredentials: async uri =>
                uri.authority === 'example.invalid' ? { username: 'me', password } : undefined });
            api.registerPushErrorHandler({ async handlePushError(repository, remote, target, error) {
                tell('push', repository === r, remote.name, target, error.gitErrorCode);
                return true;
            } });
            api.registerPostCommitCommandsProvider({ getCommands: () => [{ command: 'fixture.after', title: 'Commit & Tell' }] });
            vscode.commands.registerCommand('fixture.after', repository => tell('after', repository === r));
            api.registerBranchProtectionProvider(uri(root), {
                onDidChangeBranchProtection: new vscode.EventEmitter().event,
                provideBranchProtection: () => [{ remote: 'origin', rules: [{ include: ['main'] }] }],
            });
            api.registerRemoteSourceProvider({
                name: 'Somewhere', icon: 'cloud', getRemoteSources: () => [],
                async publishRepository(repository) {
                    await repository.addRemote('somewhere', kept.place);
                    await repository.push('somewhere', repository.state.HEAD.name, true);
                },
            });
        }",
        json!([own, SECRET])
    );
    wait_for!(|app: &Workbench, _: &App| {
        app.git_api.offer.credentials && !app.git_api.offer.publishers.is_empty()
    });
    let env = view
        .downgrade()
        .update_in(cx, |app, w, cx| app.git_env(w, cx))
        .unwrap();
    let ask = "protocol=https\nhost=example.invalid\n\n";
    let mut login = start(&own, env, &["credential", "fill"], ask);
    let mut left = 400;
    while login.try_wait().unwrap().is_none() {
        left -= 1;
        assert!(left > 0, "Git has not ended.");
        draw(cx, "");
        view.read_with(cx, |app, _| assert!(app.picker.is_none()));
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    let said = String::from_utf8(login.wait_with_output().unwrap().stdout).unwrap();
    assert!(said.contains("username=me\n") && said.contains(&format!("password={SECRET}\n")));
    view.read_with(cx, |app, _| {
        assert!(app.output.iter().all(|line| !line.contains(SECRET)));
    });

    // The rules of the extension protect a branch, also from a commit here.
    view.read_with(cx, |app, _| assert!(app.protects_branch("main")));
    draw(cx, "git-api-protected");
    set(cx, "git.branchProtectionPrompt", json!("alwaysCommit"));
    set(cx, "git.enableSmartCommit", json!(true));
    fs::write(own.join("file"), "by hand\n").unwrap();
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 1);
    let then = AfterCommit {
        command: "fixture.after".into(),
        title: "Commit & Tell".into(),
    };
    handle
        .update(cx, |_, w, cx| w.dispatch_action(Box::new(then), cx))
        .unwrap();
    done!();
    assert_eq!(last(), "ok");

    // Somebody else was faster, and the extension takes care of that.
    write(&peer, "theirs");
    run(&peer, &["push", "origin", "main"]);
    set(cx, "git.confirmSync", json!(false));
    command(cx, "git.push");
    done!();
    let calls = |all: &Value, name: &str| -> Vec<Value> {
        let all = all.as_array().unwrap().iter();
        all.filter(|call| call[0] == name).cloned().collect()
    };
    let told = js!(
        "async ({ kept }) => {
            const has = () => kept.calls.some(([name]) => name === 'commit');
            for (let left = 200; left > 0 && !has(); left--) await new Promise(go => setTimeout(go, 40));
            return kept.calls;
        }",
        ()
    );
    assert_eq!(calls(&told, "after"), [json!(["after", true])]);
    assert_eq!(calls(&told, "commit").len(), 1, "{told}");
    let push = json!(["push", true, "origin", "main:main", "PushRejected"]);
    assert_eq!(calls(&told, "push"), [push]);

    // Without a remote the extension makes one.
    let place = base.join("somewhere.git");
    fs::create_dir(&place).unwrap();
    run(&place, &["init", "--bare", "--template=", "-b", "main"]);
    js!("({ kept, args }) => { kept.place = args; }", place);
    git(&["remote", "remove", "origin"]);
    git(&["checkout", "-q", "-b", "topic"]);
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| {
        app.git.branch == "topic" && app.git.tracking.remotes.is_empty()
    });
    command(cx, "git.publish");
    let tip = |path: &Path, name: &str| run(path, &["rev-parse", name]);
    let told = js!(
        "async ({ kept }) => {
            const has = () => kept.calls.some(([name]) => name === 'published');
            for (let i = 0; i < 300 && !has(); i++) await new Promise(next => setTimeout(next, 50));
            return kept.calls;
        }",
        ()
    );
    done!();
    assert_eq!(calls(&told, "published"), [json!(["published", "topic"])]);
    assert_eq!(tip(&place, "topic"), tip(&own, "HEAD"));
    assert_ne!(tip(&remote, "main"), tip(&own, "HEAD"));

    // Extensions know places to clone from.
    command(cx, "git.clone");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "git-api-clone");
    key(cx, "escape");
    done!();

    // A new repository in the folder is in the window, and in the API.
    let made = js!(
        "async ({ api, uri, vscode, args }) => {
            await vscode.workspace.fs.createDirectory(uri(args));
            const made = await api.init(uri(args), { defaultBranch: 'trunk' });
            const all = await vscode.commands.executeCommand('git.api.getRepositories');
            return [made?.state.HEAD?.name, all.length, api.repositories.length];
        }",
        own.join("inner")
    );
    assert_eq!(made, json!(["trunk", 2, 2]));
    view.read_with(cx, |app, _| {
        assert!(app.known_roots().contains(&own.join("inner")));
    });

    println!(
        "Verified an extension that stages, commits and makes repositories, and adds logins, rules, commands and ways to publish."
    );
}
