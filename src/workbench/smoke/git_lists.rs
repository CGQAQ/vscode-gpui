//! Changes of Git in one tab: groups that are followed while they change, the
//! buttons of a file, commits, what differs from a remote, and a stash.
use super::{answers, *};
use crate::workbench::diff::many::{
    Page,
    probe::{Sight, Spot},
};
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, Point, point,
};
use image::{Rgba, RgbaImage};
use source_control::{
    changes::Key,
    git_fixture::{run, seed},
    graph::VIEW,
};

fn code(changes: &[usize]) -> String {
    let line = |n: usize| {
        let value = if changes.contains(&n) { n * 100 } else { n };
        format!("    let value{n} = input.get({value});\n")
    };
    (0..80).map(line).collect()
}

fn write(root: &Path, name: &str, text: impl AsRef<[u8]>) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn commit(root: &Path, message: &str) -> String {
    run(root, &["add", "--all"]);
    run(root, &["commit", "-m", message]);
    run(root, &["rev-parse", "HEAD"])
}

/// A clone with changes that somebody else pushed, and with own ones.
pub(super) fn launch(root: &Path) -> Launch {
    let (own, peer, _) = seed(root.parent().unwrap());
    let logo = |color: [u8; 4]| {
        let logo = RgbaImage::from_pixel(60, 40, Rgba(color));
        logo.save(own.join("logo.png")).unwrap();
    };
    write(&own, "src/app.rs", code(&[]));
    write(&own, "src/old.txt", "The same\n");
    write(&own, "docs/notes.md", "# Notes\n\nOne\n");
    write(&own, "gone.txt", "Not needed\n");
    write(&own, "data.bin", [1, 0, 2]);
    logo([200, 40, 40, 255]);
    commit(&own, "Begin");
    run(&own, &["push", "origin", "main"]);
    run(&peer, &["pull", "origin", "main"]);
    write(&peer, "docs/peer.md", "From somebody else\n");
    commit(&peer, "Theirs");
    run(&peer, &["push", "origin", "main"]);

    write(&own, "src/app.rs", code(&[4, 60]));
    fs::rename(own.join("src/old.txt"), own.join("src/new.txt")).unwrap();
    write(&own, "docs/notes.md", "# Notes\n\nTwo\n");
    write(&own, "added.txt", "A new file\n");
    fs::remove_file(own.join("gone.txt")).unwrap();
    write(&own, "data.bin", [1, 0, 3]);
    logo([40, 40, 200, 255]);
    commit(&own, "Change several files");
    run(&own, &["fetch", "origin"]);
    let mut launch = Launch::from_args([own.into_os_string()]).unwrap();
    launch.project = workspace::Project::open(vec![root.with_file_name("first"), peer]).unwrap();
    launch.disable_extensions = true;
    launch
}

fn page(app: &Workbench) -> &Page {
    app.active_multi_diff().expect("a list of changes")
}

fn title(app: &Workbench) -> String {
    let tab = app.tabs.get(app.active);
    tab.map(|tab| tab.title().to_string()).unwrap_or_default()
}

/// Every file in sight with what happened to it.
fn files(app: &Workbench) -> Vec<String> {
    let text = |file: Sight| {
        let changes = file.changes.map(|count| format!(" {count}"));
        let data = if file.binary { " data" } else { "" };
        let trouble = file.trouble.map(|_| " trouble");
        format!(
            "{} {}{}{data}{}",
            file.kind,
            file.name,
            changes.unwrap_or_default(),
            trouble.unwrap_or_default()
        )
    };
    let page = app.active_multi_diff();
    page.map(|page| page.sight().into_iter().map(text).collect())
        .unwrap_or_default()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    cx.update(answers::install);
    let base = workspace::canonicalize(root.parent().unwrap()).unwrap();
    let [own, peer] = ["first", "other"].map(|name| base.join(name));
    let git = |args: &[&str]| run(&own, args);
    let short = |name: &str| git(&["rev-parse", name])[..7].to_owned();
    // Each frame can bring other files into sight, which are read then.
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            view.read_with(cx, |app, cx| {
                assert!(
                    ($condition)(app, cx),
                    "{}: {} {:?} {:?}",
                    stringify!($condition),
                    title(app),
                    files(app),
                    app.toast.as_ref().map(|toast| &toast.1)
                );
            });
            draw(cx, "");
        }};
    }
    macro_rules! shows {
        ($title:expr, $files:expr) => {{
            let wanted: Vec<String> = $files.iter().map(|file| file.to_string()).collect();
            wait_for!(|app: &Workbench, _: &App| title(app) == $title
                && files(app) == wanted
                && app.git_update.is_none());
        }};
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, position: Point<gpui::Pixels>| {
        let event = PlatformInput::MouseMove(MouseMoveEvent {
            position,
            ..Default::default()
        });
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(cx, "");
    };
    // The buttons of a file come with the mouse.
    let press = |cx: &mut AsyncApp, name: &str, spot: Spot| {
        draw(cx, "");
        let place = view.read_with(cx, |app, _| {
            page(app).spot(name, spot, app.multi_diff_look())
        });
        let (x, y) = place.unwrap_or_else(|| panic!("{name} is not in sight"));
        hover(cx, point(px(x), px(y)));
        click(cx, x, y);
        draw(cx, "");
    };

    // Groups without files say so.
    command(cx, "scm");
    wait_for!(|app: &Workbench, _: &App| app.git.branch == "main" && app.graph.rows.len() > 3);
    for (id, name) in [
        ("git.viewStagedChanges", "staged changes"),
        ("git.viewUntrackedChanges", "untracked changes"),
        ("git.viewChanges", "changes"),
    ] {
        command(cx, id);
        let text = format!("The repository does not have any {name}.");
        wait_for!(|app: &Workbench, _: &App| app.toast.as_ref().is_some_and(|t| t.1 == text));
        view.update(cx, |app, _| app.toast = None);
    }

    // All changes, read from the index and the disk.
    write(&own, "src/app.rs", code(&[4, 20, 60]));
    write(&own, "docs/notes.md", "# Notes\n\nThree\n");
    write(&own, "new.txt", "Nobody knows it\n");
    fs::remove_file(own.join("added.txt")).unwrap();
    write(&own, "data.bin", [1, 0, 4]);
    command(cx, "git.viewChanges");
    shows!(
        "Git: Changes (5 files)",
        [
            "Deleted added.txt 1",
            "Modified data.bin data",
            "Added new.txt 1",
            "Modified notes.md 1",
            "Modified app.rs 1",
        ]
    );
    draw(cx, "git-list-changes");

    // A click with the middle button on a row goes to that file.
    let notes = own.join("docs/notes.md");
    let at = view.update(cx, |app, cx| {
        let mut rows = app.changes.rows.iter();
        let row = rows.position(|row| matches!(&row.key, Key::File(_, path) if *path == notes));
        app.changes.select(row.unwrap());
        cx.notify();
        row.unwrap() as f32
    });
    draw(cx, "");
    let row = view.read_with(cx, |app, _| {
        let scroll = app.changes.scroll.0.borrow();
        let (area, offset) = (scroll.base_handle.bounds(), scroll.base_handle.offset());
        let top = area.top() + offset.y;
        point(area.left() + px(90.), top + px(22. * (at + 0.5)))
    });
    for down in [true, false] {
        let event = match down {
            true => PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Middle,
                position: row,
                click_count: 1,
                ..Default::default()
            }),
            false => PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Middle,
                position: row,
                click_count: 1,
                ..Default::default()
            }),
        };
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
    }
    wait_for!(|app: &Workbench, _: &App| {
        page(app)
            .cursor()
            .is_some_and(|(name, _)| name == "notes.md")
    });

    // Staging from a header takes the file out of the list.
    press(cx, "notes.md", Spot::Act(0));
    shows!(
        "Git: Changes (4 files)",
        [
            "Deleted added.txt 1",
            "Modified data.bin data",
            "Added new.txt 1",
            "Modified app.rs 1",
        ]
    );
    assert_eq!(git(&["diff", "--cached", "--name-only"]), "docs/notes.md");
    // What other programs do shows too, and the index counts.
    git(&["add", "src/app.rs", "new.txt", "added.txt"]);
    write(&own, "src/app.rs", code(&[4, 20, 30, 40, 60]));
    shows!(
        "Git: Changes (2 files)",
        ["Modified data.bin data", "Modified app.rs 2"]
    );
    command(cx, "git.viewStagedChanges");
    shows!(
        "Git: Staged Changes (4 files)",
        [
            "Deleted added.txt 1",
            "Added new.txt 1",
            "Modified notes.md 1",
            "Modified app.rs 1",
        ]
    );
    git(&["add", "src/app.rs"]);
    shows!(
        "Git: Staged Changes (4 files)",
        [
            "Deleted added.txt 1",
            "Added new.txt 1",
            "Modified notes.md 1",
            "Modified app.rs 3",
        ]
    );
    draw(cx, "git-list-staged");
    press(cx, "notes.md", Spot::Act(0));
    shows!(
        "Git: Staged Changes (3 files)",
        [
            "Deleted added.txt 1",
            "Added new.txt 1",
            "Modified app.rs 3",
        ]
    );
    // The file opens from a line of a staged version.
    press(cx, "app.rs", Spot::Name);
    wait_for!(|app: &Workbench, _: &App| title(app) == "app.rs");
    command(cx, "git.viewChanges");
    shows!(
        "Git: Changes (2 files)",
        ["Modified data.bin data", "Modified notes.md 1"]
    );
    // Discard asks first.
    let question = "Are you sure you want to discard changes in 'notes.md'?";
    cx.update(|cx| answers::expect(cx, question, "Discard File"));
    press(cx, "notes.md", Spot::Act(1));
    shows!("Git: Changes (1 file)", ["Modified data.bin data"]);
    assert!(cx.update(|cx| answers::done(cx)));
    assert_eq!(
        fs::read_to_string(own.join("docs/notes.md")).unwrap(),
        "# Notes\n\nTwo\n"
    );

    // The list goes on with its repository while the side bar shows another
    // one, and its buttons lead back.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let other = app.repositories.around(&peer).unwrap().id;
            app.select_repository(other, w, cx);
            assert_eq!(app.git_root(), peer);
        })
        .unwrap();
    write(&own, "docs/notes.md", "# Notes\n\nFour\n");
    shows!(
        "Git: Changes (2 files)",
        ["Modified data.bin data", "Modified notes.md 1"]
    );
    press(cx, "data.bin", Spot::Act(0));
    shows!("Git: Changes (1 file)", ["Modified notes.md 1"]);
    view.read_with(cx, |app, _| assert_eq!(app.git_root(), own));
    // Without trust nothing is read.
    let trust = |cx: &mut AsyncApp, trusted: bool| {
        view.update(cx, |app, cx| {
            app.trust.trusted = trusted;
            cx.notify();
        });
    };
    trust(cx, false);
    wait_for!(|app: &Workbench, _: &App| files(app) == ["Modified notes.md trouble"]);
    trust(cx, true);
    shows!("Git: Changes (1 file)", ["Modified notes.md 1"]);

    // A closed list comes back and follows its group again.
    command(cx, "close");
    command(cx, "reopenClosed");
    shows!("Git: Changes (1 file)", ["Modified notes.md 1"]);
    view.update(cx, |app, cx| {
        app.settings.user["git.closeDiffOnOperation"] = json!(true);
        app.apply_settings(cx);
    });
    press(cx, "notes.md", Spot::Act(0));
    wait_for!(|app: &Workbench, _: &App| {
        app.git_update.is_none() && title(app) != "Git: Changes (1 file)"
    });
    view.read_with(cx, |app, _| {
        let mut titles = app.tabs.iter().map(|tab| tab.title().to_string());
        assert!(!titles.any(|title| title.starts_with("Git: Changes")));
    });

    // A stash, with a file that Git did not know.
    git(&["reset", "--hard"]);
    write(&own, "docs/notes.md", "# Notes\n\nLater\n");
    write(&own, "docs/idea.md", "An idea\n");
    git(&["stash", "push", "--include-untracked", "-m", "For later"]);
    // The fixture lets Git take paths literally, and so its stash leaves this one.
    let _ = fs::remove_file(own.join("docs/idea.md"));
    command(cx, "git.stashView");
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.is_some() && app.choices.iter().any(|row| row.title == "#0: For later")
    });
    key(cx, "enter");
    shows!(
        "Git Stash #0: For later (2 files)",
        ["Added idea.md 1", "Modified notes.md 1"]
    );
    draw(cx, "git-list-stash");
    press(cx, "idea.md", Spot::Name);
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with("idea.md ("));

    // The graph shows a commit, and what is only here or there.
    let place = |cx: &mut AsyncApp, subject: &str| {
        view.read_with(cx, |app, _| {
            let graph = &app.graph;
            let row = graph.rows.iter().position(|row| {
                row.place == source_control::graph::Place::Commit
                    && graph.nodes[row.node].commit.subject == *subject
            });
            let area = graph.scroll.0.borrow().base_handle.bounds();
            let y = 22. * (row.expect("a row of the graph") as f32 + 0.5);
            point(area.right() - px(14.), area.top() + px(y))
        })
    };
    let several = [
        "Added added.txt 1",
        "Modified data.bin data",
        "Deleted gone.txt 1",
        "Modified logo.png data",
        "Modified notes.md 1",
        "Modified app.rs 2",
        "Renamed new.txt 0",
    ];
    let head = short("HEAD");
    for (row, name, wanted) in [
        (
            "Change several files",
            format!("{head} - Change several files (7 files)"),
            &several[..],
        ),
        (
            "Incoming Changes",
            "Incoming Changes - main ↔ origin/main (1 file)".into(),
            &["Added peer.md 1"][..],
        ),
        (
            "Outgoing Changes",
            "Outgoing Changes - origin/main ↔ main (7 files)".into(),
            &several[..],
        ),
    ] {
        let button = place(cx, row);
        hover(cx, button);
        draw(cx, &format!("git-list-graph-{}", wanted.len()));
        click(cx, f32::from(button.x), f32::from(button.y));
        wait_for!(|app: &Workbench, _: &App| title(app) == name);
        // Closed files have room for each other.
        command(cx, "multiDiffEditor.collapseAll");
        command(cx, "multiDiffEditor.expandAll");
        let wanted: Vec<_> = wanted.iter().map(|file| file.to_string()).collect();
        wait_for!(|app: &Workbench, _: &App| {
            let shown = files(app);
            !shown.is_empty() && wanted.starts_with(&shown) && !page(app).busy()
        });
    }
    draw(cx, "git-list-commit");
    let commit = place(cx, "Change several files");
    click(cx, f32::from(commit.x) - 90., f32::from(commit.y));
    command(cx, VIEW);
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with(&head));
    key(cx, "ctrl-end");
    wait_for!(|app: &Workbench, _: &App| {
        !page(app).busy()
            && files(app)
                .last()
                .is_some_and(|file| file == "Renamed new.txt 0")
    });
    // Versions of a commit open without their files.
    press(cx, "new.txt", Spot::Open);
    let version = format!("new.txt ({head})");
    wait_for!(|app: &Workbench, _: &App| title(app) == version);
    view.read_with(cx, |app, _| {
        assert!(
            matches!(&app.tabs[app.active], Tab::Virtual(doc) if doc.text.as_ref() == "The same\n")
        );
    });
    command(cx, VIEW);
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with(&head) && !page(app).busy());
    press(cx, "logo.png", Spot::Open);
    // The version before the commit is on the left, the one of the commit on
    // the right.
    let middles = |app: &Workbench, cx: &App| {
        let Tab::Images(pair) = app.tabs.get(app.active)? else {
            return None;
        };
        let middle = |side: &Option<Entity<media::viewer::Viewer>>| {
            let viewer = side.as_ref()?.read(cx);
            let place = viewer.place().filter(|_| viewer.size() == Some((60, 40)))?;
            Some([place.center().x, place.center().y].map(f32::from))
        };
        let [before, after] = pair.sides.read(cx).viewers();
        Some([middle(before)?, middle(after)?])
    };
    wait_for!(|app: &Workbench, cx: &App| middles(app, cx).is_some());
    draw(cx, "git-list-picture");
    let places = view.read_with(cx, |app, cx| middles(app, cx).unwrap());
    let factor = view.downgrade().update_in(cx, |_, w, _| w.scale_factor());
    let factor = factor.unwrap();
    let shot = image::open("target/smoke/git-list-picture.png").unwrap();
    let shot = shot.into_rgb8();
    for ([x, y], wanted) in places.into_iter().zip([[200, 40, 40], [40, 40, 200]]) {
        let [x, y] = [x, y].map(|at| (at * factor) as u32);
        let color: [u8; 3] = shot.get_pixel(x, y).0;
        let is_near = (0..3).all(|i| color[i].abs_diff(wanted[i]) <= 6);
        assert!(is_near, "{color:?} instead of {wanted:?}");
    }

    // The Timeline shows the whole commit of a row.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&own.join("src/new.txt"), None, w, cx);
            app.command(&Cmd("timeline.focus"), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.timeline_commit(0).is_some());
    draw(cx, "git-list-timeline");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let commit = app.timeline_commit(0).unwrap();
            app.open_commit(commit, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        title(app).starts_with(&head)
            && page(app).cursor().is_none_or(|(name, _)| name == "new.txt")
            && files(app).iter().any(|file| file == "Renamed new.txt 0")
    });
    println!(
        "Verified the changes of a group, a commit, a stash and a remote in one tab each, lists that follow Git in every repository, and staging, unstaging and discarding from the header of a file."
    );
}
