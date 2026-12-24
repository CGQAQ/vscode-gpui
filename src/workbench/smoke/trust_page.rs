//! The page about trust, folders that are trusted because of others, and the
//! questions before strange files open.
use super::*;
use crate::workbench::developer::tool::Kind;
use gpui::AsyncApp;

const PAGE: &str = "workbench.trust.manage";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("trust");
    fs::create_dir_all(base.join("inside/project")).unwrap();
    fs::create_dir_all(base.join("other")).unwrap();
    fs::write(base.join("inside/project/a.txt"), "a\n").unwrap();
    fs::write(base.join("other/strange.txt"), "strange\n").unwrap();
    Launch {
        project: workspace::Project::single(
            workspace::canonicalize(base.join("inside/project")).unwrap(),
        ),
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = workspace::canonicalize(root.with_file_name("trust")).unwrap();
    let [inside, project, other] =
        ["inside", "inside/project", "other"].map(|name| base.join(name));
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    macro_rules! with {
        ($cx:expr, |$app:ident, $w:ident, $c:ident| $what:expr) => {{
            let result = view
                .downgrade()
                .update_in($cx, |$app: &mut Workbench, $w, $c| $what)
                .unwrap();
            draw($cx, "");
            result
        }};
    }
    let run =
        |cx: &mut AsyncApp, id: &'static str| with!(cx, |app, w, c| app.command(&Cmd(id), w, c));
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let trusted = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.trust.trusted);
    let listed = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let list = app.trust.list.iter();
            list.map(|entry| entry.path.clone()).collect::<Vec<_>>()
        })
    };
    let page = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tool_shown(Kind::Trust));
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    cx.update(answers::install);
    view.update(cx, |app, _| app.trust.asks = true);

    // The page of a window that nobody trusts any more.
    assert!(trusted(cx));
    with!(cx, |app, w, c| app.switch_trust(w, c));
    assert!(!trusted(cx));
    run(cx, PAGE);
    assert!(page(cx) && listed(cx).is_empty());
    draw(cx, "trust-page-restricted");

    // Ctrl+Enter answers for this folder.
    press(cx, "cmd-enter");
    assert!(trusted(cx));
    assert_eq!(listed(cx), std::slice::from_ref(&project));
    draw(cx, "trust-page-trusted");

    // A folder around it counts too, until somebody says no to this one.
    with!(cx, |app, w, c| app.trust_folders(
        std::slice::from_ref(&inside),
        None,
        w,
        c
    ));
    assert_eq!(listed(cx), [inside.clone(), project.clone()]);
    press(cx, "end");
    press(cx, "delete");
    assert_eq!(listed(cx), std::slice::from_ref(&inside));
    assert!(trusted(cx) && view.read_with(cx, |app, _| app.trusted_by_others()));
    draw(cx, "trust-page-inherited");
    press(cx, "cmd-enter");
    assert!(!trusted(cx));
    press(cx, "cmd-enter");
    assert!(trusted(cx));
    assert_eq!(listed(cx), [inside.clone(), project.clone()]);
    press(cx, "end");
    press(cx, "delete");
    assert!(trusted(cx));
    press(cx, "home");
    press(cx, "delete");
    assert!(!trusted(cx) && listed(cx).is_empty());

    // A no to this folder doesn't outlive a yes to the one around it.
    with!(cx, |app, w, c| app.set_trust(false, w, c));
    let parent = view.read_with(cx, |app, _| app.parent_folder().map(Path::to_owned));
    assert_eq!(parent.as_ref(), Some(&inside));
    with!(cx, |app, w, c| app.trust_folders(
        std::slice::from_ref(&inside),
        None,
        w,
        c
    ));
    assert!(trusted(cx));
    assert_eq!(listed(cx), std::slice::from_ref(&inside));

    // A strange file needs an answer, and the answer lasts for this folder.
    let strange = other.join("strange.txt");
    let open = |cx: &mut AsyncApp| {
        let files = vec![strange.clone()];
        with!(cx, |app, w, c| app.let_in(
            files,
            w,
            c,
            |app, files, w, cx| {
                for file in files {
                    app.open_file(&file, None, w, cx);
                }
            }
        ));
    };
    let is_open = |app: &Workbench| {
        let mut tabs = app.tabs.iter().filter_map(Tab::path);
        tabs.any(|path| path == strange)
    };
    let question = "Do you want to allow untrusted files in this workspace?";
    cx.update(|cx| answers::expect(cx, question, "Cancel"));
    open(cx);
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert!(!view.read_with(cx, |app, _| is_open(app)));
    cx.update(|cx| answers::expect(cx, question, "Open"));
    open(cx);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && is_open(app));
    // Nobody expects a question now, so one would fail.
    open(cx);
    draw(cx, "");

    // Another computer needs one as well. Cancel touches nothing.
    #[cfg(windows)]
    {
        let far = PathBuf::from(r"\\code-gpui.invalid\share\a.txt");
        let question = "The host 'code-gpui.invalid' was not found in the list of allowed hosts. Do you want to allow it anyway?";
        cx.update(|cx| answers::expect(cx, question, "Cancel"));
        let tabs = view.read_with(cx, |app, _| app.tabs.len());
        with!(cx, |app, w, c| app.open_file(&far, None, w, c));
        wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
        assert_eq!(view.read_with(cx, |app, _| app.tabs.len()), tabs);
        assert!(crate::unc::refused(&far).is_some());
        set(cx, crate::unc::HOSTS, json!(["Code-GPUI.invalid"]));
        assert_eq!(crate::unc::refused(&far), None);
        set(cx, crate::unc::HOSTS, json!([]));
        assert!(crate::unc::refused(&far).is_some());
        set(cx, crate::unc::RESTRICT, json!(false));
        assert_eq!(crate::unc::refused(&far), None);
        set(cx, crate::unc::RESTRICT, json!(true));
    }

    // Turning everything off says what that means.
    let warnings = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let said = app.notices.list.items().iter();
            let text = "Every folder that you open from now on is trusted";
            said.filter(|notice| notice.text.shown.contains(text))
                .count()
        })
    };
    let enabled = "security.workspace.trust.enabled";
    assert_eq!(warnings(cx), 0);
    set(cx, enabled, json!(false));
    assert_eq!(warnings(cx), 1);
    set(cx, enabled, json!(true));
    assert_eq!(warnings(cx), 0);

    // The page comes back like any other editor.
    run(cx, PAGE);
    run(cx, "close");
    assert!(!page(cx));
    run(cx, "reopenClosed");
    assert!(page(cx));
    println!(
        "Verified the page about trust, folders that are trusted because of others, and the questions before strange files and computers."
    );
}
