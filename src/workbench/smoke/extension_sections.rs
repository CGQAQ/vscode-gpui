//! The sections of the Extensions view: their order, what a screen reader
//! hears about them, the filter for what an extension adds, and the number at
//! the icon. The registry is a function in this process.
use super::signed_registry::{Release, archive};
use super::*;
use crate::{
    installed::{self, enablement},
    workbench::gallery::{auto, manage, shelves::Shelf, updates},
};
use gpui::AsyncApp;

/// Named so that no order by name looks like the right one.
const OFF: &str = "local.a-off";
const PAINT: &str = "local.b-paint";
const TONGUE: &str = "local.c-tongue";
const NEWER: &str = "local.d-newer";
const READY: &str = "local.e-ready";

fn package(name: &str, version: &str) -> Vec<u8> {
    let adds = match name {
        "b-paint" => json!({"themes":[{"label":"Night", "uiTheme":"vs-dark", "path":"./n.json"}]}),
        "c-tongue" => json!({"commands":[{"command":"tongue.show", "title":"Show"}]}),
        _ => json!({}),
    };
    let manifest = json!({
        "publisher":"local", "name":name, "version":version, "engines":{"vscode":"*"},
        "contributes":adds
    });
    let manifest = serde_json::to_vec(&manifest).unwrap();
    archive(&[
        ("extension/package.json", &manifest),
        ("extension/n.json", b"{\"colors\":{}}"),
    ])
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for id in [OFF, PAINT, TONGUE, NEWER, READY] {
        let name = id.trim_start_matches("local.");
        let file = root.with_file_name(format!("{name}.vsix"));
        fs::write(&file, package(name, "1.0.0")).unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
        fs::remove_file(file).unwrap();
    }
    enablement::change(&dir, &Default::default(), OFF, false).unwrap();
    crate::registry::mock_requests(|url| {
        let releases = |_: &str, name: &str| match name {
            "a-off" | "d-newer" | "e-ready" => vec![Release::old("1.1.0")],
            "c-tongue" => vec![Release {
                date: jiff::Timestamp::now().to_string(),
                ..Release::old("1.1.0")
            }],
            _ => vec![Release::old("1.0.0")],
        };
        signed_registry::answer(url, releases, |_, name, version| package(name, version))
    });
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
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
    let search = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.search_for_extensions(text, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let typed = |cx: &mut AsyncApp, text: &'static str| {
        for at in 0..text.len() {
            key(cx, &text[at..=at]);
        }
        draw(cx, "");
    };
    let shown = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let line =
                |shelf: Shelf| format!("{}: {}", shelf.title(), app.shelf_ids(shelf).join(" "));
            app.extension_shelves()
                .into_iter()
                .map(line)
                .collect::<Vec<_>>()
        })
    };
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    let icon = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.extension_badge());

    wait_for!(|app: &Workbench, _: &App| app.is_loaded(READY) && app.explicitly_disabled(OFF));
    view.update(cx, |app, cx| {
        app.sidebar_width = 340.;
        app.set_preference(false, "editor.accessibilitySupport", json!("on"), cx);
    });
    key(cx, "cmd-shift-x");
    draw(cx, "");
    said(cx);

    // A filter for what extensions add. It offers itself like the others.
    typed(cx, "@contthe");
    let offered = view.read_with(cx, |app, _| {
        let list = app.gallery.suggest.as_ref().unwrap();
        list.items[list.selected].clone()
    });
    assert_eq!(offered, "@contribute:themes ");
    draw(cx, "extension-sections-filter");
    key(cx, "enter");
    draw(cx, "");
    let lists = shown(cx);
    assert!(
        lists.len() == 1 && lists[0].starts_with("Installed: ") && lists[0].contains(PAINT),
        "{lists:?}"
    );
    assert!(!lists[0].contains(TONGUE), "{lists:?}");
    // The number comes once nobody types any more.
    let count = lists[0].split(' ').count() - 1;
    let expected = match count {
        1 => "1 extension found in the Installed section.".to_owned(),
        _ => format!("{count} extensions found in the Installed section."),
    };
    wait_for!(|app: &Workbench, _: &App| app.gallery.found_was_told());
    assert_eq!(said(cx), [expected]);
    draw(cx, "extension-sections-themes");
    search(cx, "@contribute:commands @installed");
    assert_eq!(shown(cx), [format!("Installed: {TONGUE}")]);

    // Nothing new: those that run come first, then the one that is off.
    let rest = format!("{PAINT} {TONGUE}");
    search(cx, "@installed");
    let plain = format!("Installed: {rest} {NEWER} {READY} {OFF}");
    assert_eq!(shown(cx), [plain]);
    assert_eq!(icon(cx), (0, String::new()));

    // An update of something that is off can wait.
    run(cx, updates::CHECK);
    wait_for!(|app: &Workbench, _: &App| app.outdated_count() == 4);
    assert_eq!(icon(cx), (3, "3 require update".to_owned()));
    // One that updates itself in some hours needs nobody.
    for id in [TONGUE, READY] {
        let done = view.downgrade().update_in(cx, |app, w, cx| {
            app.release_command(auto::TOGGLE, id, w, cx)
        });
        assert!(done.unwrap());
    }
    wait_for!(|app: &Workbench, _: &App| app.ready_version(READY) == Some("1.1.0"));
    view.update(cx, |app, _| app.toast = None);
    assert_eq!(
        icon(cx),
        (2, "1 requires update, 1 requires restart".to_owned())
    );
    said(cx);
    search(cx, "@installed");
    let sorted = format!("Installed: {TONGUE} {NEWER} {READY} {PAINT} {OFF}");
    assert_eq!(shown(cx), [sorted]);
    wait_for!(|app: &Workbench, _: &App| app.gallery.found_was_told());
    assert_eq!(said(cx), ["5 extensions found in the Installed section."]);
    draw(cx, "extension-sections-order");
    search(cx, "@restartRequired");
    assert_eq!(shown(cx), [format!("Restart Required: {READY}")]);

    // Two sections tell their numbers one after the other.
    run(cx, manage::RESTART);
    wait_for!(|app: &Workbench, _: &App| {
        let info = app.local_info(READY);
        info.is_some_and(|ext| ext.version == "1.1.0") && app.gallery.pending_install.is_none()
    });
    assert_eq!(icon(cx), (1, "1 requires update".to_owned()));
    said(cx);
    search(cx, "@updates");
    wait_for!(|app: &Workbench, _: &App| app.gallery.found_was_told());
    let two = [
        "3 extensions found in the Available Updates section.",
        "1 extension found in the Recently Updated section.",
    ];
    assert_eq!(said(cx), two);
    draw(cx, "extension-sections-updates");
    println!(
        "Verified the order of installed extensions, the filter for what they add, the number at the icon and what a screen reader hears about each section."
    );
}
