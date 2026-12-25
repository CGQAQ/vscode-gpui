//! Shells that go on in the next workbench of a window or in another window,
//! and terminals that come back at the next start with their text and places.
use super::{options::set, *};
use crate::{
    terminal::{Terminal, integration},
    workbench::{
        Bottom, smoke::terminal_suggest_probe::scripts, terminals::sessions::probe as shells,
    },
};
use gpui::Keystroke;

/// Counts until someone types a line.
const TICKS: &str = "let n = 0; setInterval(() => console.log('tick ' + ++n), 200);
process.stdin.once('data', () => process.exit());";
const RESTORED: &str = "History restored";
const SPLIT: &str = "workbench.action.terminal.split";
const TO_EDITOR: &str = "workbench.action.terminal.moveToEditor";
const TO_WINDOW: &str = "workbench.action.terminal.moveIntoNewWindow";
const DETACH: &str = "workbench.action.terminal.detachSession";
const ATTACH: &str = "workbench.action.terminal.attachToSession";

type Term = Entity<Terminal>;

/// Settings with shells that never touch the history of the user.
fn settings(home: &Path, more: Value) -> Value {
    let node = std::env::var_os("CODE_GPUI_NODE").unwrap_or("node".into());
    let env = json!({
        "HOME": home, "HISTFILE": home.join("history"), "NODE": node.to_string_lossy(),
    });
    let shell = |icon: Option<&str>| {
        let mut shell = if cfg!(windows) {
            let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
            let path = system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
            json!({ "path": path, "args": ["-NoLogo", "-NoProfile"] })
        } else {
            json!({ "path": "/bin/bash" })
        };
        shell["env"] = env.clone();
        if let Some(icon) = icon {
            shell["icon"] = json!(icon);
        }
        shell
    };
    let key = crate::workbench::terminals::profiles::key;
    let mut all = json!({
        (key("defaultProfile")): "Own",
        (key("profiles")): { "Own": shell(None), "Other": shell(Some("rocket")) },
        "terminal.integrated.persistentSessionScrollback": 200,
    });
    for (name, value) in more.as_object().unwrap() {
        all[name] = value.clone();
    }
    all
}

fn named(cx: &mut AsyncApp, item: &Item, name: &str) -> (crate::workbench::terminals::Id, Term) {
    let found = item.1.read_with(cx, |app, _| shells::named(app, name));
    found.unwrap_or_else(|| panic!("There is no terminal {name}"))
}

fn text(term: &Term, cx: &App) -> String {
    // Only the text, without the colors.
    let text = term.read(cx).all_text();
    let mut plain = String::new();
    for (ix, part) in text.split("\x1b[").enumerate() {
        plain += match (ix, part.split_once('m')) {
            (0, _) | (_, None) => part,
            (_, Some((_, rest))) => rest,
        };
    }
    plain.replace("\r\n", "\n")
}

fn ready(term: &Term, cx: &App) -> bool {
    let term = term.read(cx);
    term.typed_text().is_some_and(|text| text.is_empty()) && term.running().is_none()
}

async fn wait(cx: &mut AsyncApp, item: &Item, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..600 {
        if cx.update(|cx| done(cx)) {
            draw(cx, item, "");
            return;
        }
        draw(cx, item, "");
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    let texts = item.1.read_with(cx, |app, cx| {
        let groups = shells::panel(app);
        let names = groups.iter().flatten().map(|(name, _)| name.clone());
        let shown = names.map(|name| {
            let term = shells::named(app, &name).unwrap().1;
            (name, text(&term, cx))
        });
        (shown.collect::<Vec<_>>(), app.toast.clone())
    });
    panic!("Timed out: {what}. Terminals: {texts:?}");
}

async fn open(cx: &mut AsyncApp, item: &Item, profile: &'static str, name: &'static str) -> Term {
    with(cx, item, |app, w, cx| {
        shells::open(app, profile, name, w, cx)
    });
    let term = named(cx, item, name).1;
    wait(cx, item, "a new shell", |cx| ready(&term, cx)).await;
    term
}

async fn run(cx: &mut AsyncApp, item: &Item, term: &Term, line: &str, output: &str) {
    wait(cx, item, "a prompt", |cx| ready(term, cx)).await;
    term.update(cx, |term, cx| term.run_text(line, true, false, cx));
    let output = format!("\n{output}");
    wait(cx, item, line, |cx| {
        text(term, cx).contains(&output) && ready(term, cx)
    })
    .await;
}

fn ticks(term: &Term, cx: &App) -> u32 {
    let text = text(term, cx);
    let mut lines = text.lines().rev();
    let last = lines.find_map(|line| line.trim().strip_prefix("tick ")?.parse().ok());
    last.unwrap_or(0)
}

/// The program goes on.
async fn runs(cx: &mut AsyncApp, item: &Item, term: &Term) {
    let now = cx.update(|cx| ticks(term, cx));
    wait(cx, item, "more ticks", |cx| ticks(term, cx) > now + 1).await;
}

fn pid(cx: &mut AsyncApp, term: &Term) -> u32 {
    term.read_with(cx, |term, _| term.pid().unwrap())
}

/// Reload, or show something else, and give back the window with its new
/// workbench.
async fn swap(cx: &mut AsyncApp, item: Item, go: impl FnOnce(&mut AsyncApp, &Item)) -> Item {
    let (handle, old) = (item.0, item.1.downgrade());
    go(cx, &item);
    drop(item);
    settled(cx, "the old workbench", |_| old.upgrade().is_none()).await;
    let here = |cx: &App| items(cx).into_iter().find(|item| item.0 == handle);
    settled(cx, "the next workbench", |cx| here(cx).is_some()).await;
    let item = cx.update(|cx| here(cx).unwrap());
    draw(cx, &item, "");
    item
}

/// Close the app and start it again.
async fn again(cx: &mut AsyncApp, item: Item) -> Item {
    command(cx, &item, QUIT);
    drop(item);
    restart(cx, true, plain()).await;
    count(cx, 1, "the window after a start").await.remove(0)
}

fn panel(cx: &mut AsyncApp, item: &Item) -> Vec<Vec<(String, f32)>> {
    let round = |(name, width): (String, f32)| (name, (width * 100.).round() / 100.);
    let groups = item.1.read_with(cx, |app, _| shells::panel(app));
    let groups = groups.into_iter();
    let groups = groups.map(|group| group.into_iter().map(round).collect());
    groups.collect()
}

/// What leads Git from a shell to this window.
fn way_for_git(cx: &mut AsyncApp, item: &Item) -> Vec<(&'static str, String)> {
    let way = with(cx, item, |app, w, cx| app.git_env_of_terminal(w, cx));
    assert!(!way.is_empty());
    way
}

fn shell_count(cx: &mut AsyncApp, item: &Item) -> usize {
    item.1.read_with(cx, |app, _| shells::count(app))
}

fn expected() -> Vec<Vec<(String, f32)>> {
    vec![
        vec![("One".into(), 0.4), ("Two".into(), 0.6)],
        vec![("Three".into(), 1.)],
    ]
}

/// One shell is in an editor beside a file.
fn check_editors(cx: &mut AsyncApp, item: &Item) {
    item.1.read_with(cx, |app, _| {
        let tabs = app.tabs.iter().map(|tab| match tab {
            Tab::Terminal(page) => page.title.clone(),
            tab => tab.path().map_or(String::new(), |path| {
                path.file_name().unwrap().to_string_lossy().into_owned()
            }),
        });
        assert_eq!(tabs.collect::<Vec<_>>(), ["a.txt", "Four"]);
        assert_eq!(app.tab_name(app.active), "Four");
        assert_eq!(shells::selected(app).as_deref(), Some("One"));
        let (icon, color) = shells::face(app, "Three");
        assert_eq!(icon.as_deref(), Some("rocket"));
        assert_eq!(color.as_deref(), Some("terminal.ansiMagenta"));
    });
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let [folder, other] = ["project", "other"].map(|name| base.join(name));
    let deep = folder.join("deep");
    for dir in [&deep, &other] {
        fs::create_dir_all(dir).unwrap();
    }
    let file = folder.join("a.txt");
    fs::write(&file, "one\n").unwrap();
    fs::write(folder.join("ticks.cjs"), TICKS).unwrap();
    let home = base.join("home");
    fs::create_dir_all(&home).unwrap();
    integration::SCRIPTS.set(scripts(&home)).unwrap();
    let with_settings = |more: Value| settings(&home, more);
    let only = |folder: &PathBuf| Launch {
        project: workspace::Project::open(vec![folder.clone()]).unwrap(),
        ..plain()
    };
    configure(cx, with_settings(json!({})));
    let launch = only(&folder);
    cx.update(|cx| start(launch, Default::default(), false, None, cx));
    let item = count(cx, 1, "the first window").await.remove(0);
    with(cx, &item, |app, w, cx| {
        app.open_file(&file, None, w, cx);
        app.bottom_height = 300.;
    });

    // Two shells beside each other, one behind them, and one as an editor.
    let one = open(cx, &item, "Own", "One").await;
    let (red, node) = if cfg!(windows) {
        ("Write-Host -ForegroundColor Red 'old words'", "& $env:NODE")
    } else {
        ("printf '\\033[91mold words\\033[m\\n'", "\"$NODE\"")
    };
    run(cx, &item, &one, red, "old words").await;
    run(cx, &item, &one, "cd deep; echo inside", "inside").await;
    command(cx, &item, SPLIT);
    with(cx, &item, |app, w, cx| {
        let rename = "workbench.action.terminal.renameWithArg";
        app.run_terminal_command(rename, &json!({ "name": "Two" }), w, cx);
    });
    let two = named(cx, &item, "Two").1;
    wait(cx, &item, "the split", |cx| ready(&two, cx)).await;
    let line = format!("cd ..; {node} ticks.cjs");
    two.update(cx, |term, cx| term.run_text(&line, true, false, cx));
    open(cx, &item, "Own", "Four").await;
    command(cx, &item, TO_EDITOR);
    open(cx, &item, "Other", "Three").await;
    with(cx, &item, |app, _, cx| {
        let [one, two, three] = ["One", "Two", "Three"].map(|name| {
            let (id, _) = shells::named(app, name).unwrap();
            id
        });
        shells::widen(app, one, two, 0.4);
        shells::paint(app, three, "rocket", "terminal.ansiMagenta");
        shells::select(app, one);
        cx.notify();
    });
    runs(cx, &item, &two).await;
    check_editors(cx, &item);
    assert_eq!(panel(cx, &item), expected());

    let way = way_for_git(cx, &item);

    // A reload leaves them alone, so there is nothing to ask about.
    set(
        cx,
        with_settings(json!({ "terminal.integrated.confirmOnExit": "always" })),
    );
    let ids = [pid(cx, &one), pid(cx, &two)];
    expect(cx, &[]);
    let item = swap(cx, item, |cx, item| command(cx, item, RELOAD)).await;
    assert_eq!(named(cx, &item, "One").1, one);
    assert_eq!(way_for_git(cx, &item), way);
    assert_eq!(shell_count(cx, &item), 4);
    assert_eq!(panel(cx, &item), expected());
    check_editors(cx, &item);
    runs(cx, &item, &two).await;
    assert_eq!([pid(cx, &one), pid(cx, &two)], ids);
    run(cx, &item, &one, "echo onward", "onward").await;
    assert!(!cx.update(|cx| text(&one, cx).contains(RESTORED)));
    draw(cx, &item, "terminal-sessions-reload");

    // One of them goes to another window, with the program that it runs.
    set(cx, with_settings(json!({})));
    with(cx, &item, |app, w, cx| {
        let (id, term) = shells::named(app, "Two").unwrap();
        shells::select(app, id);
        w.focus(&term.focus_handle(cx), cx);
    });
    command(cx, &item, DETACH);
    assert_eq!(
        (shell_count(cx, &item), cx.update(|cx| shells::loose(cx))),
        (3, 1)
    );
    with(cx, &item, |app, w, cx| {
        let one = shells::named(app, "One").unwrap().1;
        assert!(one.read(cx).owns_focus(w, cx));
    });
    runs(cx, &item, &two).await;
    command(cx, &item, NEW);
    let mut list = count(cx, 2, "a second window").await;
    list.retain(|found| found.0 != item.0);
    let second = list.remove(0);
    command(cx, &second, ATTACH);
    draw(cx, &second, "terminal-sessions-attach");
    let press = |cx: &mut AsyncApp, item: &Item, key: &'static str| {
        let key = Keystroke::parse(key).unwrap();
        item.0
            .update(cx, |_, w, cx| w.dispatch_keystroke(key, cx))
            .unwrap();
        draw(cx, item, "");
    };
    press(cx, &second, "enter");
    assert_eq!(named(cx, &second, "Two").1, two);
    assert_eq!(cx.update(|cx| shells::loose(cx)), 0);
    runs(cx, &second, &two).await;
    assert_eq!(pid(cx, &two), ids[1]);
    draw(cx, &second, "terminal-sessions-moved");
    command(cx, &second, ATTACH);
    second.1.read_with(cx, |app, _| {
        let toast = app.toast.as_ref().unwrap();
        assert!(format!("{toast:?}").contains("no unattached terminals"));
    });
    // Its keys and its end belong to the new window only.
    press(cx, &second, "q");
    press(cx, &second, "enter");
    wait(cx, &second, "the end of the program", |cx| ready(&two, cx)).await;
    two.update(cx, |term, cx| term.run_text("exit", true, false, cx));
    let left = second.1.clone();
    wait(cx, &second, "the end of the shell", |cx| {
        shells::count(left.read(cx)) == 0
    })
    .await;
    drop((left, two));
    assert_eq!(shell_count(cx, &item), 3);
    command(cx, &second, CLOSE);
    drop(second);
    count(cx, 1, "the first window alone").await;

    // The next start has new shells below the old text.
    let old = pid(cx, &one);
    drop(one);
    let item = again(cx, item).await;
    let one = named(cx, &item, "One").1;
    assert_ne!(pid(cx, &one), old);
    let places = vec![vec![("One".to_owned(), 1.)], vec![("Three".to_owned(), 1.)]];
    assert_eq!(panel(cx, &item), places);
    check_editors(cx, &item);
    run(cx, &item, &one, "echo fresh", "fresh").await;
    let whole = cx.update(|cx| text(&one, cx));
    let order = ["\nold words", "\ninside", "\nonward", RESTORED, "\nfresh"].map(|text| {
        assert_eq!(whole.matches(text).count(), 1, "{text} in {whole}");
        whole.find(text).unwrap()
    });
    assert!(order.is_sorted(), "{whole}");
    one.read_with(cx, |term, _| {
        assert!(term.all_text().contains("38;5;9mold words"));
        assert_eq!(term.current_folder(), Some(deep.clone()));
    });
    with(cx, &item, |app, w, cx| {
        let id = shells::named(app, "One").unwrap().0;
        shells::select(app, id);
        let top = "workbench.action.terminal.scrollToTop";
        app.run_terminal_command(top, &Value::Null, w, cx);
    });
    draw(cx, &item, "terminal-sessions-restart");

    // What nobody used does not pile up.
    drop(one);
    let item = again(cx, item).await;
    for (name, times) in [("One", 2), ("Three", 1)] {
        let term = named(cx, &item, name).1;
        wait(cx, &item, "a shell again", |cx| ready(&term, cx)).await;
        let text = cx.update(|cx| text(&term, cx));
        assert_eq!(text.matches(RESTORED).count(), times, "{name}: {text}");
    }

    // A window with a terminal comes back after a reload and a start.
    let there = |cx: &mut AsyncApp, item: &Item| {
        item.1.read_with(cx, |app, _| {
            let windows = app.auxiliary_windows().into_iter();
            windows.map(|found| found.groups).collect::<Vec<_>>()
        })
    };
    let four = vec![vec![vec!["Four".to_owned()]]];
    command(cx, &item, TO_WINDOW);
    assert_eq!(there(cx, &item), four);
    let term = named(cx, &item, "Four").1;
    let old = pid(cx, &term);
    let item = swap(cx, item, |cx, item| command(cx, item, RELOAD)).await;
    assert_eq!(there(cx, &item), four);
    assert_eq!(pid(cx, &term), old);
    run(cx, &item, &term, "echo apart", "apart").await;
    drop(term);
    let item = again(cx, item).await;
    assert_eq!(there(cx, &item), four);
    let term = named(cx, &item, "Four").1;
    assert_ne!(pid(cx, &term), old);
    run(cx, &item, &term, "echo afresh", "afresh").await;
    drop(term);
    command(cx, &item, crate::workbench::auxiliary::RESTORE);
    assert!(there(cx, &item).is_empty());
    check_editors(cx, &item);

    // More folders in the same window leave the shells alone.
    let one = named(cx, &item, "One").1;
    let old = pid(cx, &one);
    let more = workspace::Project::open(vec![folder.clone(), other.clone()]).unwrap();
    let item = swap(cx, item, |cx, item| {
        with(cx, item, |app, w, cx| app.move_to(more, w, cx));
    })
    .await;
    assert_eq!(
        (named(cx, &item, "One").1, pid(cx, &one)),
        (one.clone(), old)
    );
    assert_eq!(shell_count(cx, &item), 3);
    run(cx, &item, &one, "echo both", "both").await;
    drop(one);
    let less = workspace::Project::open(vec![folder.clone()]).unwrap();
    let item = swap(cx, item, |cx, item| {
        with(cx, item, |app, w, cx| app.move_to(less, w, cx));
    })
    .await;
    assert_eq!(shell_count(cx, &item), 3);

    // Another folder has none of them. They are there again after it, even if
    // a profile and a folder are not.
    let show = |cx: &mut AsyncApp, item: &Item, folder: &PathBuf| {
        let project = workspace::Project::open(vec![folder.clone()]);
        with(cx, item, |app, w, cx| {
            app.open_project(project, Place::Same, w, cx)
        });
    };
    let item = swap(cx, item, |cx, item| show(cx, item, &other)).await;
    assert_eq!(shell_count(cx, &item), 0);
    let mut fewer = with_settings(json!({}));
    let profiles = &mut fewer[crate::workbench::terminals::profiles::key("profiles")];
    profiles.as_object_mut().unwrap().remove("Other");
    set(cx, fewer);
    settled(cx, "the folder to be free", |_| {
        fs::remove_dir(&deep).is_ok()
    })
    .await;
    let item = swap(cx, item, |cx, item| show(cx, item, &folder)).await;
    assert_eq!(panel(cx, &item), places);
    let one = named(cx, &item, "One").1;
    run(cx, &item, &one, "echo elsewhere", "elsewhere").await;
    one.read_with(cx, |term, _| {
        assert_eq!(term.current_folder(), Some(folder.clone()));
    });
    drop(one);

    // Only an own setting brings back those of a window that was closed.
    let close = async |cx: &mut AsyncApp, item: Item| {
        command(cx, &item, NEW);
        count(cx, 2, "a window that stays").await;
        command(cx, &item, CLOSE);
        drop(item);
        let rest = count(cx, 1, "the window that stays").await.remove(0);
        swap(cx, rest, |cx, item| show(cx, item, &folder)).await
    };
    let when = |when: &str| {
        with_settings(json!({ "terminal.integrated.persistentSessionReviveProcess": when }))
    };
    set(cx, when("onExitAndWindowClose"));
    let item = close(cx, item).await;
    assert_eq!(panel(cx, &item), places);
    set(cx, when("onExit"));
    let item = close(cx, item).await;
    assert_eq!(shell_count(cx, &item), 0);
    let shown = |cx: &mut AsyncApp, item: &Item| {
        item.1.read_with(cx, |app, _| {
            app.bottom_visible && app.bottom == Bottom::Terminal
        })
    };

    // The panel can stay closed without them, or always.
    let hide = |when: &str| with_settings(json!({ "terminal.integrated.hideOnStartup": when }));
    open(cx, &item, "Own", "Five").await;
    set(cx, hide("whenEmpty"));
    let item = again(cx, item).await;
    assert!(shell_count(cx, &item) == 1 && shown(cx, &item));
    set(cx, hide("always"));
    let item = again(cx, item).await;
    assert!(shell_count(cx, &item) == 1 && !shown(cx, &item));
    command(cx, &item, "workbench.action.terminal.focus");
    set(
        cx,
        with_settings(json!({
            "terminal.integrated.hideOnStartup": "whenEmpty",
            "terminal.integrated.persistentSessionReviveProcess": "never",
        })),
    );
    let item = again(cx, item).await;
    assert!(shell_count(cx, &item) == 0 && !shown(cx, &item));

    // Without the setting, a reload ends them as well.
    set(
        cx,
        with_settings(json!({ "terminal.integrated.enablePersistentSessions": false })),
    );
    let gone = open(cx, &item, "Own", "Six").await.downgrade();
    let item = swap(cx, item, |cx, item| command(cx, item, RELOAD)).await;
    assert_eq!(shell_count(cx, &item), 0);
    assert!(gone.upgrade().is_none());

    // A folder without trust starts nothing by itself.
    set(cx, with_settings(json!({})));
    open(cx, &item, "Own", "Seven").await;
    let marker = item.1.read_with(cx, |app, _| {
        let profile = app.workspace.project.profile().unwrap();
        profile.with_extension("trust")
    });
    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    fs::write(&marker, "restricted").unwrap();
    let item = again(cx, item).await;
    assert_eq!(shell_count(cx, &item), 0);
    fs::remove_file(&marker).unwrap();
    let item = again(cx, item).await;
    assert_eq!(shell_count(cx, &item), 0);

    // This one has no window when the app ends, and ends with it.
    let last = open(cx, &item, "Own", "Last").await;
    println!("Without a window: {}", pid(cx, &last));
    command(cx, &item, DETACH);
    assert_eq!(cx.update(|cx| shells::loose(cx)), 1);
    command(cx, &item, QUIT);
    drop((item, last));
    settled(cx, "the last window", |cx| {
        cx.global::<Windows>().open.is_empty()
    })
    .await;
    println!(
        "Verified shells that go on after a reload, in another window and in more folders, and that come back with their text, places and folders at the next start."
    );
}
