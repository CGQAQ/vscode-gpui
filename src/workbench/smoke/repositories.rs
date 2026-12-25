//! Several repositories in one window: their list, its order, and the one that
//! follows the editor. The workflow makes all of them.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{git_fixture::run, repositories::*};

/// The first folder is not in Git, and two repositories have the same name.
const FOLDERS: [&str; 4] = ["notes", "one/api", "web", "two/api"];

fn base(root: &Path) -> PathBuf {
    root.with_file_name("repositories")
}

pub(super) fn launch(root: &Path) -> Launch {
    let folders = FOLDERS.map(|name| base(root).join(name));
    for (ix, folder) in folders.iter().enumerate() {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("a.txt"), "one\n").unwrap();
        if ix == 0 {
            continue;
        }
        run(folder, &["init", "--template=", "-b", "main"]);
        for (name, value) in [
            ("core.autocrlf", "false"),
            ("commit.gpgsign", "false"),
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
        ] {
            run(folder, &["config", name, value]);
        }
        run(folder, &["add", "--all"]);
        run(folder, &["commit", "-m", "base"]);
        // As many changes as the number of the folder.
        for file in 0..ix {
            fs::write(folder.join(format!("new{file}.txt")), "new\n").unwrap();
        }
    }
    let mut args = vec!["--disable-extensions".into()];
    args.extend(folders.map(PathBuf::into_os_string));
    Launch::from_args(args).unwrap()
}

fn listed(app: &Workbench) -> Vec<(String, u64)> {
    let repos = app.all_repositories().into_iter();
    repos
        .map(|repo| {
            let around = repo.note.replace('\\', "/");
            let around = around.rsplit("…/").next().unwrap();
            let slash = if around.is_empty() { "" } else { "/" };
            (format!("{around}{slash}{}", repo.name), repo.count)
        })
        .collect()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let base = workspace::canonicalize(base(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, folder: &str| {
        let file = base.join(folder).join("a.txt");
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(&file, None, w, cx)))
            .unwrap();
        draw(cx, "");
    };
    let names = |cx: &mut AsyncApp| {
        let all = view.read_with(cx, |app, _| listed(app)).into_iter();
        all.map(|(name, _)| name).collect::<Vec<_>>()
    };
    let bounds = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.repositories.scroll.0.borrow().base_handle.bounds()
        })
    };
    macro_rules! shows {
        ($folder:expr) => {
            wait_for!(
                |app: &Workbench, _: &App| app.git_root() == base.join($folder)
                    && !app.git.branch.is_empty()
            )
        };
    }

    // The first folder with a repository is shown, since nothing is open.
    press(cx, "ctrl-shift-g");
    shows!("one/api");
    let expected = [("one/api", 1), ("web", 2), ("two/api", 3)];
    let expected = expected.map(|(name, count)| (name.to_owned(), count));
    wait_for!(|app: &Workbench, _: &App| listed(app) == expected);
    view.read_with(cx, |app, _| assert_eq!(app.scm_count(), 6));
    set(cx, "scm.providerCountBadge", json!("auto"));
    draw(cx, "repositories");

    set(cx, "scm.repositories.sortOrder", json!("name"));
    assert_eq!(names(cx), ["one/api", "two/api", "web"]);
    command(cx, BY_TIME);
    assert_eq!(names(cx), ["one/api", "web", "two/api"]);
    command(cx, BY_PATH);
    assert_eq!(names(cx), ["one/api", "two/api", "web"]);
    command(cx, BY_TIME);

    // The repository follows the editor, but a file outside of any changes nothing.
    open(cx, "web");
    shows!("web");
    open(cx, "notes");
    view.read_with(cx, |app, _| assert_eq!(app.git_root(), base.join("web")));

    // A click shows another one until another file is open.
    let area = bounds(cx);
    assert_eq!(f32::from(area.size.height), 66.);
    let (x, y) = (f32::from(area.left()) + 60., f32::from(area.top()));
    click(cx, x, y + 55.);
    shows!("two/api");
    press(cx, "up");
    press(cx, "enter");
    shows!("web");
    command(cx, TERMINAL);
    view.read_with(cx, |app, _| {
        assert_eq!(app.explorer.shown.last(), Some(&base.join("web")));
    });
    open(cx, "one/api");
    shows!("one/api");

    // Someone can choose one that stays.
    command(cx, CHOOSE);
    view.read_with(cx, |app, _| {
        let titles: Vec<_> = app.choices.iter().map(|choice| &choice.title).collect();
        assert_eq!(titles, ["Auto", "api", "web", "api"]);
    });
    draw(cx, "repositories-picker");
    press(cx, "down");
    press(cx, "down");
    press(cx, "enter");
    shows!("web");
    open(cx, "two/api");
    open(cx, "one/api");
    view.read_with(cx, |app, _| assert_eq!(app.git_root(), base.join("web")));
    set(cx, "scm.repositories.visible", json!(2));
    assert_eq!(f32::from(bounds(cx).size.height), 44.);
    draw(cx, "repositories-pinned");
    set(cx, "scm.repositories.visible", json!(0));
    assert_eq!(f32::from(bounds(cx).size.height), 66.);
    command(cx, CHOOSE);
    press(cx, "enter");
    shows!("one/api");
    println!(
        "Verified repositories of several folders, their order, number and changes, and the one that follows the editor or stays."
    );
}
