//! What empty views show: texts, buttons and links of extensions next to those
//! of the workbench, without a folder and with one.
use super::*;
use crate::workspace::Project;
use gpui::AsyncApp;

/// A window without a folder.
pub(super) fn launch() -> Launch {
    Launch::from_args([
        "--extension".into(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("host/test/views-welcome-fixture")
            .into_os_string(),
    ])
    .unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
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
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    // The commands and pages behind the links that are on the screen.
    let links = |cx: &mut AsyncApp, picture: &str| {
        view.read_with(cx, |app, _| app.empty_views.links.borrow_mut().clear());
        draw(cx, picture);
        let links = view.read_with(cx, |app, _| {
            let links = app.empty_views.links.borrow();
            let mut links = links
                .iter()
                .map(|(href, at)| (f32::from(at.top()), f32::from(at.left()), href.clone()))
                .collect::<Vec<_>>();
            links.sort_by(|a, b| a.partial_cmp(b).unwrap());
            links
        });
        let names = links.into_iter().map(|(.., href)| {
            let name = href.trim_start_matches("command:");
            name.trim_start_matches("welcome.").to_owned()
        });
        names.collect::<Vec<_>>().join(" ")
    };
    let follow = |cx: &mut AsyncApp, href: &str| {
        links(cx, "");
        let at = view.read_with(cx, |app, _| app.empty_views.links.borrow()[href].center());
        click(cx, f32::from(at.x), f32::from(at.y));
        draw(cx, "");
    };
    let rows = |app: &Workbench, id: &str| app.visible_tree(id).map(|tree| tree.rows.len());

    // Extensions add to what the workbench says without a folder.
    wait_for!(|app: &Workbench, _: &App| !app.empty_views.list("welcome.tasks", &[]).is_empty());
    run(cx, "explorer");
    assert_eq!(links(cx, "welcome-explorer"), "folder recent add git.clone");
    run(cx, "scm");
    assert_eq!(links(cx, "welcome-changes"), "folder git.cloneRecursive");
    // None of the extensions here has a debugger.
    wait_for!(|app: &Workbench, _: &App| app.debug.languages.is_some());
    run(cx, "debug.view");
    assert_eq!(
        links(cx, "welcome-debug"),
        "add debug.installAdditionalDebuggers"
    );
    run(cx, "workbench.view.testing");
    assert_eq!(links(cx, "welcome-testing"), "add extensions");
    follow(cx, "command:extensions");
    view.read_with(cx, |app, _| {
        assert!(app.side_visible(Sidebar::Extensions));
    });

    // A folder ends the texts about it.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.workspace.project = Project::single(root.to_owned());
            app.init_trust(w, cx);
            assert!(app.start_host(w, cx));
            assert!(app.empty_views.list("welcome.tasks", &[]).is_empty());
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !app.empty_views.list("welcome.tasks", &[]).is_empty());
    run(cx, "explorer");
    assert_eq!(links(cx, ""), "");
    execute(cx, "welcome.tasks.focus");
    wait_for!(|app: &Workbench, _: &App| rows(app, "welcome.tasks") == Some(0));
    assert_eq!(
        links(cx, "welcome-tasks"),
        "add https://example.com/guide add?%5B2%5D"
    );

    // Links pass on their arguments. An empty view gets its text back.
    follow(cx, "command:welcome.add?%5B2%5D");
    wait_for!(|app: &Workbench, _: &App| rows(app, "welcome.tasks") == Some(2));
    assert_eq!(links(cx, ""), "");
    execute(cx, "welcome.clear");
    wait_for!(|app: &Workbench, _: &App| rows(app, "welcome.tasks") == Some(0));
    follow(cx, "command:welcome.add");
    wait_for!(|app: &Workbench, _: &App| rows(app, "welcome.tasks") == Some(1));

    // Some views get their content only after a click on such a button.
    for id in ["welcome.plain", "welcome.account"] {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.present_view(id, false, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.view_locations.failed.contains(id));
    }
    assert_eq!(links(cx, "welcome-account"), "signIn");
    run(cx, "scm");
    wait_for!(|app: &Workbench, _: &App| app.git_folders.asked.as_deref() == Some(app.git_root()));
    let init = source_control::start::INIT_HERE;
    assert_eq!(links(cx, "welcome-disabled"), init);
    run(cx, "explorer");
    follow(cx, "command:welcome.signIn");
    wait_for!(|app: &Workbench, _: &App| rows(app, "welcome.account") == Some(1));
    run(cx, "scm");
    assert_eq!(links(cx, "welcome-enabled"), format!("{init} signIn add"));
    println!(
        "Verified texts, buttons and links in empty views of extensions, Explorer, Source Control, Run and Debug and Testing, with and without a folder."
    );
}
