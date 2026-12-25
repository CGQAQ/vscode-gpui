//! Menus and buttons of rows in Search, Problems, Testing, Comments, Timeline
//! and Ports.
use super::*;
use crate::workbench::{comment_threads as threads, view::popup_menu};
use gpui::{AsyncApp, point};
use timeline::Row;

const APP: &str = "let value = 1;\nlet other = value;\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("views");
    fs::create_dir_all(base.join("src")).unwrap();
    let file = base.join("src/app.js");
    fs::write(&file, APP).unwrap();
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.arg("-C").arg(&base);
        let who = [
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
        ];
        let output = git.args(who).args(args).output().unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "--template=", "-b", "main"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "Start"]);
    let extension = root.with_file_name("views-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({"name":"views", "publisher":"fixture", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./extension.cjs", "activationEvents":["*"],
        "enabledApiProposals":["contribCommentsViewThreadMenus"],
        "contributes":{
            "commands":[
                {"command":"views.mark", "title":"Mark", "icon":"$(star)"},
                {"command":"views.note", "title":"Take a Note"}],
            "menus":{
                "testing/item/context":[
                    {"command":"views.mark", "group":"inline@11.5"},
                    {"command":"views.note", "group":"builtin@1@12.5"}],
                "commentsView/commentThread/context":[
                    {"command":"views.mark", "group":"inline"},
                    {"command":"views.note", "group":"0_note"}]}}});
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { comments, commands, languages, tests, window, workspace, CommentMode, CommentThreadState, Diagnostic, DiagnosticRelatedInformation,
  Location, Range, TestRunProfileKind: Kind, Uri } = require('vscode');
exports.activate = context => {
  const file = Uri.joinPath(workspace.workspaceFolders[0].uri, 'src/app.js');
  const range = new Range(0, 4, 0, 9);
  const problems = languages.createDiagnosticCollection('views');
  const problem = new Diagnostic(range, 'Never used');
  problem.relatedInformation = [new DiagnosticRelatedInformation(new Location(file, new Range(1, 0, 1, 3)), 'Used here')];
  problems.set(file, [problem]);
  const own = [problems];
  for (const name of ['Fast', 'Slow']) {
    const controller = tests.createTestController(name.toLowerCase(), name);
    const suite = controller.createTestItem('suite', name + ' suite', file);
    suite.children.add(controller.createTestItem('one', name + ' one', file));
    controller.items.add(suite);
    controller.createRunProfile('Run', Kind.Run, () => {}, true, undefined, name === 'Fast');
    if (name === 'Fast') {
      controller.refreshHandler = () => new Promise(done => setTimeout(done, 200));
      controller.createRunProfile('Debug', Kind.Debug, () => {}, true);
      controller.createRunProfile('Coverage', Kind.Coverage, () => {}, true);
      controller.createRunProfile('Other', Kind.Run, () => {}, false);
    }
    own.push(controller);
  }
  const review = comments.createCommentController('views', 'Review');
  const note = body => ({ author: { name: 'Ada' }, body, mode: CommentMode.Preview });
  review.createCommentThread(file, range, [note('Rename it'), note('Why?')]);
  review.createCommentThread(file, new Range(1, 0, 1, 3), [note('Closed')]).canReply = false;
  context.subscriptions.push(...own, review,
    commands.registerCommand('views.mark', () => {}),
    commands.registerCommand('views.note', thread => window.showInformationMessage('Noted ' + thread.comments?.[0].body)));
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::single(base),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    // The lines of the menu that the app draws. Then it goes away.
    let lines = |cx: &mut AsyncApp, picture: &str| {
        draw(cx, picture);
        let app = view.downgrade();
        let shown = app.update_in(cx, |_, w, cx| popup_menu::shown(w, cx));
        let shown = shown.unwrap().unwrap_or_default();
        key(cx, "escape");
        draw(cx, "");
        shown.join("|")
    };
    // The menu of the chosen row, by keyboard: the app presses there itself.
    let menu = |cx: &mut AsyncApp, picture: &str| {
        draw(cx, "");
        key(cx, "shift-f10");
        draw(cx, "");
        lines(cx, picture)
    };
    let file = root.with_file_name("views").join("src/app.js");

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.views")
        && app.problems.len() == 1
        && app.comments.data.threads.len() == 2);
    set(cx, "window.menuStyle", json!("custom"));

    // Search: a folder, a file and a match, with a field to replace it.
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Search, w, cx);
        let query = app.search.query.clone();
        query.update(cx, |query, cx| query.set_value("value", w, cx));
        app.run_search(cx);
        app.command(&Cmd(find_view::TREE), w, cx);
        w.focus(&app.found.focus, cx);
    });
    wait_for!(|app: &Workbench, _: &App| !app.search.searching && app.search.matches.len() == 2);
    command(cx, find_view::EXPAND);
    let rows = view.read_with(cx, |app, _| app.found.results.rows().len());
    assert_eq!(rows, 4);
    key(cx, "home");
    assert_eq!(
        menu(cx, "view-menus-folder"),
        "Dismiss|Restrict Search to Folder|Exclude Folder from Search|Expand Recursively|-|Copy|Copy Path|Copy All"
    );
    key(cx, "down");
    assert_eq!(
        menu(cx, "view-menus-file"),
        "Dismiss|Exclude File Type from Search|Include File Type from Search|-|Copy|Copy Path|Copy All|-|Reveal in Explorer View"
    );
    update(cx, &|app, _, _| app.search.replacing = true);
    assert!(menu(cx, "").starts_with("Replace All|Dismiss|Exclude"));
    key(cx, "down");
    assert_eq!(
        menu(cx, "view-menus-match"),
        "Replace|Dismiss|-|Copy|Copy All"
    );
    update(cx, &|app, _, _| app.search.replacing = false);

    // Problems: the file has no message of its own.
    command(cx, problems::FOCUS);
    wait_for!(|app: &Workbench, _: &App| app.problem_view.tree.rows.len() > 1);
    key(cx, "home");
    assert_eq!(menu(cx, "view-menus-problem-file"), "Copy");
    key(cx, "down");
    assert_eq!(
        menu(cx, "view-menus-problem"),
        "Quick Fix…|-|Copy|Copy Message"
    );
    key(cx, "right");
    key(cx, "down");
    assert_eq!(menu(cx, "view-menus-related"), "Copy Message");

    // Testing: the root of an extension can look for its tests again.
    command(cx, "workbench.view.testing.focus");
    wait_for!(|app: &Workbench, _: &App| app.testing.items.len() >= 4);
    let choose = |cx: &mut AsyncApp, label: &'static str| {
        update(cx, &|app, w, cx| {
            let mut items = app.testing.items.iter();
            let row = items.position(|item| item.label == label).unwrap();
            app.select_test(row);
            w.focus(&app.test_tree.focus, cx);
        });
    };
    let buttons = |cx: &mut AsyncApp, label: &str| {
        view.read_with(cx, |app, _| {
            let mut items = app.testing.items.iter();
            let item = items.find(|item| item.label == label).unwrap();
            let buttons = test_tree::buttons(item, app.testing.refreshing).into_iter();
            let names: Vec<_> = buttons.map(|(act, _)| act).collect();
            names.join(" ")
        })
    };
    assert_eq!(buttons(cx, "Fast"), "refresh run debug coverage watch");
    assert_eq!(buttons(cx, "Slow"), "run");
    choose(cx, "Fast suite");
    assert_eq!(
        menu(cx, "view-menus-test"),
        "Run Test|Debug Test|Take a Note|Run Test with Coverage|Go to Test|Turn on Continuous Run|-|Hide Test|Start Continuous Run Using…|Execute Using Profile…"
    );
    update(cx, &|app, _, cx| {
        let mut items = app.testing.items.iter();
        let item = items.find(|item| item.label == "Fast suite");
        let id = item.unwrap().id.clone();
        app.test_action("watch", Some(&id), cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.testing.watching);
    assert_eq!(buttons(cx, "Fast suite"), "run debug coverage unwatch");
    let watched = menu(cx, "view-menus-watched");
    assert!(
        watched.contains("Turn off Continuous Run|-|Hide Test|Execute"),
        "{watched}"
    );
    choose(cx, "Slow suite");
    draw(cx, "view-menus-tests");
    choose(cx, "Slow");
    assert_eq!(menu(cx, ""), "Run Test|Take a Note|-|Hide Test");

    // Comments: what an extension adds stands above the reply.
    update(cx, &|app, w, cx| app.show_bottom(Bottom::Comments, w, cx));
    for (can_reply, picture) in [
        (true, "view-menus-comment"),
        (false, "view-menus-closed-comment"),
    ] {
        update(cx, &|app, w, cx| {
            let mut all = app.comments.data.threads.iter();
            let thread = all.find(|thread| thread.can_reply == can_reply).unwrap();
            app.comments.list.selected = Some(threads::Pick::Thread(thread.key()));
            w.focus(&app.comments.focus, cx);
        });
        assert_eq!(menu(cx, picture), "Take a Note|-|Reply");
    }

    // Timeline: an entry of the local history and a commit.
    update(cx, &|app, w, cx| {
        let ix = app.index(&file).unwrap();
        let editor = app.tabs[ix].editor().unwrap().clone();
        editor.update(cx, |editor, cx| {
            editor.replace_all("let value = 2;\n", w, cx)
        });
        app.changed(ix, w, cx);
        app.focus_editor(w, cx);
    });
    key(cx, "cmd-s");
    command(cx, "timeline.focus");
    wait_for!(|app: &Workbench, _: &App| {
        let rows = &app.timeline.rows;
        rows.iter().any(|row| matches!(row, Row::Local(_)))
            && rows.iter().any(|row| matches!(row, Row::Commit(_)))
    });
    let pick = |cx: &mut AsyncApp, wanted: fn(&Row) -> bool, also: bool| {
        update(cx, &|app, w, cx| {
            let row = app.timeline.rows.iter().position(wanted).unwrap();
            app.timeline.selection.select(row, also, false);
            w.focus(&app.timeline.focus, cx);
        });
    };
    let reveal = match () {
        () if cfg!(target_os = "macos") => "Reveal in Finder",
        () if cfg!(windows) => "Reveal in File Explorer",
        () => "Open Containing Folder",
    };
    pick(cx, |row| matches!(row, Row::Local(_)), false);
    assert_eq!(
        menu(cx, "view-menus-history"),
        format!(
            "Compare with File|Compare with Previous|-|Select for Compare|-|Show Contents|Restore Contents|-|{reveal}|-|Rename|Delete"
        )
    );
    pick(cx, |row| matches!(row, Row::Commit(_)), false);
    assert_eq!(
        menu(cx, "view-menus-commit"),
        "Open Changes|Open Commit|-|Select for Compare|-|Copy Commit Hash|Copy Commit Message"
    );
    pick(cx, |row| matches!(row, Row::Local(_)), true);
    assert_eq!(menu(cx, "view-menus-two"), "Compare Selected|-|Delete");
    update(cx, &|app, w, cx| {
        let menu = app.timeline_menu(NativeMenu::new(), w, cx);
        menu.show(point(px(400.), px(300.)), w, cx);
    });
    assert_eq!(
        lines(cx, "view-menus-timeline"),
        "Local History: Find Entry to Restore…"
    );

    // Ports, without a port that something listens on.
    update(cx, &|app, w, cx| {
        let port = json!([{"key":"127.0.0.1:3000", "port":3000, "label":"Site",
            "address":"127.0.0.1:4000", "protocol":"http", "origin":"User Forwarded"}]);
        app.ports.receive(serde_json::from_value(port).unwrap());
        app.command(&Cmd(LIST_PORTS), w, cx);
    });
    update(cx, &|app, w, cx| app.focus_ports(w, cx));
    key(cx, "home");
    assert_eq!(
        menu(cx, "view-menus-port"),
        "Open in Browser|Preview in Editor|-|Set Port Label|-|Copy Local Address|Change Local Address Port|Change Port Protocol|-|Stop Forwarding Port|Forward a Port"
    );
    key(cx, "end");
    assert_eq!(menu(cx, "view-menus-no-port"), "Forward a Port");

    println!(
        "Verified the menus and buttons of rows in Search, Problems, Testing, Comments, Timeline and Ports, with what extensions add."
    );
}
