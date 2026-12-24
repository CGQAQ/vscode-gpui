//! The filters of the Extensions view, their suggestions and commands, and a
//! check for updates. The registry is a function in this process.
use super::*;
use crate::{
    installed::{self, enablement},
    workbench::gallery::{commands, shelves::Shelf, updates},
};
use gpui::AsyncApp;
use sha2::{Digest, Sha256};
use std::sync::Mutex;

const INSPECTOR: &str = "code-gpui.workbench-extension";
const THEME: &str = "code-gpui.paper-theme";
const HELPER: &str = "local.helper";
static REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn package(version: &str) -> Vec<u8> {
    let manifest = json!({
        "publisher":"local", "name":"helper", "displayName":"Zebra Helper", "version":version,
        "description":"Counts stripes", "categories":["Linters"], "engines":{"vscode":"*"}
    });
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("extension/package.json", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.finish().unwrap().into_inner()
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    let dir = installed::for_workspace(root).unwrap();
    let file = root.with_file_name("helper.vsix");
    fs::write(&file, package("1.0.0")).unwrap();
    installed::stage(&file, &dir).unwrap().install().unwrap();
    enablement::change(&dir, &Default::default(), HELPER, false).unwrap();
    launch.extensions =
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/paper-theme")];
    let data = package("2.0.0");
    crate::registry::mock_requests(move |url| {
        REQUESTS.lock().unwrap().push(url.to_string());
        let params = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        let release = |target: &str| {
            json!({
                "namespace":"local", "name":"helper", "version":"2.0.0",
                "engines":{"vscode":"*"}, "targetPlatform":target,
                "files":{
                    "download":"https://open-vsx.org/api/helper.vsix",
                    "sha256":"https://open-vsx.org/api/helper.sha256"
                }
            })
        };
        let entry = |name: &str| {
            json!({"namespace":"far", "name":name, "displayName":format!("Far {name}"),
                "version":"1.0.0", "description":"From the registry", "downloadCount":1200})
        };
        let answer = match url.path() {
            "/api/-/search" => {
                let name = match (params.get("category"), params.get("sortBy")) {
                    (Some(_), _) => "category",
                    (None, Some(_)) => "sorted",
                    (None, None) => "plain",
                };
                json!({"totalSize":1, "extensions":[entry(name)]})
            }
            "/api/v2/-/query" => {
                let found =
                    params["extensionId"] == HELPER && params["targetPlatform"] == "universal";
                let list = if found {
                    vec![release("universal")]
                } else {
                    vec![]
                };
                json!({"offset":0, "totalSize":list.len(), "extensions":list})
            }
            "/api/far/one/latest" => entry("one"),
            "/api/far/two/latest" => entry("two"),
            "/api/helper.vsix" => return data.clone(),
            "/api/helper.sha256" => return format!("{:x}", Sha256::digest(&data)).into_bytes(),
            path if path.starts_with("/api/local/helper/") => {
                release(path.split('/').nth(4).unwrap())
            }
            _ => panic!("Unexpected registry request {url}"),
        };
        serde_json::to_vec(&answer).unwrap()
    });
}

fn requests() -> Vec<String> {
    std::mem::take(&mut *REQUESTS.lock().unwrap())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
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
    let typed = |cx: &mut AsyncApp, text: &'static str| {
        for at in 0..text.len() {
            key(
                cx,
                if &text[at..=at] == " " {
                    "space"
                } else {
                    &text[at..=at]
                },
            );
        }
        draw(cx, "");
    };
    let term = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| app.gallery.query.read(cx).value().to_string())
    };
    // What the lists show, with their titles.
    let shown = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let line = |shelf| {
                let ids = app.shelf_ids(shelf).join(" ");
                format!("{}: {ids}", shelf.title().to_uppercase())
            };
            let shelves = app.extension_shelves();
            shelves.into_iter().map(line).collect::<Vec<_>>()
        })
    };
    let offered = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.gallery
                .suggest
                .as_ref()
                .map(|list| list.items[list.selected].clone())
        })
    };
    let pause = async |cx: &mut AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_millis(500))
            .await;
        draw(cx, "");
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded(INSPECTOR)
        && app.is_loaded(THEME)
        && app.explicitly_disabled(HELPER));
    view.update(cx, |app, _| app.sidebar_width = 320.);
    key(cx, "cmd-shift-x");
    draw(cx, "");

    // An at sign offers every filter. Nothing leaves before one is complete.
    typed(cx, "@");
    assert_eq!(offered(cx).as_deref(), Some("@builtin "));
    draw(cx, "extension-filter-suggestions");
    key(cx, "up");
    assert_eq!(offered(cx).as_deref(), Some("@category:\"visualization\" "));
    draw(cx, "extension-filter-last");
    key(cx, "down");
    typed(cx, "dis");
    assert_eq!(offered(cx).as_deref(), Some("@disabled "));
    pause(cx).await;
    key(cx, "enter");
    draw(cx, "");
    assert_eq!((term(cx).as_str(), offered(cx)), ("@disabled ", None));
    assert_eq!(shown(cx), [format!("DISABLED: {HELPER}")]);
    typed(cx, "zebra");
    assert_eq!(shown(cx), [format!("DISABLED: {HELPER}")]);
    draw(cx, "extension-filter-disabled");
    // Enter now opens the first row instead of a suggestion.
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.previewing(HELPER, true));
    key(cx, "cmd-shift-x");
    key(cx, "escape");
    draw(cx, "");
    assert_eq!(term(cx), "");
    // Escape closes the list first. Ctrl+Space brings it back.
    typed(cx, "@en");
    key(cx, "escape");
    assert_eq!((term(cx).as_str(), offered(cx)), ("@en", None));
    draw(cx, "extension-filter-help");
    key(cx, "ctrl-space");
    assert_eq!(offered(cx).as_deref(), Some("@enabled "));
    key(cx, "tab");
    draw(cx, "");
    assert_eq!(term(cx), "@enabled ");
    assert_eq!(shown(cx), [format!("ENABLED: {INSPECTOR} {THEME}")]);
    typed(cx, "@cat");
    draw(cx, "");
    // A click takes a row and leaves the focus in the field.
    click(cx, 140., 119.);
    draw(cx, "");
    assert!(
        term(cx).starts_with("@enabled @category:\""),
        "{}",
        term(cx)
    );
    typed(cx, "x");
    assert!(term(cx).ends_with("\" x"), "{}", term(cx));
    assert_eq!(requests(), [""; 0]);

    // Commands fill in the search, as in VS Code.
    for (id, text, lists) in [
        (
            commands::INSTALLED,
            "@installed ",
            format!("INSTALLED: {INSPECTOR} {HELPER}"),
        ),
        (
            commands::ENABLED,
            "@enabled ",
            format!("ENABLED: {INSPECTOR} {THEME}"),
        ),
        (
            commands::DISABLED,
            "@disabled ",
            format!("DISABLED: {HELPER}"),
        ),
    ] {
        run(cx, id);
        assert_eq!((term(cx).as_str(), shown(cx)), (text, vec![lists]));
    }
    // A theme runs nothing, and the helper is off anyway.
    run(cx, commands::UNSUPPORTED);
    assert_eq!(term(cx), "@workspaceUnsupported");
    wait_for!(|app: &Workbench, _: &App| app.shelf_ids(Shelf::Unsupported) == [INSPECTOR]);
    let titles = shown(cx);
    assert!(titles[1].starts_with("LIMITED IN RESTRICTED MODE: ") && titles.len() == 2);
    let set = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.search_for_extensions(text, w, cx))
            .unwrap();
        draw(cx, "");
    };
    set(cx, "@enabled @category:themes");
    assert_eq!(shown(cx), [format!("ENABLED: {THEME}")]);
    set(cx, "@installed category:none");
    assert_eq!(shown(cx), [format!("INSTALLED: {INSPECTOR}")]);
    set(cx, "@installed stripes");
    assert_eq!(shown(cx), [format!("INSTALLED: {HELPER}")]);
    run(cx, "extensions.sort.name");
    assert_eq!(term(cx), "@installed stripes @sort:name");

    run(cx, commands::BUILTIN);
    let builtin = shown(cx);
    assert!(
        builtin[0].starts_with("FEATURES: ") && builtin[0].contains("gpui.css-language-features")
    );
    draw(cx, "extension-filter-builtin");
    set(cx, "@builtin css");
    key(cx, "enter");
    wait_for!(
        |app: &Workbench, _: &App| app.previewing("gpui.css-language-features", true)
            && matches!(&app.tabs[app.active], Tab::Extension(page)
            if matches!(page.state, details::PageState::Ready{..}))
    );
    draw(cx, "extension-builtin-page");
    pause(cx).await;
    assert_eq!(requests(), [""; 0]);

    // Searches of the registry with an order, a category and IDs.
    macro_rules! search {
        ($expected:literal) => {{
            wait_for!(|app: &Workbench, _: &App| {
                !app.gallery.searching
                    && (app.gallery.results.iter()).any(|item| item.id == $expected)
            });
            draw(cx, "");
            requests()
        }};
    }
    run(cx, commands::POPULAR);
    assert_eq!(term(cx), "@popular ");
    let sent = search!("far.sorted");
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("query=&") && sent[0].contains("sortBy=downloadCount&sortOrder=desc"));
    draw(cx, "extension-filter-popular");
    run(cx, "extensions.sort.rating");
    assert_eq!(term(cx), "@popular @sort:rating");
    assert!(search!("far.sorted")[0].contains("sortBy=rating"));
    run(cx, commands::PUBLISHED);
    assert!(search!("far.sorted")[0].contains("sortBy=timestamp"));
    set(
        cx,
        "zig @category:\"programming languages\" @tag:build ext:.zon",
    );
    let sent = search!("far.category");
    assert!(sent[0].contains("query=zig+build+__ext_zon&"), "{sent:?}");
    assert!(sent[0].contains("category=Programming+Languages"));
    set(cx, "@id:far.one @id:far.two");
    let sent = search!("far.two");
    assert!(sent.len() == 2 && sent[0].ends_with("/api/far/one/latest"));
    assert!(view.read_with(cx, |app, _| app.gallery.results.len() == 2));
    run(cx, commands::CLEAR);
    assert_eq!(term(cx), "");

    // Updates are only listed after a check that the user starts.
    run(cx, commands::UPDATES);
    assert_eq!(shown(cx), ["AVAILABLE UPDATES: "]);
    draw(cx, "extension-filter-unchecked");
    assert_eq!(requests(), [""; 0]);
    run(cx, updates::CHECK);
    wait_for!(|app: &Workbench, _: &App| app.outdated_count() == 1);
    draw(cx, "extension-filter-outdated");
    assert_eq!(term(cx), "@outdated ");
    assert_eq!(shown(cx), [format!("AVAILABLE UPDATES: {HELPER}")]);
    assert!(requests().iter().all(|url| url.contains("/api/v2/-/query")));
    // The update goes through the same question as every installation.
    for button in ["Cancel", "Update for Workspace"] {
        cx.update(|cx| {
            answers::expect(cx, &format!("Update {HELPER} from 1.0.0 to 2.0.0?"), button);
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| app.update_extension(HELPER, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.gallery.installing.is_none());
        let updated = button != "Cancel";
        wait_for!(|app: &Workbench, _: &App| {
            (app.local_info(HELPER)).is_some_and(|ext| (ext.version == "2.0.0") == updated)
        });
    }
    assert!(cx.update(|cx| answers::done(cx)));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(INSPECTOR) && app.outdated_count() == 0);
    set(cx, "@updates");
    assert_eq!(
        shown(cx),
        [
            "AVAILABLE UPDATES: ".to_owned(),
            format!("RECENTLY UPDATED: {HELPER}")
        ]
    );
    draw(cx, "extension-filter-updated");
    set(cx, "@installed @sort:updateDate");
    assert_eq!(shown(cx), [format!("INSTALLED: {HELPER} {INSPECTOR}")]);
    println!(
        "Verified filters of the Extensions view, their suggestions and commands, built-in extensions, sorted searches and a check for updates."
    );
}
