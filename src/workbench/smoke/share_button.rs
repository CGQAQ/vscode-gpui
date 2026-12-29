//! The button beside the command center that shares a file with the help of an
//! extension, and its line in the menu of the title bar.
use super::*;
use crate::workbench::{frame::bar, view::popup_menu};
use every_menu_probe::place_of;
use gpui::{AsyncApp, Pixels, Point};

const KEY: &str = "workbench.experimental.share.enabled";
const TOGGLE: &str = "toggle.workbench.experimental.share.enabled";
const NAME: &str = "Share...";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("sharing");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("app.js"), "one();\ntwo();\n").unwrap();
    let extension = root.with_file_name("sharing-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({
        "name":"sharing", "publisher":"fixture", "version":"1.0.0", "engines":{"vscode":"*"},
        "enabledApiProposals":["shareProvider"], "main":"./extension.cjs",
        "activationEvents":["onCommand:sharing.start"],
        "contributes":{"commands":[
            {"command":"sharing.start", "title":"Start"}, {"command":"sharing.end", "title":"End"}
        ]},
    });
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { commands, window } = require('vscode');
const { join } = require('node:path');
const { writeFileSync } = require('node:fs');
exports.activate = () => {
  let provider;
  commands.registerCommand('sharing.start', () => {
    provider = window.registerShareProvider({ scheme: 'file' }, {
      id: 'text', label: 'Copy a text', priority: 1,
      provideShare: ({ resourceUri, selection }) => {
        const text = resourceUri.path.split('/').pop() + ' ' + selection.start.line;
        writeFileSync(join(__dirname, 'shared.txt'), text);
        return text;
      },
    });
  });
  commands.registerCommand('sharing.end', () => provider.dispose());
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("app.js").into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    let button = |cx: &mut AsyncApp| -> Option<Point<Pixels>> { place_of(NAME, || draw(cx, "")) };
    let send = |cx: &mut AsyncApp, id: &str| {
        view.update(cx, |app, _| app.send(json!({"type":"command","id":id})));
    };
    let shares = |app: &Workbench| app.contributions.menus().is_some_and(|menus| menus.shares);
    let menu = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.title_bar_menu(w, cx))
            .unwrap();
        draw(cx, "");
        let items = view
            .downgrade()
            .update_in(cx, |_, w, cx| popup_menu::shown(w, cx))
            .unwrap();
        items.unwrap_or_default()
    };
    wait_for!(|app: &Workbench, _: &App| app.contributions.menus().is_some());
    // The menu can be read while the app draws it.
    view.update(cx, |app, cx| {
        app.write_preference(false, bar::MENUS, json!("custom"), cx)
            .unwrap();
        app.write_preference(false, KEY, json!(true), cx).unwrap();
        let at = Pos {
            line: 1,
            character: 2,
        };
        app.set_selection(app.active, at, at, cx);
    });
    draw(cx, "");
    // Nobody can share anything yet.
    assert_eq!(button(cx), None);
    assert!(!menu(cx).iter().any(|name| name == "Share"));
    key(cx, "escape");
    draw(cx, "");

    send(cx, "sharing.start");
    wait_for!(|app: &Workbench, _: &App| shares(app));
    // The bar can still move while other parts of it arrive.
    button(cx).expect("a button for sharing");
    draw(cx, "share-button");
    let at = button(cx).unwrap();
    click(cx, at.x.into(), at.y.into());
    // The clipboard stays as it is, because workflows allow nothing to
    // extensions.
    let shared = root.with_file_name("sharing-extension").join("shared.txt");
    wait_for!(|_: &Workbench, _: &App| {
        fs::read_to_string(&shared).is_ok_and(|text| text == "app.js 1")
    });

    // Its line in the menu takes the button away.
    assert!(menu(cx).iter().any(|name| name == "Share"));
    draw(cx, "share-menu");
    // Only one item has this letter.
    key(cx, "alt-s");
    wait_for!(|app: &Workbench, _: &App| app.settings.get(KEY, "") == false);
    assert_eq!(button(cx), None);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(TOGGLE), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.settings.get(KEY, "") == true);
    assert!(button(cx).is_some());
    send(cx, "sharing.end");
    wait_for!(|app: &Workbench, _: &App| !shares(app));
    assert_eq!(button(cx), None);
    println!(
        "Verified the button beside the command center that shares a file, and its line in the menu."
    );
}
