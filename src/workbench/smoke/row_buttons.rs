//! Buttons on the rows of Source Control, its graph and the results of a
//! search that somebody hides, and the way from a window of editors back to
//! the main one.
use super::{
    editor_windows_probe::{picture, strike},
    *,
};
use crate::workbench::auxiliary;
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput,
};
use menu_key_probe::{items, opened};
use source_control::{
    changes::Key,
    git_fixture::run,
    graph::{Place, VIEW},
};
use toolbars::{
    ButtonAction,
    rows::{COMMIT, GROUP, MORE, RESOURCE, SEARCH},
};

const STAGE: &str = "git.stage";
const DISMISS: &str = "search.action.remove";
const REPLACE: &str = "search.action.replace";
const TO_MAIN: &str = "View: Switch to Main Window";

pub(super) fn launch(root: &Path) -> Launch {
    let folder = root.with_file_name("garden");
    fs::create_dir_all(&folder).unwrap();
    let git = |args: &[&str]| run(&folder, args);
    git(&["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
    ] {
        git(&["config", name, value]);
    }
    fs::write(folder.join("beds.txt"), "roses\n").unwrap();
    git(&["add", "--all"]);
    git(&["commit", "-m", "Beds"]);
    fs::write(folder.join("beds.txt"), "roses\nroses and lilies\n").unwrap();
    let extension = root.with_file_name("garden-extension");
    fs::create_dir_all(&extension).unwrap();
    let package = json!({"name":"garden", "publisher":"fixture", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./extension.cjs", "activationEvents":["*"],
        "contributes":{
            "commands":[{"command":"garden.water", "title":"Water", "icon":"$(beaker)"}],
            "menus":{"scm/resourceState/context":[{"command":"garden.water", "group":"inline"}]}}});
    fs::write(extension.join("package.json"), package.to_string()).unwrap();
    let script = "const { commands, window } = require('vscode');
exports.activate = () => commands.registerCommand('garden.water', state =>
  window.showInformationMessage('watered ' + state.resourceUri.path.split('/').pop()));";
    fs::write(extension.join("extension.cjs"), script).unwrap();
    Launch {
        files: vec![folder.join("beds.txt").into()],
        project: workspace::Project::single(folder),
        disable_extensions: false,
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            // Some lists only follow while they are drawn.
            for _ in 0..250 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            wait_until!(view, cx, $condition);
        }};
    }
    let place = |app: &Workbench, menu: &'static str, name: &str| {
        let bounds = app.parts.links.button_at(menu, name);
        bounds.map(|bounds| bounds.center())
    };
    let shown = |cx: &mut AsyncApp, menu: &'static str, name: &str| {
        draw(cx, "");
        view.read_with(cx, |app, _| place(app, menu, name).is_some())
    };
    let press = |cx: &mut AsyncApp, menu: &'static str, name: &str, button: MouseButton| {
        draw(cx, "");
        let position = view.read_with(cx, |app, _| place(app, menu, name));
        let position = position.unwrap_or_else(|| panic!("{menu} shows {name}"));
        let down = MouseDownEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        // The buttons of a row come with the mouse.
        let over = MouseMoveEvent {
            position,
            ..Default::default()
        };
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::MouseMove(over), cx);
            })
            .unwrap();
        draw(cx, "");
        opened();
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // The lines of the one menu that a right click opens.
    let menu = |cx: &mut AsyncApp, menu: &'static str, name: &str| {
        press(cx, menu, name, MouseButton::Right);
        let [(lines, _)] = &opened()[..] else {
            panic!("a right click on {name} opens one menu");
        };
        lines.clone()
    };
    let choose = |cx: &mut AsyncApp, action: ButtonAction| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.button_action(&action, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let toggle = |menu: &'static str, name: &str| ButtonAction::Toggle {
        menu,
        name: name.to_owned(),
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let stored = || {
        let file = settings::profile().unwrap().join("hidden-buttons.json");
        fs::read_to_string(file).unwrap()
    };
    let row = |app: &Workbench, group: usize| {
        let mut rows = app.changes.rows.iter();
        rows.position(|row| matches!(&row.key, Key::File(own, _) if *own == group))
    };

    // A file with changes. The extension has a button beside those of Git.
    command(cx, "scm");
    let changes = source_control::groups::CHANGES;
    wait_for!(|app: &Workbench, _: &App| row(app, changes).is_some());
    view.update(cx, |app, cx| {
        app.changes.select(row(app, changes).unwrap());
        cx.notify();
    });
    wait_for!(|app: &Workbench, _: &App| place(app, RESOURCE, "garden.water").is_some());
    draw(cx, "row-buttons-before");
    assert_eq!(
        menu(cx, RESOURCE, STAGE),
        "Configure Keybinding|Hide 'Stage Changes'|-|+Open File|+Discard Changes|+Stage Changes|+Water"
    );
    choose(cx, toggle(RESOURCE, STAGE));
    choose(cx, toggle(RESOURCE, "garden.water"));
    assert!(!shown(cx, RESOURCE, STAGE) && !shown(cx, RESOURCE, "garden.water"));
    assert!(shown(cx, RESOURCE, "git.clean"));
    assert_eq!(
        stored(),
        r#"{"SCMResourceContext":["garden.water","git.stage"]}"#
    );
    // VS Code has no Reset Menu in these rows.
    assert_eq!(
        menu(cx, RESOURCE, "git.clean"),
        "Configure Keybinding|Hide 'Discard Changes'|-|+Open File|+Discard Changes|·Stage Changes|·Water"
    );
    draw(cx, "row-buttons-hidden");

    // The three dots have what is hidden, for this row.
    let rest = |cx: &mut AsyncApp, menu: &'static str| {
        press(cx, menu, MORE, MouseButton::Left);
        items()
    };
    let run = |cx: &mut AsyncApp, title: &str| {
        let entries = rest(cx, RESOURCE).into_iter();
        let (titles, actions): (Vec<_>, Vec<_>) = entries.unzip();
        assert_eq!(titles, ["Stage Changes", "Water"]);
        let at = titles.iter().position(|own| own == title).unwrap();
        let action = actions.into_iter().nth(at).unwrap();
        handle
            .update(cx, |_, w, cx| w.dispatch_action(action, cx))
            .unwrap();
        draw(cx, "");
    };
    run(cx, "Water");
    wait_for!(|app: &Workbench, _: &App| {
        app.output
            .iter()
            .any(|line| line.contains("watered beds.txt"))
    });
    run(cx, "Stage Changes");
    let staged = source_control::groups::STAGED;
    wait_for!(|app: &Workbench, _: &App| row(app, staged).is_some());

    // The row of a group has buttons of its own.
    view.update(cx, |app, cx| {
        let row = (app.changes.rows.iter()).position(|row| row.key == Key::Group(staged));
        app.changes.select(row.unwrap());
        cx.notify();
    });
    wait_for!(|app: &Workbench, _: &App| place(app, GROUP, "git.unstageAll").is_some());
    assert_eq!(
        menu(cx, GROUP, "git.unstageAll"),
        "Configure Keybinding|Hide 'Unstage All Changes'|-|+Open Staged Changes|+Unstage All Changes"
    );

    // A commit in the graph.
    wait_for!(|app: &Workbench, _: &App| {
        app.graph.rows.iter().any(|row| row.place == Place::Commit)
    });
    wait_for!(|app: &Workbench, _: &App| place(app, COMMIT, VIEW).is_some());
    assert_eq!(
        menu(cx, COMMIT, VIEW),
        "Configure Keybinding|Hide 'Open Changes'|-|+Open Changes"
    );
    choose(cx, toggle(COMMIT, VIEW));
    assert!(!shown(cx, COMMIT, VIEW));
    let titles: Vec<_> = rest(cx, COMMIT)
        .into_iter()
        .map(|(title, _)| title)
        .collect();
    assert_eq!(titles, ["Open Changes"]);
    assert!(view.read_with(cx, |app, _| app.graph.position().is_some()));
    draw(cx, "row-buttons-graph");

    // The results of a search keep one button, and forget the others.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Search, w, cx);
            app.search.replacing = true;
            let query = app.search.query.clone();
            query.update(cx, |query, cx| query.replace_all("lilies", w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !app.search.searching && !app.search.matches.is_empty());
    view.update(cx, |app, cx| {
        let last = app.found.results.rows().len() - 1;
        app.point_at_row(last);
        cx.notify();
    });
    wait_for!(|app: &Workbench, _: &App| place(app, SEARCH, REPLACE).is_some());
    assert_eq!(
        menu(cx, SEARCH, DISMISS),
        "Configure Keybinding|Hide 'Dismiss'|-|+Replace|+Dismiss"
    );
    choose(cx, toggle(SEARCH, REPLACE));
    assert!(!shown(cx, SEARCH, REPLACE) && !shown(cx, SEARCH, MORE));
    assert_eq!(
        menu(cx, SEARCH, DISMISS),
        "Configure Keybinding|-|·Replace|=Dismiss|-|Reset Menu"
    );
    draw(cx, "row-buttons-search");
    choose(cx, ButtonAction::Reset(SEARCH));
    assert!(shown(cx, SEARCH, REPLACE));
    assert!(!stored().contains(SEARCH));

    // A file of settings has the way to the page with the same settings.
    let file = view.read_with(cx, |app, _| {
        app.workspace.root.join(".vscode/settings.json")
    });
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{}\n").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&file, None, w, cx))
        .unwrap();
    let same = settings::files::SAME;
    wait_for!(|app: &Workbench, _: &App| place(app, toolbars::EDITOR, same).is_some());
    draw(cx, "row-buttons-file");
    press(cx, toolbars::EDITOR, same, MouseButton::Left);
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs.iter().any(
            |tab| matches!(tab, Tab::Settings(page) if page.scope == settings::Scope::Workspace),
        )
    });
    command(cx, "close");

    // Only a window of editors offers the way to the main one.
    let titles =
        |app: &Workbench| -> Vec<_> { app.choices.iter().map(|row| row.title.clone()).collect() };
    let asks = |app: &Workbench| matches!(app.picker, Some(Picker::Commands));
    key(cx, "cmd-shift-p");
    wait_for!(|app: &Workbench, _: &App| asks(app) && !app.choices.is_empty());
    let known = view.read_with(cx, |app, _| titles(app));
    assert!(known.iter().any(|title| title.starts_with("View: ")));
    assert!(!known.iter().any(|title| title == TO_MAIN));
    key(cx, "escape");
    draw(cx, "");
    command(cx, auxiliary::EMPTY);
    let other = |app: &Workbench| app.auxiliary_windows().first()?.window;
    wait_for!(|app: &Workbench, _: &App| other(app).is_some());
    let window = view.read_with(cx, |app, _| other(app).unwrap());
    picture(cx, window, "");
    strike(cx, window, "cmd-shift-p");
    wait_for!(|app: &Workbench, _: &App| asks(app) && !app.choices.is_empty());
    window
        .update(cx, |_, w, cx| {
            let query = view.read(cx).query.clone();
            query.update(cx, |field, cx| field.replace_all(">switch to main", w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| titles(app).first().is_some_and(|t| t == TO_MAIN));
    picture(cx, window, "row-buttons-window");
    strike(cx, window, "enter");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
    println!(
        "Verified buttons on rows of changes, commits and results of a search that a right click hides, the three dots that keep them, and the way back to the main window."
    );
}
