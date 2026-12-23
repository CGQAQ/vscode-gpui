//! Extensions that two folders and their workspace file recommend: the
//! question about them, the lists in the files, and one installation of all.
//! The registry is a function in this process.
use super::*;
use crate::{installed, workbench::gallery::recommend};
use gpui::AsyncApp;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicUsize, Ordering};

const LIST: &str = "workbench.extensions.action.addExtensionToWorkspaceRecommendations";
const UNLIST: &str = "workbench.extensions.action.removeExtensionFromWorkspaceRecommendations";
const IGNORE: &str = "workbench.extensions.action.ignoreRecommendation";
const UNDO: &str = "workbench.extensions.action.undoIgnoredRecommendation";
const APP: &str = "{\n\t// For everyone who works here\n\t\"recommendations\": [\n\t\t\"Local.one\", // counts\n\t\t\"local.gone\"\n\t]\n}\n";
/// Lookups for an installation. The page of an extension has its own request.
static REQUESTS: AtomicUsize = AtomicUsize::new(0);

fn package(name: &str) -> Vec<u8> {
    let manifest = json!({
        "publisher":"local", "name":name, "displayName":format!("Local {name}"),
        "version":"1.0.0", "engines":{"vscode":"*"}
    });
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("extension/package.json", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.finish().unwrap().into_inner()
}

fn docs(root: &Path) -> PathBuf {
    root.with_file_name("docs")
}

fn file(folder: &Path) -> PathBuf {
    folder.join(".vscode/extensions.json")
}

fn saved(root: &Path) -> PathBuf {
    root.with_file_name("Team.code-workspace")
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::create_dir_all(docs(root)).unwrap();
    fs::write(file(root), APP).unwrap();
    let workspace = json!({
        "folders":[{"path":"hello-world"}, {"path":"docs"}],
        "extensions":{"recommendations":["local.two"]}
    });
    fs::write(saved(root), workspace.to_string()).unwrap();
    launch.project = workspace::Project::open(vec![saved(root)]).unwrap();
    crate::registry::mock_requests(|url| {
        let params = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        let release = |name: &str| {
            json!({
                "namespace":"local", "name":name, "version":"1.0.0",
                "engines":{"vscode":"*"}, "targetPlatform":"universal",
                "files":{
                    "download":format!("https://open-vsx.org/api/{name}.vsix"),
                    "sha256":format!("https://open-vsx.org/api/{name}.sha256")
                }
            })
        };
        let answer = match url.path() {
            "/api/local/gone/1.0.0" => {
                json!({"namespace":"local", "name":"gone", "version":"1.0.0"})
            }
            "/api/v2/-/query" => {
                REQUESTS.fetch_add(1, Ordering::Relaxed);
                let name = params["extensionId"].strip_prefix("local.").unwrap();
                let found = name != "gone" && params["targetPlatform"] == "universal";
                let list = if found { vec![release(name)] } else { vec![] };
                json!({"offset":0, "totalSize":list.len(), "extensions":list})
            }
            path if path.ends_with("/universal/1.0.0") => release(path.split('/').nth(3).unwrap()),
            path => {
                let name = path.trim_start_matches("/api/");
                let (name, kind) = name.split_once('.').unwrap_or_else(|| panic!("{url}"));
                let data = package(name);
                return match kind {
                    "vsix" => data,
                    "sha256" => format!("{:x}", Sha256::digest(&data)).into_bytes(),
                    _ => panic!("Unexpected registry request {url}"),
                };
            }
        };
        serde_json::to_vec(&answer).unwrap()
    });
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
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
    let ask = |cx: &mut AsyncApp, id: &'static str, extension: &str| {
        let done = view
            .downgrade()
            .update_in(cx, |app, w, cx| {
                app.native_command(id, &json!(extension), w, cx)
            })
            .unwrap();
        assert!(done, "{id}");
        draw(cx, "");
    };
    let answer = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let read = |path: PathBuf| fs::read_to_string(path).unwrap();
    let offered = |app: &Workbench, count: usize| {
        let text = format!("the {count} recommended extensions");
        (app.recommendation_notice()).is_some_and(|question| question.contains(&text))
    };
    let page = |cx: &mut AsyncApp, id: &str| {
        let listing = crate::registry::Listing {
            id: id.to_owned(),
            version: "1.0.0".to_owned(),
            display_name: "Local page".to_owned(),
            description: String::new(),
            downloads: 0,
            ..Default::default()
        };
        view.update(cx, |app, _| {
            app.tabs
                .retain(|tab| !matches!(tab, Tab::Extension(page) if page.listing.id != id));
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| app.preview_listing(listing, w, cx))
            .unwrap();
        draw(cx, "");
    };

    // The question sends nothing and leaves the focus alone.
    wait_for!(|app: &Workbench, _: &App| offered(app, 3));
    draw(cx, "extension-recommendations-question");
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 0);
    view.update(cx, |app, _| {
        app.settings.user["extensions.ignoreRecommendations"] = json!(true);
        assert!(app.recommendation_notice().is_none() && app.lists_recommendations());
        app.settings.user["extensions.ignoreRecommendations"] = json!(false);
        app.settings.user["extensions.showRecommendationsOnlyOnDemand"] = json!(true);
        assert!(app.recommendation_notice().is_none() && !app.lists_recommendations());
        app.settings.user["extensions.showRecommendationsOnlyOnDemand"] = json!(false);
    });

    // Hide one for all workspaces, and take that back.
    ask(cx, IGNORE, "local.gone");
    view.read_with(cx, |app, _| {
        assert!(offered(app, 2) && !app.is_recommended("local.gone"));
    });
    ask(cx, UNDO, "Local.gone");
    view.read_with(cx, |app, _| assert!(offered(app, 3)));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.answer_recommendations("show", w, cx))
        .unwrap();
    draw(cx, "extension-recommendations-list");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.gallery.term(cx), "@recommended");
        assert!(app.recommendation_notice().is_none());
        assert_eq!(
            app.recommended_extensions(""),
            ["local.two", "local.one", "local.gone"]
        );
    });

    // A list in one place changes there. Comments stay.
    ask(cx, UNLIST, "local.one");
    assert_eq!(read(file(root)), APP.replace("\"Local.one\", ", ""));
    wait_for!(|app: &Workbench, _: &App| !app.is_recommended("local.one"));
    // With several places, choose some of them.
    ask(cx, LIST, "local.one");
    let rows = view.read_with(cx, |app, _| {
        let rows = app.choices.iter();
        rows.map(|row| format!("{} {}", row.title, row.detail).trim().to_owned())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        rows,
        [
            "hello-world Workspace Folder",
            "docs Workspace Folder",
            "Workspace"
        ]
    );
    key(cx, "down");
    key(cx, "space");
    key(cx, "down");
    key(cx, "space");
    draw(cx, "extension-recommendations-places");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.is_recommended("local.one"));
    assert_eq!(
        read(file(&docs(root))),
        "{\n\t\"recommendations\": [\n\t\t\"local.one\"\n\t]\n}\n"
    );
    let workspace = crate::jsonc::jsonc(&read(saved(root))).unwrap();
    assert_eq!(
        workspace["extensions"]["recommendations"],
        json!(["local.two", "local.one"])
    );
    assert!(!read(file(root)).contains("local.one"));

    // The page of an extension names it for the commands of the palette.
    page(cx, "local.gone");
    view.read_with(cx, |app, _| {
        assert!(app.recommend_available(recommend::UNWANTED));
        assert!(!app.recommend_available(recommend::UNWANTED_FOLDER));
    });
    run(cx, recommend::UNWANTED);
    key(cx, "space");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| !app.is_recommended("local.gone"));
    let lists = crate::jsonc::jsonc(&read(file(root))).unwrap();
    assert_eq!(lists["recommendations"], json!([]));
    assert_eq!(lists["unwantedRecommendations"], json!(["local.gone"]));
    // An edit by another program counts as well.
    fs::write(file(root), APP).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.is_recommended("local.gone"));

    // Open the file of a folder, or the workspace file.
    run(cx, recommend::CONFIGURE_FOLDER);
    key(cx, "enter");
    let at = |app: &Workbench, cx: &App, path: &Path, line, character| {
        app.active_path() == Some(path)
            && app.tabs[app.active].doc().is_some_and(|doc| {
                let cursor = doc.editor.read(cx).cursor_position();
                let shown = doc.selection.1;
                (cursor.line, cursor.character) == (line, character)
                    && (shown.line, shown.character) == (line as usize, character as usize)
            })
    };
    let path = file(root);
    wait_for!(|app: &Workbench, cx: &App| at(app, cx, &path, 4, 14));
    draw(cx, "extension-recommendations-file");
    run(cx, recommend::CONFIGURE);
    let path = saved(root);
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&path));

    // One click asks, a second one looks them up, a third one installs.
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 0);
    run(cx, "extensions");
    let question = "Look up the recommended extensions?";
    answer(cx, question, "Cancel");
    run(cx, recommend::INSTALL);
    wait_for!(|app: &Workbench, _: &App| app.gallery.installing.is_none());
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 0);
    answer(cx, question, "Check and Download for Review");
    answer(
        cx,
        "Trust and install 2 extensions?",
        "Install All for Workspace",
    );
    run(cx, recommend::INSTALL);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("local.one")
        && app.is_loaded("local.two")
        && app.gallery.installing.is_none());
    assert!(REQUESTS.load(Ordering::Relaxed) > 0);
    draw(cx, "extension-recommendations-installed");
    view.read_with(cx, |app, _| {
        assert_eq!(app.recommended_extensions(""), ["local.gone"]);
        let dir = app.workspace.project.profile().unwrap();
        assert_eq!(installed::list(&dir).unwrap(), app.installed);
    });
    answer(cx, question, "Check and Download for Review");
    run(cx, recommend::INSTALL);
    wait_for!(|app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|line| line.contains("Open VSX has no version of these extensions")));

    // The question comes back in another session, unless it was turned off.
    view.update(cx, |app, cx| app.reset_recommendations(cx));
    wait_for!(|app: &Workbench, _: &App| (app.recommendation_notice())
        .is_some_and(|text| text.contains("local.gone")));
    view.update(cx, |app, _| app.toast = None);
    draw(cx, "extension-recommendations-one");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.answer_recommendations("never", w, cx))
        .unwrap();
    view.update(cx, |app, cx| app.reset_recommendations(cx));
    wait_for!(|app: &Workbench, _: &App| app.is_recommended("local.gone"));
    view.read_with(cx, |app, _| assert!(app.recommendation_notice().is_none()));
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified the question about recommended extensions, their lists in folders and the workspace file, ignored ones and one reviewed installation."
    );
}
