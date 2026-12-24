//! The start page, walkthroughs, the playground and compared notebooks as a
//! screen reader finds them.
use super::*;
use crate::workbench::{accessible_view, developer::tool::Kind, playground};

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    base: &Path,
    draw: &impl Fn(&mut AsyncApp, &str),
    key: &impl Fn(&mut AsyncApp, &'static str),
    tree: &impl Fn(&mut AsyncApp) -> Tree,
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        draw(cx, "");
    };
    let show = |cx: &mut AsyncApp, picture: &str| {
        let tree = tree(cx);
        draw(cx, picture);
        tree
    };
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());

    // The start page as a tab. Tab goes from link to link.
    command(cx, "workbench.action.closeAllEditors");
    command(cx, crate::workbench::walkthroughs::OPEN);
    let found = show(cx, "reader-start");
    assert_eq!(found.row().0, "Welcome");
    for title in ["Start", "Keyboard Shortcuts", "Walkthroughs"] {
        found.find("Heading", title);
    }
    let startup = found.find("CheckBox", "Show welcome page on startup");
    assert_eq!(startup["toggled"], "True");
    let mut stops = vec![];
    for _ in 0..40 {
        press(cx, &["tab"]);
        let name = tree(cx).row().0.to_owned();
        if stops.first() == Some(&name) {
            break;
        }
        stops.push(name);
    }
    let place = |name: &str| {
        let at = stops.iter().position(|stop| stop.starts_with(name));
        at.unwrap_or_else(|| panic!("no {name} in {stops:?}"))
    };
    let guide = place("Get Started with Code GPUI");
    assert!(place("New File…") < guide);
    assert_eq!(stops[guide + 1], "Hide");
    place("Show welcome page on startup");

    // A walkthrough: the arrows go through its steps, and Space marks one.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_guide("Setup", w, cx))
        .unwrap();
    let first = "Choose your colors";
    let found = show(cx, "reader-walkthrough");
    let page = "Walkthrough: Get Started with Code GPUI";
    assert_eq!(found.row(), (page, first));
    assert_eq!(found.cursor().unwrap()["expanded"], true);
    found.find("Heading", "Get Started with Code GPUI");
    found.find("CheckBox", "Choose your colors: Not completed");
    for (role, name) in [
        ("Link", "Welcome"),
        ("Link", "Mark Done"),
        ("Link", "Next Section"),
        ("Button", "Choose Color Theme"),
    ] {
        found.find(role, name);
    }
    said(cx);
    press(cx, &["space"]);
    let found = tree(cx);
    let mark = found.find("CheckBox", "Choose your colors: Completed");
    assert_eq!(mark["toggled"], "True");
    let words = said(cx);
    let expected = "Step Choose your colors completed";
    assert!(words.iter().any(|text| text == expected), "{words:?}");
    press(cx, &["space", "down"]);
    assert_eq!(tree(cx).row(), (page, "Add your languages"));
    tree(cx).find("CheckBox", "Choose your colors: Not completed");

    // The same as a text, with one page for each step.
    command(cx, accessible_view::VIEW);
    draw(cx, "reader-walkthrough-text");
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let panel = app.accessible_view().unwrap();
            (panel.title, panel.editor.read(cx).text().to_string())
        })
    };
    let (title, words) = text(cx);
    assert_eq!(title, format!("{page} (2 of 5)"));
    let start = "Title: Get Started with Code GPUI\nDescription: ";
    assert!(words.starts_with(start), "{words}");
    assert!(words.contains("\nAdd your languages\nMany languages have colors"));
    assert!(words.contains("\nBrowse Extensions\n- Show the extensions: "));
    command(cx, accessible_view::NEXT);
    let (title, words) = text(cx);
    assert_eq!(title, format!("{page} (3 of 5)"));
    assert!(words.starts_with("Set things up as you like\n"), "{words}");
    // The page goes on with the step that was read last.
    press(cx, &["escape"]);
    assert_eq!(tree(cx).row(), (page, "Set things up as you like"));

    // The playground: its contents, and a name for each piece of code.
    command(cx, playground::OPEN);
    let found = show(cx, "reader-playground");
    assert_eq!(found.row().0, playground::TITLE);
    found.find("Heading", playground::TITLE);
    for section in playground::SECTIONS {
        found.find("Link", section.title);
    }
    found.find("Heading", playground::SECTIONS[0].title);
    let name = format!("{}, {}", playground::TITLE, playground::SECTIONS[0].title);
    let is_piece = |node: &Value| node["label"] == *name;
    assert!(found.all().any(is_piece), "no {name}");

    // Two notebooks side by side.
    let [old, new] = ["zoo.cells", "zoo.new.cells"].map(|name| base.join(name));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.compare_files(old, new, w, cx))
        .unwrap();
    // It opens as text, which is easier to read. The cells are one step away.
    wait_for!(|app: &Workbench, _: &App| app.active_comparison().is_some());
    view.update(cx, |app, _| {
        assert!(app.compared_sketch().is_empty());
        let version = app.active_comparison().unwrap().version;
        app.compare_as_text(version, false);
    });
    wait_for!(|app: &Workbench, _: &App| !app.compared_sketch().is_empty());
    let found = show(cx, "reader-notebooks");
    found.find("Group", "2 hidden cells");
    found.find("Button", "Show Unchanged Cells");
    let metadata = found.find("Button", "Notebook Metadata");
    assert_eq!(metadata["expanded"], false);
    let open = view.read_with(cx, |app, _| app.tool_page(Kind::Welcome).is_some());
    assert!(open);
}
