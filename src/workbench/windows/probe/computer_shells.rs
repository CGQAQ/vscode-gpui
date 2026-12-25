//! Shells of another computer that go on after a reload, in another window,
//! and after a window that stopped without a word. At the next start they
//! begin again below their text. The server stays all the time.
use super::{
    computers::{PLACE, TRUST, able, package},
    starting::call,
    *,
};
use crate::{
    installed, remote,
    terminal::Terminal,
    workbench::{
        notices::model::Owner,
        terminals::{
            profiles,
            sessions::{probe as shells, there::probe as far},
        },
    },
};
use gpui::Keystroke;

const RESTORED: &str = "History restored";
const NONE: &str = "There are no unattached terminals to attach to";
const DETACH: &str = "workbench.action.terminal.detachSession";
const ATTACH: &str = "workbench.action.terminal.attachToSession";

type Term = Entity<Terminal>;

/// The window of a folder shows something, whichever workbench it has by now.
async fn shown(
    cx: &mut AsyncApp,
    root: &Path,
    what: &str,
    ready: impl Fn(&Workbench, &App) -> bool,
) -> Item {
    let find = |cx: &App| {
        let mut all = items(cx).into_iter();
        all.find(|item| item.1.read(cx).workspace.root == *root)
    };
    settled(cx, what, |cx| {
        find(cx).is_some_and(|item| ready(item.1.read(cx), cx))
    })
    .await;
    let item = cx.update(|cx| find(cx)).unwrap();
    draw(cx, &item, "");
    item
}

fn connected(app: &Workbench) -> bool {
    app.distant.reach() == distant::Reach::Here && app.shells_there().is_ok()
}

fn count_of(cx: &mut AsyncApp, item: &Item) -> usize {
    item.1.read_with(cx, |app, _| shells::count(app))
}

fn named(cx: &mut AsyncApp, item: &Item, name: &str) -> Term {
    let found = item.1.read_with(cx, |app, _| shells::named(app, name));
    found
        .unwrap_or_else(|| panic!("There is no terminal {name}"))
        .1
}

async fn says(cx: &mut AsyncApp, item: &Item, term: &Term, text: &str) {
    let all = |cx: &App| term.read(cx).all_text().replace("\r\n", "\n");
    for _ in 0..400 {
        if cx.update(|cx| all(cx)).contains(text) {
            return draw(cx, item, "");
        }
        let pause = Duration::from_millis(25);
        cx.background_executor().timer(pause).await;
    }
    panic!("No {text} in {}", cx.update(|cx| all(cx)));
}

fn type_in(cx: &mut AsyncApp, term: &Term, line: &str) {
    term.update(cx, |term, cx| term.run_text(line, true, false, cx));
}

async fn open(cx: &mut AsyncApp, item: &Item, profile: &'static str, name: &'static str) -> Term {
    with(cx, item, |app, w, cx| {
        shells::open(app, profile, name, w, cx)
    });
    let term = named(cx, item, name);
    says(cx, item, &term, "there ").await;
    settled(cx, "its number", |cx| term.read(cx).kept().is_some()).await;
    term
}

fn number(cx: &mut AsyncApp, term: &Term) -> u32 {
    term.read_with(cx, |term, _| term.kept().unwrap().pid)
}

/// The groups of the panel, the tabs, and what somebody has painted.
fn places(app: &Workbench) -> (Vec<Vec<(String, f32)>>, Vec<String>) {
    let round = |(name, width): (String, f32)| (name, (width * 100.).round() / 100.);
    let groups = shells::panel(app).into_iter();
    let groups = groups.map(|group| group.into_iter().map(round).collect());
    let tabs = (0..app.tabs.len()).map(|ix| app.tab_name(ix));
    (groups.collect(), tabs.collect())
}

fn all_places() -> (Vec<Vec<(String, f32)>>, Vec<String>) {
    let groups = vec![
        vec![("One".into(), 0.4), ("Two".into(), 0.6)],
        vec![("Three".into(), 1.)],
    ];
    (groups, vec!["notes.txt".into(), "Four".into()])
}

fn select(cx: &mut AsyncApp, item: &Item, name: &str) {
    with(cx, item, |app, w, cx| {
        let (id, term) = shells::named(app, name).unwrap();
        shells::select(app, id);
        w.focus(&term.focus_handle(cx), cx);
    });
}

fn press(cx: &mut AsyncApp, item: &Item, key: &'static str) {
    let key = Keystroke::parse(key).unwrap();
    item.0
        .update(cx, |_, w, cx| w.dispatch_keystroke(key, cx))
        .unwrap();
    draw(cx, item, "");
}

/// Ask for shells without a window. False if there are none.
async fn offers(cx: &mut AsyncApp, item: &Item) -> bool {
    with(cx, item, |app, w, cx| {
        app.toast = None;
        app.command(&Cmd(ATTACH), w, cx);
    });
    let asks = |app: &Workbench| matches!(app.picker, Some(Picker::Terminal(_)));
    let none = |app: &Workbench| format!("{:?}", app.toast).contains(NONE);
    let app = item.1.clone();
    settled(cx, "an answer about shells", |cx| {
        asks(app.read(cx)) || none(app.read(cx))
    })
    .await;
    draw(cx, item, "");
    item.1.read_with(cx, |app, _| asks(app))
}

/// The process between the app and the other computer stops.
async fn lose(cx: &mut AsyncApp, item: &Item) {
    let go_on = item.1.read_with(cx, |app, _| app.distant.crash());
    let app = item.1.clone();
    settled(cx, "a lost connection", |cx| {
        app.read(cx).distant.reach() == distant::Reach::Lost
    })
    .await;
    item.1.update(cx, |app, _| go_on(&mut app.distant));
}

pub(super) async fn exercise(cx: &mut AsyncApp) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there))
        .unwrap()
        .join("files");
    fs::create_dir_all(there.join("deep")).unwrap();
    fs::write(there.join("notes.txt"), "one\n").unwrap();
    let text = there.to_str().unwrap().replace('\\', "/");
    let text = format!("/{}", text.trim_start_matches('/'));
    let folder = &remote::path(PLACE, &text).unwrap();
    let deep = &folder.join("deep");
    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("local.remote.vsix"), package()).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let node = std::env::var("CODE_GPUI_NODE").expect("a program that both sides have");
    let shell = |name: &str| json!({"path": node, "args": [fixture.join("shell.mjs"), name]});
    let settings = |revive: &str| {
        json!({
            (profiles::key("defaultProfile")): "First",
            (profiles::key("profiles")): { "First": shell("first"), "Second": shell("second") },
            "terminal.integrated.persistentSessionReviveProcess": revive,
        })
    };
    configure(cx, settings("onExit"));

    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    expect(cx, &[(TRUST, "Trust Workspace")]);
    let address = remote::uri(folder).unwrap();
    call(
        cx,
        "",
        ["-r", "--folder-uri", &address].map(Into::into).into(),
    )
    .await;
    let item = shown(cx, folder, "the folder over there", |app, cx| {
        asked(cx) && app.is_trusted() && connected(app)
    })
    .await;
    with(cx, &item, |app, w, cx| {
        app.open_file(&folder.join("notes.txt"), None, w, cx);
        app.bottom_height = 300.;
    });
    let item = {
        drop(item);
        shown(cx, folder, "the file", |app, _| texts(app) == ["one\n"]).await
    };

    // Two shells beside each other, one behind them, and one as an editor.
    let one = open(cx, &item, "First", "One").await;
    command(cx, &item, "workbench.action.terminal.split");
    with(cx, &item, |app, w, cx| {
        let rename = "workbench.action.terminal.renameWithArg";
        app.run_terminal_command(rename, &json!({ "name": "Two" }), w, cx);
    });
    let two = named(cx, &item, "Two");
    says(cx, &item, &two, "there ").await;
    open(cx, &item, "First", "Four").await;
    command(cx, &item, "workbench.action.terminal.moveToEditor");
    open(cx, &item, "Second", "Three").await;
    with(cx, &item, |app, _, cx| {
        let [one, two, three] =
            ["One", "Two", "Three"].map(|name| shells::named(app, name).unwrap().0);
        shells::widen(app, one, two, 0.4);
        shells::paint(app, three, "rocket", "terminal.ansiMagenta");
        shells::select(app, one);
        cx.notify();
    });
    item.1
        .read_with(cx, |app, _| assert_eq!(places(app), all_places()));

    // A reload leaves them alone. They go on while nobody listens.
    type_in(cx, &one, "print old words");
    says(cx, &item, &one, "\nold words").await;
    type_in(cx, &two, "later while the window was away");
    let ids = [number(cx, &one), number(cx, &two)];
    expect(cx, &[]);
    let old = item.1.downgrade();
    command(cx, &item, RELOAD);
    drop(item);
    settled(cx, "the old workbench", |_| old.upgrade().is_none()).await;
    let item = shown(cx, folder, "the window after a reload", |app, _| {
        connected(app) && app.tabs.len() == 2
    })
    .await;
    assert_eq!(named(cx, &item, "One"), one);
    item.1.read_with(cx, |app, _| {
        assert_eq!(places(app), all_places());
        assert_eq!(shells::selected(app).as_deref(), Some("One"));
    });
    says(cx, &item, &two, "\nwhile the window was away").await;
    assert_eq!([number(cx, &one), number(cx, &two)], ids);
    type_in(cx, &one, "print onward");
    says(cx, &item, &one, "\nonward").await;
    let once = cx.update(|cx| one.read(cx).all_text().matches("\nold words").count());
    assert_eq!(once, 1);
    draw(cx, &item, "remote-sessions-reload");

    // One of them leaves this window and goes on in another one.
    select(cx, &item, "Two");
    command(cx, &item, DETACH);
    drop(two);
    assert_eq!(count_of(cx, &item), 3);
    with(cx, &item, |app, w, cx| {
        let project = workspace::Project::open(vec![deep.clone()]);
        app.open_project(project, windows::Place::New, w, cx);
    });
    let second = shown(cx, deep, "a second window", |app, _| {
        app.is_trusted() && connected(app)
    })
    .await;
    assert!(offers(cx, &second).await);
    draw(cx, &second, "remote-sessions-attach");
    press(cx, &second, "enter");
    let two = named(cx, &second, "Two");
    says(cx, &second, &two, "\nwhile the window was away").await;
    assert_eq!(number(cx, &two), ids[1]);
    type_in(cx, &two, "print in another window");
    says(cx, &second, &two, "\nin another window").await;
    draw(cx, &second, "remote-sessions-moved");
    assert!(!offers(cx, &second).await);
    type_in(cx, &two, "exit 0");
    let left = second.1.clone();
    settled(cx, "the end of the shell", |cx| {
        shells::count(left.read(cx)) == 0
    })
    .await;
    drop((left, two));
    command(cx, &second, CLOSE);
    drop(second);
    drop(count(cx, 1, "the first window alone").await);

    // The next start has new shells below the old text.
    drop(one);
    command(cx, &item, QUIT);
    drop(item);
    restart(cx, true, able()).await;
    let fewer = |app: &Workbench| {
        let (mut groups, tabs) = all_places();
        groups[0] = vec![("One".into(), 1.)];
        places(app) == (groups, tabs)
    };
    let item = shown(cx, folder, "the shells after a start", |app, _| fewer(app)).await;
    let one = named(cx, &item, "One");
    says(cx, &item, &one, "\nthere ").await;
    settled(cx, "its number", |cx| one.read(cx).kept().is_some()).await;
    assert_ne!(number(cx, &one), ids[0]);
    type_in(cx, &one, "print fresh");
    says(cx, &item, &one, "\nfresh").await;
    let whole = cx.update(|cx| one.read(cx).all_text());
    let order = ["\nold words", "\nonward", RESTORED, "\nfresh"].map(|text| {
        assert_eq!(whole.matches(text).count(), 1, "{text} in {whole}");
        whole.find(text).unwrap()
    });
    assert!(order.is_sorted(), "{whole}");
    let face = item.1.read_with(cx, |app, _| shells::face(app, "Three"));
    let painted = ("rocket", "terminal.ansiMagenta");
    let painted = (Some(painted.0.to_owned()), Some(painted.1.to_owned()));
    assert_eq!(face, painted);
    draw(cx, &item, "remote-sessions-restart");

    // Nothing is stored when the window stops without a word. The server has
    // the shells and their places.
    configure(cx, settings("never"));
    let own = item.1.clone();
    settled(cx, "the places on the server", |cx| {
        let app = own.read(cx);
        let never = app
            .settings
            .get("terminal.integrated.persistentSessionReviveProcess", "");
        far::is_arranged(app) && *never == "never"
    })
    .await;
    drop(own);
    // The tab of a shell is saved now and then.
    cx.background_executor().timer(Duration::from_secs(2)).await;
    let ids = [number(cx, &one)];
    drop(one);
    with(cx, &item, |app, w, cx| {
        far::lose(app, cx);
        app.command(&Cmd(QUIT), w, cx);
    });
    drop(item);
    restart(cx, true, able()).await;
    let item = shown(
        cx,
        folder,
        "the shells that the server has kept",
        |app, _| fewer(app),
    )
    .await;
    let one = named(cx, &item, "One");
    says(cx, &item, &one, "\nfresh").await;
    assert_eq!(number(cx, &one), ids[0]);
    let face = item.1.read_with(cx, |app, _| shells::face(app, "Three"));
    assert_eq!(face, painted);
    type_in(cx, &one, "print found again");
    says(cx, &item, &one, "\nfound again").await;
    draw(cx, &item, "remote-sessions-found");

    // Without a connection, a program ends as soon as there is one again.
    lose(cx, &item).await;
    select(cx, &item, "Three");
    command(cx, &item, "workbench.action.terminal.kill");
    let own = item.1.clone();
    settled(cx, "a closed terminal", |cx| {
        shells::count(own.read(cx)) == 2
    })
    .await;
    drop(own);
    with(cx, &item, |app, w, cx| {
        let id = app.notices.list.owned(Owner::Connection).unwrap();
        let buttons = &app.notices.list.get(id).unwrap().buttons;
        let ix = buttons.iter().position(|button| button.label == "Retry");
        app.press_notice(id, ix.unwrap(), w, cx);
    });
    let own = item.1.clone();
    settled(cx, "the next connection", |cx| connected(own.read(cx))).await;
    drop(own);
    let mut rounds = 0;
    while offers(cx, &item).await {
        press(cx, &item, "escape");
        rounds += 1;
        assert!(rounds < 5, "the program of a closed terminal goes on");
    }

    // Nobody could end them when the app went. So the next start has them.
    configure(cx, settings("onExit"));
    let own = item.1.clone();
    settled(cx, "the setting", |cx| {
        let app = own.read(cx);
        *app.settings
            .get("terminal.integrated.persistentSessionReviveProcess", "")
            == "onExit"
    })
    .await;
    drop(own);
    lose(cx, &item).await;
    drop(one);
    command(cx, &item, QUIT);
    drop(item);
    restart(cx, true, able()).await;
    let item = shown(
        cx,
        folder,
        "the shells after a lost connection",
        |app, _| places(app).0 == [[("One".to_owned(), 1.)]] && app.tabs.len() == 2,
    )
    .await;
    let one = named(cx, &item, "One");
    says(cx, &item, &one, "\nfound again").await;
    settled(cx, "its number", |cx| one.read(cx).kept().is_some()).await;
    assert_eq!(number(cx, &one), ids[0]);
    assert!(!cx.update(|cx| one.read(cx).all_text().contains(RESTORED)));
    drop(one);
    drop(item);
    println!(
        "Verified shells of another computer that go on after a reload, in another window, after a crash and after a lost connection, and that come back with their text and places at the next start."
    );
}
