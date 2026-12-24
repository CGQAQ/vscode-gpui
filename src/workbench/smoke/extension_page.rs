//! The page of an extension: its features, the extensions that belong to it,
//! its themes, settings and shortcuts, and its other kind of version. The
//! registry is a function in this process.
use super::*;
use crate::{
    installed,
    registry::Listing,
    workbench::details::{
        PageState,
        features::{Features, RUNTIME},
    },
};
use gpui::AsyncApp;
use std::sync::Mutex;

const LOOK: &str = "local.look";
const THEME: &str = "workbench.colorTheme";
const COLORS: &str = "workbench.extensions.action.setColorTheme";
const ICONS: &str = "workbench.extensions.action.setFileIconTheme";
const PRODUCT_ICONS: &str = "workbench.extensions.action.setProductIconTheme";
const SETTINGS: &str = "workbench.extensions.action.configure";
const KEYS: &str = "workbench.extensions.action.configureKeybindings";
const PREVIEW: &str = "workbench.extensions.action.showPreReleaseVersion";
const RELEASE: &str = "workbench.extensions.action.showReleasedVersion";
static REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn requests() -> Vec<String> {
    std::mem::take(&mut *REQUESTS.lock().unwrap())
}

fn look() -> Vec<u8> {
    let manifest = json!({
        "publisher":"local", "name":"look", "displayName":"Local Look", "version":"1.0.0",
        "description":"Themes and some other features", "engines":{"vscode":"*"},
        "main":"main.js", "activationEvents":["onStartupFinished"],
        "extensionDependencies":["local.base"], "extensionPack":["local.member", "other.gone"],
        "contributes":{
            "commands":[
                {"command":"look.hello", "title":"%hello%"},
                {"command":"look.hidden", "title":"Only in the Menu of Files"}
            ],
            "menus":{
                "commandPalette":[{"command":"look.hidden", "when":"false"}],
                "explorer/context":[{"command":"look.hidden"}]
            },
            "keybindings":[{"command":"look.hello", "key":"ctrl+alt+l", "mac":"cmd+alt+l"}],
            "configuration":{"title":"Look", "properties":{
                "look.bright":{"type":"boolean", "description":"%bright%"},
                "look.names":{
                    "type":"array", "default":["one", "two"],
                    "markdownDescription":"Names for `look`. See [the page](https://example.org) and `#look.bright#`."
                }
            }},
            "colors":[{
                "id":"look.edge", "description":"The color of edges",
                "defaults":{"dark":"#3794ff", "light":"#005fb8", "highContrast":"contrastBorder"}
            }],
            "themes":[
                {"id":"look-night", "label":"Look Night", "uiTheme":"vs-dark", "path":"./night.json"},
                {"id":"look-day", "label":"Look Day", "uiTheme":"vs", "path":"./day.json"}
            ],
            "iconThemes":[{"id":"look-files", "label":"Look Files", "path":"./files.json"}],
            "productIconThemes":[{"id":"look-product", "label":"Look Product", "path":"./product.json"}]
        }
    });
    let theme = |kind: &str, color: &str| {
        let theme = json!({"type":kind, "colors":{"editor.background":color}, "tokenColors":[]});
        serde_json::to_vec(&theme).unwrap()
    };
    let icons = json!({"iconDefinitions":{}, "file":"", "hidesExplorerArrows":false});
    let texts = json!({"hello":"Say Hello", "bright":"Whether the colors are bright."});
    signed_registry::archive(&[
        (
            "extension/package.json",
            &serde_json::to_vec(&manifest).unwrap(),
        ),
        (
            "extension/package.nls.json",
            &serde_json::to_vec(&texts).unwrap(),
        ),
        ("extension/night.json", &theme("dark", "#101820")),
        ("extension/day.json", &theme("light", "#fff8e8")),
        ("extension/files.json", &serde_json::to_vec(&icons).unwrap()),
        ("extension/product.json", br#"{"iconDefinitions":{}}"#),
        ("extension/main.js", b"exports.activate = () => {};"),
        ("extension/README.md", b"# Look\n\nThemes.\n"),
    ])
}

fn simple(name: &str, needs: Value) -> Vec<u8> {
    let manifest = json!({
        "publisher":"local", "name":name, "displayName":format!("Local {name}"), "version":"1.0.0",
        "description":format!("The {name} one"), "engines":{"vscode":"*"},
        "extensionDependencies":needs
    });
    let manifest = serde_json::to_vec(&manifest).unwrap();
    signed_registry::archive(&[("extension/package.json", &manifest)])
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for (name, data) in [
        ("root", simple("root", json!([]))),
        ("base", simple("base", json!(["local.root"]))),
        ("member", simple("member", json!([]))),
        ("look", look()),
    ] {
        let file = root.with_file_name(format!("{name}.vsix"));
        fs::write(&file, data).unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
        fs::remove_file(file).unwrap();
    }
    crate::registry::mock_requests(|url| {
        REQUESTS.lock().unwrap().push(url.path().to_owned());
        let path: Vec<_> = url.path().split('/').collect();
        match path[..] {
            [_, "api", "remote", "tool", version] => {
                let file =
                    |name| format!("https://open-vsx.org/api/remote/tool/{version}/file/{name}");
                serde_json::to_vec(&json!({
                    "namespace":"remote", "name":"tool", "version":version,
                    "preRelease":version == "2.1.0", "engines":{"vscode":"*"},
                    "allVersions":{
                        "latest":"https://open-vsx.org/api/remote/tool/latest",
                        "pre-release":"https://open-vsx.org/api/remote/tool/pre-release"
                    },
                    "files":{"readme":file("README.md"), "manifest":file("package.json")}
                }))
                .unwrap()
            }
            [.., "file", "README.md"] => b"# Remote tool".to_vec(),
            [.., "file", "package.json"] => serde_json::to_vec(&json!({
                "publisher":"remote", "name":"tool",
                "contributes":{"commands":[{"command":"tool.run", "title":"Run the Tool"}]}
            }))
            .unwrap(),
            _ => {
                let releases = |_: &str, _: &str| {
                    let preview = signed_registry::Release {
                        preview: true,
                        ..signed_registry::Release::old("2.1.0")
                    };
                    vec![preview, signed_registry::Release::old("2.0.0")]
                };
                signed_registry::answer(url, releases, |_, _, _| panic!("Nothing is installed"))
            }
        }
    });
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    fn page(app: &Workbench) -> &details::ExtensionPage {
        match &app.tabs[app.active] {
            Tab::Extension(page) => page,
            _ => panic!("Expected the page of an extension"),
        }
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.preview_local(LOOK, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let ready = |app: &Workbench, _: &App| matches!(page(app).state, PageState::Ready { .. });
    let features = |app: &Workbench, _: &App| matches!(page(app).features, Features::Ready { .. });

    wait_for!(|app: &Workbench, _: &App| app.is_loaded(LOOK)
        && app.extension_runtime.contains_key(LOOK)
        && app.themes.iter().any(|theme| theme.source == LOOK));
    open(cx);
    wait_for!(ready);
    assert!(view.read_with(cx, |app, _| matches!(
        page(app).features,
        Features::Unloaded
    )));
    draw(cx, "extension-page-buttons");
    click(cx, "Features");
    wait_for!(features);
    draw(cx, "extension-page-runtime");
    view.read_with(cx, |app, _| {
        let labels = [
            RUNTIME,
            "Activation Events",
            "Colors",
            "Commands",
            "Settings",
            "Themes",
        ];
        assert_eq!(app.feature_labels(page(app)), labels);
    });
    for name in ["Commands", "Settings", "Colors"] {
        click(cx, name);
        let picture = format!("extension-page-{}", name.to_lowercase());
        // The list measures its rows while it draws them first.
        draw(cx, "");
        draw(cx, &picture);
        assert!(view.read_with(cx, |app, _| app.shown_feature(page(app)) == Some(name)));
    }
    click(cx, "Dependencies");
    draw(cx, "extension-page-dependencies");
    // This one is a dependency of the dependency.
    click(cx, "local.root");
    wait_for!(|app: &Workbench, cx: &App| app.previewing("local.root", true) && ready(app, cx));
    open(cx);
    wait_for!(ready);
    click(cx, "Extension Pack");
    draw(cx, "extension-page-pack");

    // The lists have only the themes of this extension.
    click(cx, "Set Color Theme");
    wait_for!(
        |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Themes))
            && app.choices.len() == 2
    );
    draw(cx, "extension-page-themes");
    let shown = |cx: &App| cx.global::<theme::Active>().id.clone();
    wait_for!(|_: &Workbench, cx: &App| shown(cx).starts_with("look-"));
    key(cx, "escape");
    wait_for!(|_: &Workbench, cx: &App| shown(cx) == theme::DARK);
    run(cx, COLORS);
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2);
    key(cx, "enter");
    wait_for!(|_: &Workbench, cx: &App| shown(cx).starts_with("look-"));
    view.read_with(cx, |app, cx| {
        assert_eq!(app.settings.user[THEME], json!(shown(cx)));
    });
    run(cx, "theme");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() > 5);
    key(cx, "escape");
    for (command, id) in [(ICONS, "look-files"), (PRODUCT_ICONS, "look-product")] {
        run(cx, command);
        wait_for!(|app: &Workbench, _: &App| matches!(&app.picker,
            Some(Picker::IconThemes { items, .. })
                if items.len() == 1 && items[0].id.as_deref() == Some(id)));
        key(cx, "escape");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
    }

    // Its settings and shortcuts are what the lists show then.
    run(cx, SETTINGS);
    wait_for!(|app: &Workbench, cx: &App| matches!(&app.tabs[app.active],
        Tab::Settings(page) if page.filter.read(cx).value() == "@ext:local.look"));
    draw(cx, "extension-page-settings-list");
    open(cx);
    run(cx, KEYS);
    wait_for!(|app: &Workbench, _: &App| matches!(&app.tabs[app.active],
        Tab::Shortcuts(page) if page.shown() == ["look.hidden", "look.hello"]));
    draw(cx, "extension-page-shortcuts");
    assert_eq!(requests(), Vec::<String>::new());

    // A page of the registry loads its features only when somebody looks.
    let item = Listing {
        id: "remote.tool".into(),
        display_name: "Remote Tool".into(),
        version: "2.0.0".into(),
        ..Default::default()
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| app.preview_listing(item, w, cx))
        .unwrap();
    wait_for!(ready);
    let asked = requests();
    assert!(
        !asked.iter().any(|path| path.ends_with("package.json")),
        "{asked:?}"
    );
    draw(cx, "");
    click(cx, "Features");
    wait_for!(features);
    draw(cx, "extension-page-registry");
    assert!(
        requests()
            .iter()
            .any(|path| path.ends_with("/2.0.0/file/package.json"))
    );
    view.read_with(cx, |app, _| {
        assert_eq!(app.feature_labels(page(app)), ["Commands"]);
        assert!(!app.release_available(RELEASE, "remote.tool"));
        for command in [COLORS, ICONS, PRODUCT_ICONS, SETTINGS, KEYS] {
            assert!(!app.release_available(command, "remote.tool"), "{command}");
        }
    });
    for (command, version) in [(PREVIEW, "2.1.0"), (RELEASE, "2.0.0")] {
        run(cx, command);
        wait_for!(
            |app: &Workbench, cx: &App| page(app).listing.version == version && ready(app, cx)
        );
        assert!(view.read_with(cx, |app, _| !app.release_available(command, "remote.tool")));
    }
    assert!(view.read_with(cx, |app, _| !app.is_installed("remote.tool")));
    println!(
        "Verified the features, related extensions, themes, settings, shortcuts and pre-releases on the page of an extension."
    );
}
