//! Extensions that need a trusted workspace or files on a disk, and those
//! that suit the files in this window. Nobody is asked for either list.
use super::*;
use crate::{
    installed,
    workbench::gallery::{commands, shelves::Shelf},
};
use gpui::AsyncApp;
use std::sync::atomic::{AtomicUsize, Ordering};

const IGNORE: &str = "workbench.extensions.action.ignoreRecommendation";
static REQUESTS: AtomicUsize = AtomicUsize::new(0);

fn package(name: &str, more: Value) -> Vec<u8> {
    let mut manifest = json!({
        "publisher":"local", "name":name, "displayName":format!("The {name} One"),
        "version":"1.0.0", "engines":{"vscode":"*"}
    });
    let all = manifest.as_object_mut().unwrap();
    all.extend(more.as_object().unwrap().clone());
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    zip.start_file("extension/package.json", options).unwrap();
    zip.write_all(manifest.to_string().as_bytes()).unwrap();
    zip.start_file("extension/index.js", options).unwrap();
    zip.write_all(b"exports.activate = () => {};").unwrap();
    zip.finish().unwrap().into_inner()
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("limits");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let settings = json!({"extensions.supportVirtualWorkspaces":{
        "local.partly":true, "Local.Careful":false
    }});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    fs::write(base.join("Cargo.toml"), "[workspace]\n").unwrap();
    fs::write(base.join("tool.py"), "print('hello')\n").unwrap();
    let project = workspace::Project::open(vec![base.clone()]).unwrap();
    let dir = installed::for_workspace(&base).unwrap();
    let trust = |supported: Value| json!({"untrustedWorkspaces":{"supported":supported}});
    for (name, more) in [
        ("careful", json!({"main":"./index.js"})),
        (
            "partly",
            json!({"main":"./index.js", "capabilities":{
                "untrustedWorkspaces":{"supported":"limited", "description":"No tasks"},
                "virtualWorkspaces":false
            }}),
        ),
        (
            "needy",
            json!({"main":"./index.js", "extensionDependencies":["local.careful"],
                "capabilities":trust(json!(true))}),
        ),
        (
            "free",
            json!({"main":"./index.js", "capabilities":trust(json!(true))}),
        ),
        (
            "paint",
            json!({"capabilities":{"virtualWorkspaces":{"supported":"limited"}}}),
        ),
    ] {
        let file = base.with_file_name(format!("{name}.vsix"));
        fs::write(&file, package(name, more)).unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
    }
    crate::registry::mock_requests(|url| {
        REQUESTS.fetch_add(1, Ordering::SeqCst);
        panic!("Unexpected registry request {url}");
    });
    Launch {
        project,
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

/// The titles of the lists, and what is in them.
fn shown(app: &Workbench) -> Vec<String> {
    let line = |shelf: Shelf| format!("{}: {}", shelf.title(), app.shelf_ids(shelf).join(" "));
    app.extension_shelves().into_iter().map(line).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let search = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.search_for_extensions(text, w, cx))
            .unwrap();
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("local.needy"));
    view.update(cx, |app, _| app.sidebar_width = 340.);

    // One that needs an extension can do no more than that one.
    let limits = [
        "Disabled in Restricted Mode: local.careful local.needy",
        "Limited in Restricted Mode: local.partly",
    ];
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(commands::UNSUPPORTED), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| shown(app) == limits);
    draw(cx, "extension-limits-trust");
    // The lists don't need the extension host.
    view.update(cx, |app, _| {
        app.trust.trusted = false;
        app.extensions.clear();
    });
    draw(cx, "extension-limits-restricted");
    // One more has all that can do less in this window.
    let all = "Workspace Unsupported: local.careful local.needy local.partly";
    let shelves = view.read_with(cx, |app, _| shown(app));
    assert_eq!(shelves, [&[all], &limits[..]].concat());
    view.update(cx, |app, _| app.trust.trusted = true);
    search(cx, "@workspaceUnsupported:untrustedPartial");
    assert_eq!(view.read_with(cx, |app, _| shown(app)), limits[1..]);

    // The settings know better than two of the manifests.
    search(cx, "@workspaceUnsupported:virtual");
    let all = view.read_with(cx, |app, _| shown(app));
    assert_eq!(all, ["Disabled in Virtual Workspaces: local.careful"]);
    draw(cx, "extension-limits-virtual");
    search(cx, "@workspaceUnsupported:virtualPartial");
    let all = view.read_with(cx, |app, _| shown(app));
    assert_eq!(all, ["Limited in Virtual Workspaces: local.paint"]);

    // The folder has a file for Rust. The one for Python counts once it is open.
    let (rust, python) = ("rust-lang.rust-analyzer", "ms-python.python");
    search(cx, "@recommended");
    wait_for!(|app: &Workbench, _: &App| app.other_recommendations("") == [rust]);
    let file = root.with_file_name("limits").join("tool.py");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&file, None, w, cx))
        .unwrap();
    let all = view.read_with(cx, |app, _| shown(app));
    let others = format!("Other Recommendations: {rust} {python}");
    assert_eq!(all, ["Workspace Recommendations: ".to_owned(), others]);
    let why = view.read_with(cx, |app, _| app.recommended_because(python));
    assert_eq!(why.as_deref(), Some("Recommended because of tool.py."));
    draw(cx, "extension-limits-others");
    // The usual lists have them too, until the user ignores one.
    search(cx, "");
    let row = |app: &Workbench| {
        let mut lists = shown(app).into_iter();
        lists.find(|line| line.starts_with("Recommended:"))
    };
    let both = format!("Recommended: {rust} {python}");
    assert_eq!(view.read_with(cx, |app, _| row(app)), Some(both));
    draw(cx, "extension-limits-usual");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.gallery_request(IGNORE, &json!(rust), w, cx)
        })
        .unwrap();
    let one = format!("Recommended: {python}");
    assert_eq!(view.read_with(cx, |app, _| row(app)), Some(one));
    // The workspace can hide one for everyone who works here.
    let list =
        json!({"recommendations":["local.free", "golang.go"], "unwantedRecommendations":[python]});
    let dir = root.with_file_name("limits").join(".vscode");
    fs::write(dir.join("extensions.json"), list.to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| row(app).as_deref() == Some("Recommended: golang.go"));
    assert_eq!(REQUESTS.load(Ordering::SeqCst), 0);
    println!(
        "Verified extensions that need trust or files on a disk, and recommendations for the files of a window."
    );
}
