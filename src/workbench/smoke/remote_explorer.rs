//! Remote Explorer with the views of an extension: the list of the kinds,
//! the views of one kind, help, and what stays after a restart.
use super::*;
use crate::workbench::view_locations::{PaneAction, Side};
use every_menu_probe::place_of;
use gpui::AsyncApp;
use menu_key_probe::items;

const REMOTE: &str = "workbench.view.remote";
const HELP: &str = "~remote.helpPanel";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let test = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test");
    let extension = |name: &str| test.join(name).into_os_string();
    Launch::from_args([
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
        "--extension".into(),
        extension("remote-explorer-fixture"),
        "--extension".into(),
        extension("remote-plain-fixture"),
    ])
    .unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let act = |cx: &mut AsyncApp, action: PaneAction| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.pane_action(&action, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let shown = |app: &Workbench| {
        let stack = app.stack_named(REMOTE);
        let views = stack.map(|stack| app.view_locations.shown(&stack));
        views.unwrap_or_default().join(" ").replace("places.", "")
    };
    let rows = |app: &Workbench, id: &str| app.visible_tree(id).is_some_and(|t| !t.rows.is_empty());
    let press = |cx: &mut AsyncApp, name: &str| {
        let place = place_of(name, || draw(cx, ""));
        let place = place.unwrap_or_else(|| panic!("there is no button {name}"));
        click(cx, place.x.into(), place.y.into());
        draw(cx, "");
    };

    // The icon is there before the extension runs. Without a choice the views
    // of all kinds are in the container.
    wait_for!(|app: &Workbench, _: &App| !shown(app).is_empty());
    let all = "moon jar moon.ports jar.files moon.files ~remote.helpPanel log";
    view.read_with(cx, |app, _| {
        assert_eq!(shown(app), all);
        assert_eq!(app.place_name(REMOTE), "Remote Explorer");
        let places = app.places(Side::Primary);
        let at = |id: &str| places.iter().position(|place| place == id);
        assert!(at("workbench.view.extensions") < at(REMOTE), "{places:?}");
        assert!(
            at(REMOTE) < at("workbench.view.extension.test"),
            "{places:?}"
        );
    });
    execute(cx, REMOTE);
    wait_for!(|app: &Workbench, _: &App| rows(app, "places.moon"));
    draw(cx, "remote-explorer-all");

    // The list says what there is, and the choice hides the others.
    press(cx, "Switch Remote");
    let list: Vec<_> = items();
    let titles: Vec<_> = list.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(titles, ["Moons", "Jars"]);
    let moon = list.into_iter().next().unwrap().1;
    let moon = moon.as_any().downcast_ref::<PaneAction>().unwrap().clone();
    act(cx, moon);
    let moons = "moon moon.ports moon.files ~remote.helpPanel log";
    wait_for!(|app: &Workbench, _: &App| shown(app) == moons);
    wait_for!(|app: &Workbench, _: &App| rows(app, "places.moon.files"));
    // Its button in the header asks for this kind.
    wait_for!(|app: &Workbench, _: &App| {
        app.visible_tree("places.moon")
            .and_then(|tree| tree.actions.first())
            .is_some_and(|title| title.primary.len() == 1)
    });
    draw(cx, "remote-explorer-moon");

    // These views stay in their container.
    view.read_with(cx, |app, _| {
        let stack = app.stack_named(REMOTE).unwrap();
        let menu = app.stack_menu(&stack, Some("places.moon"));
        let titles: Vec<_> = menu.choices().into_iter().map(|(title, _)| title).collect();
        assert!(titles.contains(&"Hide 'Moons'".into()), "{titles:?}");
        assert!(!titles.contains(&"Move View…".into()), "{titles:?}");
    });

    // A view of another kind that somebody opens brings its kind. The bar
    // stays at the container, although the views in it change.
    execute(cx, "places.jar.files.focus");
    let jars = "jar jar.files ~remote.helpPanel log";
    wait_for!(|app: &Workbench, _: &App| shown(app) == jars);
    wait_for!(|app: &Workbench, _: &App| rows(app, "places.jar.files"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.shown_stack(Side::Primary).unwrap().id, REMOTE);
    });
    draw(cx, "remote-explorer-jar");
    press(cx, "Switch Remote, Jars");
    assert_eq!(items().len(), 2);

    // Help is closed at first. A page of it asks before it opens.
    view.read_with(cx, |app, _| {
        assert!(!app.open_views(Side::Primary).contains(&HELP.to_owned()));
    });
    execute(cx, "~remote.helpPanel.focus");
    wait_for!(|app: &Workbench, _: &App| rows(app, HELP));
    view.read_with(cx, |app, _| {
        let tree = app.visible_tree(HELP).unwrap();
        let labels: Vec<_> = tree.rows.iter().map(|row| row.label.as_str()).collect();
        let all = [
            "Get Started",
            "Read Documentation",
            "Review Issues",
            "Report Issue",
        ];
        assert_eq!(labels, all);
    });
    draw(cx, "remote-explorer-help");

    // The choice comes back.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.start_host(w, cx));
            assert!(app.trees.is_empty());
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| shown(app) == jars);
    println!(
        "Verified Remote Explorer with the kinds of an extension, their views, a view that brings its kind, help and the choice after a restart."
    );
}
