//! The menus and buttons of Source Control: its title, the rows of changes,
//! repositories and branches, and the graph.
use super::*;
use crate::workbench::view::popup_menu;
use gpui::{AnyWindowHandle, App, AsyncApp, KeyUpEvent, PlatformInput};
use source_control::{
    artifacts::{Group, Part},
    changes::Key,
    git_fixture::{put, run, seed},
    graph::lanes::Kind,
    groups,
    repositories::Id,
};
use toolbars::{ButtonAction, CHANGES, GRAPH, rows};

fn base(root: &Path) -> PathBuf {
    root.with_file_name("scm-menus")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = base(root);
    fs::create_dir(&base).unwrap();
    let (first, other, _) = seed(&base);
    for file in ["src/one.txt", "gone.txt"] {
        put(&first, file, "one\n");
    }
    run(&first, &["add", "--all"]);
    run(&first, &["commit", "-m", "Two files"]);
    run(&first, &["push"]);
    run(&first, &["branch", "topic"]);
    run(&first, &["tag", "v1"]);
    put(&first, "file", "aside");
    run(&first, &["stash", "push", "-m", "for later"]);
    let tree = base.join("tree");
    let tree = tree.to_str().unwrap();
    run(&first, &["worktree", "add", tree, "-b", "tree"]);
    put(&first, "src/one.txt", "two\n");
    put(&first, "file", "staged");
    run(&first, &["add", "file"]);
    fs::remove_file(first.join("gone.txt")).unwrap();
    let second = base.join("second");
    fs::create_dir(&second).unwrap();
    run(&second, &["init", "--template=", "-b", "main"]);
    put(&second, "a.txt", "one\n");
    run(&second, &["add", "--all"]);
    run(&second, &["commit", "-m", "Start"]);
    put(&second, "a.txt", "two\n");
    // Somebody else has pushed.
    run(&other, &["pull", "-q"]);
    put(&other, "theirs.txt", "one\n");
    run(&other, &["add", "--all"]);
    run(&other, &["commit", "-m", "Theirs"]);
    run(&other, &["push", "-q"]);
    Launch {
        project: workspace::Project::open(vec![first, second]).unwrap(),
        disable_extensions: true,
        files: vec![],
        extensions: vec![],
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
    // All differences are told at once.
    let wrong = std::cell::RefCell::new(vec![]);
    macro_rules! same {
        ($found:expr, $wanted:expr $(,)?) => {{
            let (found, wanted) = (&$found, &$wanted);
            if found != wanted {
                let line = line!();
                let text = format!("{line}: {found:?}\n instead of {wanted:?}");
                println!("{text}");
                wrong.borrow_mut().push(text);
            }
        }};
    }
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
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    // The menu that the app draws, or one inside it.
    let read = |cx: &mut AsyncApp, inside: &str| {
        let app = view.downgrade();
        let shown = app.update_in(cx, |_, w, cx| popup_menu::shown_in(inside, w, cx));
        shown.unwrap().unwrap_or_default().join("|")
    };
    let close = |cx: &mut AsyncApp| {
        key(cx, "escape");
        draw(cx, "");
    };
    // The menu of the chosen row, by keyboard.
    let open = |cx: &mut AsyncApp, picture: &str| {
        draw(cx, "");
        key(cx, "shift-f10");
        draw(cx, "");
        draw(cx, picture);
        read(cx, "")
    };
    let menu = |cx: &mut AsyncApp, picture: &str| {
        let lines = open(cx, picture);
        close(cx);
        lines
    };
    let ids = |cx: &mut AsyncApp, bar: &str| {
        draw(cx, "");
        view.read_with(cx, |app, _| app.parts.links.bars.ids(bar))
            .join(" ")
    };
    // Enter on a button.
    let press = |cx: &mut AsyncApp, id: &str| {
        let id = SharedString::from(id.to_owned());
        update(cx, &|app, w, cx| {
            let focus = app.parts.links.focus(id.clone(), cx);
            w.focus(&focus, cx);
        });
        key(cx, "enter");
        // A button is pressed when the key comes up.
        let up = |_, w: &mut Window, cx: &mut App| {
            let keystroke = keystroke("enter", cx);
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        };
        handle.update(cx, up).unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let hide = |cx: &mut AsyncApp, menu: &'static str, name: &str| {
        let name = name.to_owned();
        update(cx, &|app, w, cx| {
            let name = name.clone();
            app.button_action(&ButtonAction::Toggle { menu, name }, w, cx);
        });
    };
    let select = |cx: &mut AsyncApp, wanted: &Key| {
        update(cx, &|app, w, cx| {
            let mut rows = app.changes.rows.iter();
            let row = rows.position(|row| row.key == *wanted);
            app.changes
                .select(row.unwrap_or_else(|| panic!("{wanted:?}")));
            w.focus(&app.changes.focus, cx);
        });
    };
    let base = workspace::canonicalize(base(root)).unwrap();
    let first = base.join("first");
    let idle = |app: &Workbench| app.git_update.is_none();
    let reveal = match () {
        () if cfg!(target_os = "macos") => "Reveal in Finder",
        () if cfg!(windows) => "Reveal in File Explorer",
        () => "Open Containing Folder",
    };

    set(cx, "window.menuStyle", json!("custom"));
    set(cx, "scm.repositories.selectionMode", json!("single"));
    set(cx, "scm.repositories.explorer", json!(true));
    set(cx, "scm.defaultViewMode", json!("tree"));
    update(cx, &|app, w, cx| app.command(&Cmd("scm"), w, cx));
    wait_for!(|app: &Workbench, _: &App| {
        app.git.changes.len() == 3 && app.graph.nodes.len() > 1 && !app.graph.loading()
    });

    update(cx, &|app, _, _| app.sidebar_width = 380.);

    // The title of the view, with one repository.
    let shown = ids(cx, "side-bar");
    same!(
        shown,
        "header-move-view-0 header-title.workbench.scm.action.setListViewModeNavigation header-title.git.commit header-title.git.refresh header-git.actions"
    );
    press(cx, "header-git.actions");
    draw(cx, "scm-menus-title");
    same!(
        read(cx, ""),
        "Views|-|View & Sort|Select Repository…|-|Pull|Push|Clone|Checkout to…|Fetch|-|Commit|Changes|Pull, Push|Branch|Remote|Stash|Tags|Worktrees|-|Show Git Output"
    );
    // The rows of repositories have the same without the first part.
    let of_row = "Pull|Push|Clone|Checkout to…|Fetch|-|Commit|Changes|Pull, Push|Branch|Remote|Stash|Tags|Worktrees|-|Show Git Output";
    let [commits, pushes, trees] = ["Commit", "Pull, Push", "Worktrees"].map(|name| read(cx, name));
    same!(
        commits,
        "Commit|Commit Staged|Commit All|Undo Last Commit|Abort Rebase|-|Commit (Amend)|Commit Staged (Amend)|Commit All (Amend)|-|Commit (Signed Off)|Commit Staged (Signed Off)|Commit All (Signed Off)"
    );
    same!(
        pushes,
        "Sync|Sync (Rebase)|-|Pull|Pull (Rebase)|Pull from…|-|Push|Push to…|-|Fetch|Fetch (Prune)|Fetch From All Remotes"
    );
    same!(trees, "Create Worktree…");
    close(cx);
    // A hidden button waits in the menu.
    hide(cx, CHANGES, "git.commit");
    assert!(!ids(cx, "side-bar").contains("title.git.commit"));
    press(cx, "header-git.actions");
    draw(cx, "scm-menus-hidden");
    let lines = read(cx, "");
    same!(lines.split("|View &").next().unwrap(), "Commit|-|Views|-");
    close(cx);
    hide(cx, CHANGES, "git.commit");

    // The rows of the changes.
    let group = Key::Group(groups::CHANGES);
    select(cx, &group);
    same!(
        ids(cx, "change"),
        "change-git.viewChanges change-git.cleanAll change-git.stageAll"
    );
    same!(
        menu(cx, "scm-menus-group"),
        "Discard All Changes|Stage All Changes|-|Collapse All"
    );
    select(cx, &Key::Folder(groups::CHANGES, first.join("src")));
    same!(ids(cx, "change"), "change-discard change-index");
    same!(
        menu(cx, "scm-menus-folder"),
        "Discard Changes|Stage Changes|Add to .gitignore"
    );
    select(cx, &Key::File(groups::CHANGES, first.join("src/one.txt")));
    same!(ids(cx, "change"), "change-open change-discard change-index");
    same!(
        menu(cx, "scm-menus-file"),
        format!(
            "Open Changes|Open File|Open File (HEAD)|-|Discard Changes|Stage Changes|Add to .gitignore|-|{reveal}|Reveal in Explorer View"
        )
    );
    // A file that is gone has nothing to open.
    select(cx, &Key::File(groups::CHANGES, first.join("gone.txt")));
    same!(ids(cx, "change"), "change-discard change-index");
    select(cx, &Key::File(groups::STAGED, first.join("file")));
    same!(ids(cx, "change"), "change-open change-index");
    let lines = menu(cx, "");
    assert!(lines.contains("|-|Unstage Changes|-|"), "{lines}");
    // What is hidden waits in a menu here, too.
    hide(cx, rows::RESOURCE, "git.openFile2");
    same!(ids(cx, "change"), "change-index change-row-more");
    hide(cx, rows::RESOURCE, "git.openFile2");
    // The menu below the changes has what View & Sort has.
    update(cx, &|app, w, cx| {
        let menu = app.view_and_sort(w, cx);
        menu.show(gpui::point(px(120.), px(300.)), w, cx);
    });
    draw(cx, "scm-menus-sort");
    let lines = read(cx, "");
    assert!(
        lines.starts_with("Repositories|-|View as List|View as Tree"),
        "{lines}"
    );
    close(cx);

    // The graph.
    let buttons = |cx: &mut AsyncApp| {
        let all = [
            "pickRepository",
            "pickHistoryItemRefs",
            "revealCurrentHistoryItem",
            "git.fetchAll",
            "git.pullRef",
            "git.pushRef",
            "git.publish",
            "refresh",
        ];
        view.update(cx, |app, cx| {
            app.parts.links.forget_places();
            cx.notify();
        });
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let shows = |name: &&str| {
                let id = match name.starts_with("git.") {
                    true => name.to_string(),
                    false => format!("workbench.scm.action.graph.{name}"),
                };
                app.parts.links.button_at(GRAPH, &id).is_some()
            };
            all.into_iter().filter(shows).collect::<Vec<_>>().join(" ")
        })
    };
    let all =
        "pickHistoryItemRefs revealCurrentHistoryItem git.fetchAll git.pullRef git.pushRef refresh";
    same!(buttons(cx), all);
    // Without room the ones for the remotes are in the menu.
    update(cx, &|app, _, _| app.sidebar_width = 250.);
    same!(
        buttons(cx),
        "pickHistoryItemRefs revealCurrentHistoryItem refresh"
    );
    press(cx, "header-graph-more");
    draw(cx, "scm-menus-narrow");
    same!(
        read(cx, ""),
        "Fetch From All Remotes|Pull|Push|-|View as List|View as Tree"
    );
    close(cx);
    update(cx, &|app, _, _| app.sidebar_width = 380.);
    update(cx, &|app, w, cx| w.focus(&app.graph.focus, cx));
    key(cx, "home");
    let lines = open(cx, "scm-menus-commit");
    same!(
        lines,
        "Open Changes|-|Checkout|Checkout (Detached)|-|Create Branch…|Delete Branch|-|Create Tag…|Delete Tag|-|Cherry Pick|-|Compare with Remote|Compare with Merge Base|Compare with…|-|Copy Commit Hash|Copy Commit Message"
    );
    let lines = ["Checkout", "Delete Branch", "Delete Tag"].map(|name| read(cx, name));
    let branches = "main|topic|tree|-|origin/main";
    same!(lines, [&*format!("{branches}|-|v1"), branches, "v1"]);
    close(cx);
    press(cx, "header-graph-more");
    draw(cx, "scm-menus-graph");
    same!(read(cx, ""), "View as List|View as Tree");
    close(cx);
    let known = run(&first, &["rev-parse", "origin/main"]);
    press(cx, "header-title.git.fetchAll");
    wait_for!(|app: &Workbench, _: &App| idle(app)
        && app
            .graph
            .nodes
            .iter()
            .any(|node| node.kind == Kind::Incoming));
    assert_ne!(run(&first, &["rev-parse", "origin/main"]), known);
    hide(cx, GRAPH, "git.fetchAll");
    press(cx, "header-graph-more");
    same!(
        read(cx, ""),
        "Fetch From All Remotes|-|View as List|View as Tree"
    );
    close(cx);
    hide(cx, GRAPH, "git.fetchAll");

    // The list of repositories, and what is below one.
    let repository = view.read_with(cx, |app, _| {
        let all = app.repositories.all.iter();
        let mut own = all.filter(|known| known.place.root == first);
        own.next().unwrap().id
    });
    let pick = |cx: &mut AsyncApp, part: Option<Part>| {
        update(cx, &|app, w, cx| {
            app.repositories.at = Some(Id::Git(repository));
            app.repositories.part = part.clone();
            w.focus(&app.repositories.focus, cx);
        });
    };
    pick(cx, None);
    let row = "repository-repository-branch repository-repository-sync repository-more";
    same!(ids(cx, "repository"), row);
    let of_repository = "Close Repository|Close Other Repositories|-|Open in Integrated Terminal";
    same!(menu(cx, "scm-menus-repository"), of_repository);
    press(cx, "repository-more");
    same!(read(cx, ""), of_row);
    close(cx);
    update(cx, &|app, _, cx| app.turn_artifact(repository, None, cx));
    for (group, button) in [
        (Group::Branches, "artifact-button"),
        (Group::Stashes, "artifact-button"),
        (Group::Tags, "artifact-button"),
        (Group::Worktrees, "artifact-button"),
    ] {
        pick(cx, Some(Part::Group(group)));
        same!(ids(cx, "artifact"), button);
        same!(menu(cx, ""), "");
        if group == Group::Stashes {
            press(cx, "artifact-button");
            draw(cx, "scm-menus-stash-button");
            let lines = "Stash|-|Stash Staged|Stash (Include Untracked)";
            same!(read(cx, ""), lines);
            close(cx);
        }
        update(cx, &|app, _, cx| {
            app.turn_artifact(repository, Some(Part::Group(group)), cx);
        });
    }
    let names = |app: &Workbench| -> Vec<String> {
        let lines = app.repository_lines(&app.all_repositories());
        lines.into_iter().map(|line| line.name).collect()
    };
    wait_for!(|app: &Workbench, _: &App| {
        let names = names(app);
        ["topic", "for later", "v1", "tree"]
            .into_iter()
            .all(|wanted| names.iter().any(|name| name == wanted))
    });
    set(cx, "scm.repositories.visible", json!(0));
    draw(cx, "scm-menus-artifacts");
    for (group, name, lines) in [
        (
            Group::Branches,
            "topic",
            "Checkout|Checkout (Detached)|-|Merge|Rebase|-|Create from…|Delete|-|Compare with…|-|Copy Branch Name|Copy Commit Hash",
        ),
        (
            Group::Stashes,
            "for later",
            "View Stash|-|Apply Stash|Pop Stash|-|Drop Stash|-|Copy Branch Name|Copy Stash Name",
        ),
        (
            Group::Tags,
            "v1",
            "Checkout|Checkout (Detached)|-|Delete|-|Compare with…|-|Copy Commit Hash|Copy Tag Name",
        ),
        (
            Group::Worktrees,
            "tree",
            "Open|Open in New Window|-|Delete|-|Copy Branch Name|Copy Commit Hash|Copy Worktree Path",
        ),
    ] {
        let part = view.read_with(cx, |app, _| {
            let all = app.repositories.artifacts.items(repository, group);
            let mut all = all.unwrap().iter();
            let item = all.find(|item| item.name == name).unwrap();
            Part::Item(group, item.id.clone())
        });
        pick(cx, Some(part));
        same!(ids(cx, "artifact"), "artifact-button");
        same!(menu(cx, &format!("scm-menus-{}", group.title())), lines);
    }

    // Several repositories have their buttons in their rows.
    set(cx, "scm.repositories.explorer", json!(false));
    set(cx, "scm.repositories.selectionMode", json!("multiple"));
    wait_for!(|app: &Workbench, _: &App| {
        let rows = app.changes.rows.iter();
        rows.filter(|row| row.key == Key::Repository).count() == 2
    });
    draw(cx, "scm-menus-several");
    same!(
        ids(cx, "side-bar"),
        "header-move-view-0 header-title.workbench.scm.action.setListViewModeNavigation header-title.workbench.scm.action.collapseAllRepositories header-git.actions"
    );
    press(cx, "header-git.actions");
    same!(read(cx, ""), "Views|-|View & Sort");
    close(cx);
    select(cx, &Key::Repository);
    same!(
        ids(cx, "change"),
        "change-repository-branch change-repository-sync change-git.commit change-git.refresh change-more"
    );
    press(cx, "change-more");
    draw(cx, "scm-menus-row");
    same!(read(cx, ""), of_row);
    close(cx);
    pick(cx, None);
    same!(ids(cx, "repository"), row);
    same!(buttons(cx), format!("pickRepository {all}"));
    let wrong = wrong.into_inner();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    println!(
        "Verified the menus and buttons of Source Control: its title, changes, repositories, branches, stashes, tags, worktrees and the graph."
    );
}
