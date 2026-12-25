//! The menus of the Extensions view, of extensions in it and on their page.
//! The registry is a function in this process.
use super::signed_registry::{Release, archive};
use super::*;
use crate::{
    installed,
    workbench::{
        developer::running,
        gallery::{shelves::Shelf, updates},
        view::popup_menu,
    },
};
use gpui::{AnyWindowHandle, AsyncApp, KeyUpEvent, PlatformInput};
use toolbars::{ButtonAction, CONTAINER};

const LOOK: &str = "local.look";
const MOVING: &str = "local.moving";
const FAR: &str = "far.linter";
const BARE: &str = "far.bare";

fn look() -> Vec<u8> {
    let manifest = json!({
        "publisher":"local", "name":"look", "displayName":"Local Look", "version":"1.0.0",
        "description":"Colors and keys", "engines":{"vscode":"*"},
        "contributes":{
            "themes":[{"id":"look-night", "label":"Look Night", "uiTheme":"vs-dark", "path":"night.json"}],
            "configuration":{"title":"Look", "properties":{
                "look.depth":{"type":"number", "default":1, "description":"How deep"}
            }},
            "keybindings":[{"command":"look.weigh", "key":"ctrl+alt+f9"}],
            "commands":[{"command":"look.weigh", "title":"Weigh It"},
                {"command":"look.first", "title":"Look First"}],
            "menus":{"extension/context":[
                {"command":"look.weigh", "group":"3_look",
                    "when":"!isBuiltinExtension && extensionStatus == installed"},
                {"command":"look.first", "group":"0_update@9",
                    "when":"extensionHasConfiguration && !inExtensionEditor"}
            ]}
        }
    });
    let manifest = serde_json::to_vec(&manifest).unwrap();
    let theme = json!({"name":"Look Night", "type":"dark", "colors":{}, "tokenColors":[]});
    archive(&[
        ("extension/package.json", &manifest),
        ("extension/night.json", theme.to_string().as_bytes()),
        ("extension/README.md", b"# Look\n"),
    ])
}

fn plain(name: &str) -> Vec<u8> {
    let manifest = json!({
        "publisher":"local", "name":name, "displayName":format!("Local {name}"),
        "version":"1.0.0", "description":format!("The {name} one"), "engines":{"vscode":"*"}
    });
    archive(&[(
        "extension/package.json",
        &serde_json::to_vec(&manifest).unwrap(),
    )])
}

fn answer(url: &url::Url) -> Vec<u8> {
    if url.path() == "/api/-/search" {
        let entry = |name: &str, files: Value| {
            json!({"namespace":"far", "name":name, "displayName":format!("Far {name}"),
                "version":"1.0.0", "description":"From the registry", "files":files})
        };
        let list = [
            entry("linter", json!({"sha256":"a", "signature":"b"})),
            entry("bare", json!({"sha256":"a"})),
        ];
        return serde_json::to_vec(&json!({"totalSize":2, "extensions":list})).unwrap();
    }
    let releases = |_: &str, name: &str| match name {
        "moving" => vec![
            Release {
                preview: true,
                ..Release::old("1.2.0")
            },
            Release::old("1.1.0"),
        ],
        _ => vec![Release::old("1.0.0")],
    };
    signed_registry::answer(url, releases, |_, _, _| panic!("Nothing is installed"))
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for (name, data) in [("look", look()), ("moving", plain("moving"))] {
        let file = root.with_file_name(format!("{name}.vsix"));
        fs::write(&file, data).unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
        fs::remove_file(file).unwrap();
    }
    fs::create_dir_all(root.join(".vscode")).unwrap();
    let list = json!({"recommendations":[FAR]});
    fs::write(root.join(".vscode/extensions.json"), list.to_string()).unwrap();
    crate::registry::mock_requests(answer);
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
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
    let read = |cx: &mut AsyncApp, inside: &str| {
        let app = view.downgrade();
        let shown = app.update_in(cx, |_, w, cx| popup_menu::shown_in(inside, w, cx));
        shown.unwrap().unwrap_or_default().join("|")
    };
    // What is gray, and what is on.
    let marks = |cx: &mut AsyncApp| {
        let app = view.downgrade();
        let marks = app.update_in(cx, |_, w, cx| popup_menu::marks(w, cx));
        marks
            .unwrap()
            .unwrap_or_default()
            .map(|names| names.join("|"))
    };
    let close = |cx: &mut AsyncApp| {
        key(cx, "escape");
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, shelf: Shelf, id: &str| {
        update(cx, &|app, w, cx| {
            extension_views_probe::reveal(app, shelf, id);
            w.focus(&app.gallery.shelves.focus(shelf).body, cx);
        });
    };
    let press = |cx: &mut AsyncApp, id: &str| {
        let id = SharedString::from(id.to_owned());
        update(cx, &|app, w, cx| {
            let focus = app.parts.links.focus(id.clone(), cx);
            w.focus(&focus, cx);
        });
        key(cx, "enter");
        // A button is pressed when the key comes up.
        let up = |_, w: &mut Window, cx: &mut gpui::App| {
            let keystroke = keystroke("enter", cx);
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        };
        handle.update(cx, up).unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let hide = |cx: &mut AsyncApp, name: &str| {
        let name = name.to_owned();
        update(cx, &|app, w, cx| {
            let (menu, name) = (CONTAINER, name.clone());
            app.button_action(&ButtonAction::Toggle { menu, name }, w, cx);
        });
    };
    // An extension adds entries, so the menu waits for the host.
    macro_rules! menu {
        ($picture:literal) => {{
            key(cx, "shift-f10");
            for _ in 0..100 {
                draw(cx, "");
                if !read(cx, "").is_empty() {
                    break;
                }
                let pause = Duration::from_millis(20);
                cx.background_executor().timer(pause).await;
            }
            draw(cx, $picture);
            let lines = read(cx, "");
            let [gray, on] = marks(cx);
            close(cx);
            (lines, gray, on)
        }};
    }

    set(cx, "window.menuStyle", json!("custom"));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(LOOK)
        && app.is_loaded(MOVING)
        && app.themes.iter().any(|theme| theme.source == LOOK));
    update(cx, &|app, w, cx| {
        app.sidebar_width = 340.;
        app.show_side(Sidebar::Extensions, w, cx);
    });

    // The title: a button, and the menu with the views above the commands.
    let ids = |cx: &mut AsyncApp| {
        draw(cx, "");
        let shown = |app: &Workbench, _: &App| app.parts.links.bars.ids("side-bar");
        view.read_with(cx, shown).join(" ")
    };
    let refresh = "workbench.extensions.action.refreshExtension";
    same!(
        ids(cx),
        format!("header-move-view-0 header-{refresh} header-extensions-more")
    );
    let title = "Views|-|Check for Extension Updates|Update All Extensions|Enable Auto Update for Extensions|-|Enable All Extensions|Disable All Installed Extensions|Show Running Extensions|Start Extension Bisect|-|Install from VSIX…|-|Load from VSIX…|Load Extension Directory…|-|Switch Extension Profile…|Open Extensions Folder";
    press(cx, "header-extensions-more");
    draw(cx, "extension-menus-title");
    same!(read(cx, ""), title);
    same!(marks(cx), ["Update All Extensions", ""]);
    let views = read(cx, "Views");
    assert!(views.starts_with("Installed|"), "{views}");
    close(cx);
    hide(cx, refresh);
    same!(ids(cx), "header-move-view-0 header-extensions-more");
    press(cx, "header-extensions-more");
    same!(read(cx, ""), format!("Refresh|-|{title}"));
    close(cx);
    hide(cx, refresh);

    // The filter button.
    let filter = |cx: &mut AsyncApp, picture: &str| {
        update(cx, &|app, w, cx| {
            app.filter_menu(gpui::point(px(200.), px(110.)), w, cx);
        });
        draw(cx, picture);
        let found = [read(cx, ""), read(cx, "Category"), read(cx, "Sort By")];
        close(cx);
        found
    };
    let [all, categories, orders] = filter(cx, "extension-menus-filter");
    same!(
        all,
        "Most Popular|Recently Published|Recommended|-|Category|-|Installed|Updates|Built-in|Enabled|Disabled|Workspace Unsupported|-|Sort By"
    );
    assert!(categories.starts_with("AI|Azure|Chat|Data Science|"));
    same!(
        orders,
        "Install Count|Rating|Name|Published Date|Updated Date"
    );

    // An installed extension has what VS Code puts between its entries.
    let rest = "Copy|Copy Extension ID|-|Settings|Keyboard Shortcuts|Apply Extension to all Profiles|-|Weigh It|-|Add to Workspace Recommendations|-|Download VSIX|Download Specific Version VSIX…";
    select(cx, Shelf::Installed, LOOK);
    let (lines, gray, on) = menu!("extension-menus-installed");
    same!(
        lines,
        format!(
            "Set Color Theme|-|Enable (Workspace)|-|Disable (Workspace)|-|Auto Update|Auto Update All (From Publisher)|Look First|-|Install Specific Version…|Uninstall|-|{rest}"
        )
    );
    same!([gray, on], ["Enable (Workspace)", ""]);
    // Pre-releases show after a check, and a link to the registry.
    update(cx, &|app, w, cx| app.command(&Cmd(updates::CHECK), w, cx));
    wait_for!(|app: &Workbench, _: &App| app.gallery.updates.checked);
    select(cx, Shelf::Outdated, MOVING);
    let (lines, ..) = menu!("extension-menus-previews");
    same!(
        lines,
        "Enable (Workspace)|-|Disable (Workspace)|-|Auto Update|Auto Update All (From Publisher)|-|Switch to Pre-Release Version|Install Specific Version…|Uninstall|-|Copy|Copy Extension ID|Copy Link|-|Apply Extension to all Profiles|-|Weigh It|-|Add to Workspace Recommendations|-|Download Pre-Release VSIX|Download VSIX|Download Specific Version VSIX…"
    );
    press(cx, "header-extensions-more");
    same!(marks(cx), ["", ""]);
    close(cx);

    // One that belongs to the editor.
    let search = |cx: &mut AsyncApp, text: &str| {
        update(cx, &|app, w, cx| app.search_for_extensions(text, w, cx));
    };
    search(cx, "@builtin ");
    wait_for!(|app: &Workbench, _: &App| {
        let shelf = app.extension_shelves().first().copied();
        shelf.is_some_and(|shelf| !app.shelf_ids(shelf).is_empty())
    });
    let (shelf, id) = view.read_with(cx, |app, _| {
        let shelf = app.extension_shelves()[0];
        let ids = app.shelf_ids(shelf);
        let own = ids.into_iter().find(|id| app.is_bundled(id));
        (shelf, own.unwrap().to_owned())
    });
    select(cx, shelf, &id);
    let (lines, gray, _) = menu!("extension-menus-builtin");
    same!(
        lines,
        "Enable (Workspace)|-|Disable (Workspace)|-|Look First|-|Install Specific Version…|Uninstall|-|Copy|Copy Extension ID|-|Settings"
    );
    same!(
        gray,
        "Enable (Workspace)|Install Specific Version…|Uninstall"
    );
    same!(
        filter(cx, "")[2],
        "Install Count|Rating|Name|Published Date|Updated Date"
    );

    // Those of the registry only have the entries of the table.
    search(cx, "far");
    wait_for!(|app: &Workbench, _: &App| app.listing(BARE).is_some());
    let shelf = view.read_with(cx, |app, _| app.extension_shelves()[0]);
    select(cx, shelf, FAR);
    let versions = "Install Specific Version…|-|Copy|Copy Extension ID|Copy Link|-";
    let downloads = "Download VSIX|Download Specific Version VSIX…";
    let (lines, gray, _) = menu!("extension-menus-listed");
    same!(
        lines,
        format!(
            "{versions}|Ignore Recommendation|Remove from Workspace Recommendations|-|{downloads}"
        )
    );
    same!(gray, "");
    select(cx, shelf, BARE);
    let (lines, ..) = menu!("extension-menus-unsigned");
    same!(
        lines,
        format!("Install|{versions}|Add to Workspace Recommendations|-|{downloads}")
    );

    // The page has buttons for the rest.
    let page = |cx: &mut AsyncApp, picture: &str| {
        update(cx, &|app, w, cx| {
            app.extension_menu(LOOK, true, gpui::point(px(500.), px(200.)), w, cx);
        });
        draw(cx, picture);
    };
    search(cx, "");
    update(cx, &|app, w, cx| app.preview_local(LOOK, w, cx));
    draw(cx, "extension-menus-page");
    page(cx, "");
    for _ in 0..100 {
        if !read(cx, "").is_empty() {
            break;
        }
        let pause = Duration::from_millis(20);
        cx.background_executor().timer(pause).await;
        draw(cx, "");
    }
    draw(cx, "extension-menus-gear");
    same!(
        read(cx, ""),
        format!("Auto Update All (From Publisher)|-|{rest}")
    );
    close(cx);

    // The running ones.
    update(cx, &|app, w, cx| app.command(&Cmd(running::OPEN), w, cx));
    update(cx, &|app, w, cx| {
        app.running_menu(LOOK, gpui::point(px(500.), px(200.)), w, cx);
    });
    draw(cx, "extension-menus-running");
    same!(
        read(cx, ""),
        "Show Extension|Copy id (local.look)|Report Issue|-|Disable (Workspace)|-|Start Extension Host Profile"
    );
    close(cx);

    let wrong = wrong.into_inner();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    println!(
        "Verified the menus of the Extensions view, of extensions in it, on their page and among the running ones, with what extensions add."
    );
}
