//! The bars and the panel change places, hide and come back.
use super::*;
use crate::workbench::arrangement::{self, ActivityBar, Alignment};
use crate::workbench::parts::Part;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("arrange");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("main.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(base.join("other.txt"), "four\n").unwrap();
    let extension = root.with_file_name("arrange-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"arrange","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "viewsContainers":{"secondarySidebar":[
            {"id":"birds","title":"Birds","icon":"$(twitter)"},
            {"id":"trees","title":"Trees","icon":"$(list-tree)"}]},
          "views":{
            "birds":[{"id":"arrange.birds","name":"Birds"}],
            "trees":[{"id":"arrange.trees","name":"Trees"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, TreeItem } = require('vscode');
exports.activate = context => {
  for (const [id, names] of [['birds', ['robin', 'wren']], ['trees', ['oak', 'elm']]]) {
    context.subscriptions.push(window.registerTreeDataProvider('arrange.' + id, {
      getChildren: item => item ? [] : names,
      getTreeItem: name => new TreeItem(name),
    }));
  }
  context.subscriptions.push(commands.registerCommand('arrange.justify',
    () => commands.executeCommand('workbench.action.alignPanelJustify')));
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.txt").into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // The way through the palette, as a user goes.
    let choose = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(id, w, cx);
                assert_eq!(COMMANDS[app.choices[app.selected].index].0, id);
            })
            .unwrap();
        key(cx, "enter");
        draw(cx, "");
    };
    let edit = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
            .unwrap();
        draw(cx, "");
    };
    let explore = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_side(Sidebar::Explorer, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let part = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.focused_part(w, cx))
            .unwrap()
    };
    let icons_focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| app.parts.activity.focus.is_focused(w))
            .unwrap()
    };
    let set = |cx: &mut AsyncApp, name: &'static str, value: Value| {
        view.update(cx, |app, cx| {
            app.set_preference(false, name, value, cx);
        });
        draw(cx, "");
    };
    let value = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| app.settings.get(name, "").clone())
    };
    // Left, top, right and bottom of the text.
    let text = |cx: &mut AsyncApp| {
        draw(cx, "");
        draw(cx, "");
        let bounds = view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap();
            editor.read(cx).input_bounds()
        });
        [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()].map(f32::from)
    };
    let near = |found: [f32; 4], wanted: [f32; 4]| {
        let off = (found.iter().zip(wanted)).any(|(a, b)| (a - b).abs() > 1.5);
        assert!(!off, "Expected {wanted:?}, got {found:?}");
    };
    let size = view
        .downgrade()
        .update_in(cx, |_, w, _| w.viewport_size())
        .unwrap();
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.arrange"));
    explore(cx);
    edit(cx);
    let side = view.read_with(cx, |app, _| app.sidebar_width);
    let usual = text(cx);
    draw(cx, "arrange-usual");

    // The side bar and the activity bar change sides together.
    choose(cx, arrangement::TOGGLE_SIDE);
    let shift = 48. + side;
    near(
        text(cx),
        [usual[0] - shift, usual[1], usual[2] - shift, usual[3]],
    );
    assert_eq!(value(cx, arrangement::SIDE), "right");
    draw(cx, "arrange-right");
    let edge = width - shift + 2.;
    drag(cx, edge, 300., edge - 40., 300.);
    let wider = view.read_with(cx, |app, _| app.sidebar_width);
    assert!((wider - side - 38.).abs() < 1.5, "{side} {wider}");
    click(cx, width - 24., 35. + 48. + 24.);
    draw(cx, "");
    let shown = |cx: &mut AsyncApp| view.read_with(cx, |app, _| (app.sidebar_visible, app.sidebar));
    assert_eq!(shown(cx), (true, Sidebar::Search));
    run(cx, "workbench.action.navigateLeft");
    assert_eq!(part(cx), Some(Part::Editor));
    run(cx, "workbench.action.navigateRight");
    assert_eq!(part(cx), Some(Part::Primary));
    run(cx, "secondary");
    wait_for!(|app: &Workbench, _: &App| app.secondary.visible);
    draw(cx, "arrange-right-both");
    let wide = view.read_with(cx, |app, _| app.secondary.width);
    drag(cx, wide - 2., 300., wide + 28., 300.);
    let wider = view.read_with(cx, |app, _| app.secondary.width);
    assert!((wider - wide - 28.).abs() < 1.5, "{wide} {wider}");
    run(cx, "secondary");
    run(cx, arrangement::SIDE_LEFT);
    view.update(cx, |app, _| app.sidebar_width = side);
    explore(cx);
    edit(cx);
    near(text(cx), usual);

    // The status bar makes room for the editors.
    choose(cx, arrangement::TOGGLE_STATUS);
    near(text(cx), [usual[0], usual[1], usual[2], usual[3] + 22.]);
    press(cx, "f6");
    assert_eq!(part(cx), Some(Part::Activity));
    choose(cx, arrangement::TOGGLE_STATUS);
    near(text(cx), usual);

    // Small icons.
    set(cx, "workbench.activityBar.compact", json!(true));
    near(text(cx), [usual[0] - 12., usual[1], usual[2], usual[3]]);
    draw(cx, "arrange-compact");
    click(cx, 18., 35. + 28. + 14.);
    draw(cx, "");
    assert_eq!(shown(cx), (true, Sidebar::Search));
    // A click on the icon of the view that is shown closes the side bar.
    click(cx, 18., 35. + 28. + 14.);
    draw(cx, "");
    assert_eq!(shown(cx), (false, Sidebar::Search));
    click(cx, 18., 35. + 28. + 14.);
    draw(cx, "");
    set(
        cx,
        "workbench.activityBar.iconClickBehavior",
        json!("focus"),
    );
    edit(cx);
    click(cx, 18., 35. + 28. + 14.);
    draw(cx, "");
    assert_eq!(shown(cx), (true, Sidebar::Search));
    assert_eq!(part(cx), Some(Part::Primary));
    set(
        cx,
        "workbench.activityBar.iconClickBehavior",
        json!("toggle"),
    );
    set(cx, "workbench.activityBar.compact", json!(false));

    // The icons go into both side bars.
    choose(cx, "workbench.action.activityBarLocation.top");
    assert_eq!(value(cx, arrangement::ACTIVITY), "top");
    run(cx, "secondary");
    wait_for!(|app: &Workbench, _: &App| app.secondary.visible);
    draw(cx, "arrange-top");
    click(cx, 24., 35. + 17.);
    draw(cx, "");
    assert_eq!(shown(cx), (true, Sidebar::Explorer));
    click(cx, 24., 35. + 17.);
    draw(cx, "");
    assert_eq!(shown(cx), (true, Sidebar::Explorer));
    let aside = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let stack = app.shown_stack(crate::workbench::view_locations::Side::Secondary);
            stack.map(|stack| app.stack_heading(&stack))
        })
    };
    let wide = view.read_with(cx, |app, _| app.secondary.width);
    let before = aside(cx).unwrap();
    let at = width - wide + 4. + 8. + 16.;
    let other = if before == "Birds" { at + 32. } else { at };
    click(cx, other, 35. + 17.);
    draw(cx, "arrange-top-other");
    assert_ne!(aside(cx).unwrap(), before);
    run(cx, "workbench.action.focusActivityBar");
    assert!(icons_focused(cx));
    press(cx, "right");
    press(cx, "enter");
    assert_eq!(shown(cx), (true, Sidebar::Search));
    choose(cx, "workbench.action.activityBarLocation.bottom");
    draw(cx, "arrange-bottom");
    click(cx, 24., height - 22. - 17.);
    draw(cx, "");
    assert_eq!(shown(cx), (true, Sidebar::Explorer));

    // Hidden icons come back where they were.
    run(cx, arrangement::TOGGLE_ACTIVITY);
    let bar = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.activity_bar());
    assert_eq!(bar(cx), ActivityBar::Hidden);
    draw(cx, "arrange-hidden");
    run(cx, "workbench.action.focusActivityBar");
    assert_eq!(bar(cx), ActivityBar::Bottom);
    assert!(icons_focused(cx));
    run(cx, "secondary");
    choose(cx, "workbench.action.activityBarLocation.default");
    edit(cx);
    near(text(cx), usual);

    // The panel goes along the side bars.
    run(cx, "secondary");
    run(cx, "problems");
    let center = view
        .downgrade()
        .update_in(cx, |app, w, _| app.panel_layout(w))
        .unwrap();
    let above = text(cx);
    view.read_with(cx, |app, _| app.execute("arrange.justify"));
    wait_for!(|app: &Workbench, _: &App| app.alignment() == Alignment::Justify);
    near(text(cx), above);
    let panel = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| app.panel_layout(w))
            .unwrap()
    };
    let wide = view.read_with(cx, |app, _| app.secondary.width);
    assert_eq!(panel(cx).panel[0], width - 48.);
    draw(cx, "arrange-justify");
    run(cx, "workbench.action.focusSideBar");
    run(cx, "workbench.action.navigateDown");
    assert_eq!(part(cx), Some(Part::Panel));
    run(cx, "workbench.action.navigateUp");
    assert_eq!(part(cx), Some(Part::Primary));
    choose(cx, "workbench.action.alignPanelLeft");
    assert_eq!(panel(cx).panel[0], width - 48. - wide);
    near(text(cx), above);
    draw(cx, "arrange-align-left");
    choose(cx, "workbench.action.alignPanelRight");
    assert_eq!(panel(cx).panel[0], width - shift);
    near(text(cx), above);
    draw(cx, "arrange-align-right");

    // Only a panel in the center can take the room of the editors.
    run(cx, arrangement::MAXIMIZE);
    view.read_with(cx, |app, _| {
        assert!(!app.panel_maximized());
        let (_, text) = app.toast.as_ref().unwrap();
        assert!(text.contains("center aligned"), "{text}");
    });
    press(cx, "escape");
    choose(cx, "workbench.action.alignPanelCenter");
    let again = panel(cx);
    assert_eq!(
        (again.origin, again.editor, again.panel),
        (center.origin, center.editor, center.panel)
    );
    edit(cx);
    choose(cx, arrangement::MAXIMIZE);
    draw(cx, "arrange-maximized");
    assert_eq!(panel(cx).panel[1], height - 35. - 22.);
    assert_eq!(part(cx), Some(Part::Panel));
    press(cx, "shift-f6");
    assert_eq!(part(cx), Some(Part::Primary));
    run(cx, "workbench.action.navigateRight");
    assert_eq!(part(cx), Some(Part::Panel));
    // Closing the panel shows the editors, and opening it hides them again.
    run(cx, "panel");
    near(text(cx), [above[0], above[1], above[2], usual[3]]);
    run(cx, "panel");
    assert!(view.read_with(cx, |app, _| app.panel_maximized()));
    // So does opening a file.
    let other = view.read_with(cx, |app, _| app.workspace.root.join("other.txt"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&other, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !app.panel_maximized() && app.tabs.len() == 2);
    near(text(cx), above);
    choose(cx, panel_position::RIGHT);
    choose(cx, arrangement::TOGGLE_EDITOR);
    draw(cx, "arrange-maximized-right");
    assert!(view.read_with(cx, |app, _| app.panel_maximized()));
    choose(cx, panel_position::BOTTOM);
    assert!(view.read_with(cx, |app, _| app.panel_maximized()));
    choose(cx, arrangement::TOGGLE_EDITOR);
    near(text(cx), above);
    run(cx, "panel");
    run(cx, "secondary");

    // A list that stays open while it changes the window.
    choose(cx, arrangement::CUSTOMIZE);
    draw(cx, "arrange-customize");
    let title =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.choices[app.selected].title.clone());
    assert_eq!(
        title(cx),
        if cfg!(target_os = "macos") {
            "Activity Bar"
        } else {
            "Menu Bar"
        }
    );
    while title(cx) != "Status Bar" {
        press(cx, "down");
    }
    press(cx, "enter");
    assert_eq!(
        (title(cx).as_str(), value(cx, arrangement::STATUS)),
        ("Status Bar", json!(false))
    );
    for _ in 0..2 {
        press(cx, "down");
    }
    press(cx, "enter");
    assert_eq!(title(cx), "Right");
    draw(cx, "arrange-customize-right");
    assert!(view.read_with(cx, |app, _| app.side_right()));
    while title(cx) != "Justify" {
        press(cx, "down");
    }
    press(cx, "enter");
    assert!(view.read_with(cx, |app, _| app.alignment() == Alignment::Justify));
    // The button in the title of the list.
    click(cx, 847., 26.);
    draw(cx, "arrange-restored");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.picker, Some(Picker::Layout(_))));
        assert!(app.status_shown() && !app.side_right());
        assert_eq!(app.alignment(), Alignment::Center);
    });
    press(cx, "escape");
    assert!(view.read_with(cx, |app, _| app.picker.is_none()));
    assert_eq!(part(cx), Some(Part::Editor));
    // Typing finds a choice by its name or by its group.
    run(cx, arrangement::CUSTOMIZE);
    for name in ["m", "o", "d", "e", "s"] {
        press(cx, name);
    }
    assert_eq!(title(cx), "Full Screen");
    press(cx, "down");
    press(cx, "enter");
    assert!(view.read_with(cx, |app, _| app.zen_active()));
    assert_eq!(title(cx), "Zen Mode");
    press(cx, "enter");
    assert!(view.read_with(cx, |app, _| !app.zen_active()));
    run(cx, arrangement::CUSTOMIZE);
    assert!(view.read_with(cx, |app, _| app.picker.is_none()));

    // The buttons in the title bar.
    click(cx, 1022., 17.);
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| matches!(app.picker, Some(Picker::Layout(_)))));
    press(cx, "escape");
    for kind in ["toggles", "menu", "both"] {
        set(cx, "workbench.layoutControl.type", json!(kind));
        draw(cx, &format!("arrange-buttons-{kind}"));
    }
    println!(
        "Verified the side bar on both sides, the activity bar at each place, the status bar, panel alignment, a maximized panel and Customize Layout."
    );
}
