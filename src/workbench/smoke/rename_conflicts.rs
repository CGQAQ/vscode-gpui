//! Files that both sides of a merge have renamed, after Git has put the changes
//! of both into them, and names that Git can't match with each other.
use super::*;
use gpui::AsyncApp;
use source_control::{git_fixture::run, merge_fixture};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("rename-conflicts");
    fs::create_dir_all(&base).unwrap();
    merge_fixture::seed_changed_renames(&base);
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    macro_rules! done {
        () => {
            wait_for!(|app: &Workbench, cx: &App| app.git_update.is_none() && answers::done(cx))
        };
    }
    cx.update(answers::install);
    let base = workspace::canonicalize(root.with_file_name("rename-conflicts")).unwrap();
    let path = |name: &str| base.join(name);
    let unmerged = |names: &[&str]| run(&base, &[&["ls-files", "-u", "--"], names].concat());
    let staged = |name: &str| run(&base, &["show", &format!(":{name}")]);
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let conflicts = |count: usize| {
        move |app: &Workbench, _: &App| {
            let changes = app.git.changes.iter();
            changes.filter(|change| change.conflict).count() == count
        }
    };
    // What a click on a row does.
    let click = |cx: &mut AsyncApp, name: &str| {
        let path = path(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let mut changes = app.git.changes.iter();
                let change = changes.find(|change| change.path == path).unwrap();
                assert!(app.git.visible_change(change));
                app.compare_change(change.clone(), false, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // What the menu of a row does.
    let stage = |cx: &mut AsyncApp, name: &str| {
        let path = path(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let wanted = app.changes_below(source_control::groups::MERGE, &path);
                app.act_on_changes(source_control::staging::Act::Stage, wanted, w, cx);
            })
            .unwrap();
    };
    let front = |name: &str| {
        let path = path(name);
        move |app: &Workbench, _: &App| app.active_path() == Some(path.as_path())
    };
    view.update(cx, |app, cx| {
        app.sidebar = Sidebar::Git;
        app.refresh_git(cx);
    });
    // Three names of plan and of list, two files with three names that nobody
    // can match, and one in a folder with a new name.
    wait_for!(conflicts(13));
    draw(cx, "rename-conflicts-list");

    // Both files have the conflict. One of them gets solved and stays.
    let question = "Resolve both renames?";
    expect(cx, question, "Open Files");
    click(cx, "plan-main.txt");
    done!();
    wait_for!(front("plan-main.txt"));
    view.read_with(cx, |app, _| {
        assert!(app.index(&path("plan-other.txt")).is_some());
    });
    draw(cx, "rename-conflicts-open");
    // The app knows the marks that Git has made for this.
    expect(cx, question, "Keep Current Only…");
    let sure = "Are you sure you want to stage plan-main.txt with merge conflicts?";
    expect(cx, sure, "Cancel");
    click(cx, "plan-main.txt");
    done!();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            let doc = app.tabs[app.active].doc().unwrap();
            let rest = doc.text.split_once(" other:plan-other.txt\n").unwrap().1;
            let solved = format!("main\nother\n{rest}");
            let editor = doc.editor.clone();
            editor.update(cx, |state, cx| state.replace_all(solved, w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc().unwrap();
        doc.text.starts_with("main\nother\nline 1\n") && doc.dirty()
    });
    // Nothing happens before it is saved.
    expect(cx, question, "Keep Current Only…");
    click(cx, "plan-main.txt");
    done!();
    view.update(cx, |app, _| {
        let (_, text) = app.toast.take().unwrap();
        assert_eq!(text, "Save or close plan-main.txt first.");
    });
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    expect(cx, question, "Keep Current Only…");
    expect(cx, "Delete the other destination?", "Delete and Stage");
    click(cx, "plan-main.txt");
    done!();
    wait_for!(conflicts(10));
    assert!(staged("plan-main.txt").starts_with("main\nother\nline 1\n"));
    assert!(!path("plan-other.txt").exists());
    assert_eq!(
        unmerged(&["plan.txt", "plan-main.txt", "plan-other.txt"]),
        ""
    );
    view.read_with(cx, |app, _| {
        assert!(app.index(&path("plan-other.txt")).is_none());
        let mut lines = app.output.iter();
        assert!(!lines.any(|line| line.contains("could not be reloaded")));
    });

    // Git has put the change of one side into both files. Both can stay.
    expect(cx, question, "Keep Both");
    click(cx, "list-main.txt");
    done!();
    wait_for!(conflicts(7));
    for name in ["list-main.txt", "list-other.txt"] {
        assert!(staged(name).starts_with("list\nother\nline 1\n"), "{name}");
    }

    // Names without a match open like files, and each has its own row.
    click(cx, "main-one");
    wait_for!(front("main-one"));
    click(cx, "moved/added");
    wait_for!(front("moved/added"));
    draw(cx, "rename-conflicts-rest");
    click(cx, "one");
    view.update(cx, |app, _| {
        let (_, text) = app.toast.take().unwrap();
        assert!(text.starts_with("Both sides have deleted one or given it another name."));
    });
    let yes = "Yes";
    let sure = "Are you sure you want to stage main-one with merge conflicts?";
    expect(cx, sure, yes);
    stage(cx, "main-one");
    done!();
    wait_for!(conflicts(6));
    assert_eq!(staged("main-one"), "the same text");
    let sure = "Are you sure you want to stage 6 files with merge conflicts?";
    expect(cx, sure, yes);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.git_command("git.stageAllMerge", w, cx))
        .unwrap();
    done!();
    wait_for!(conflicts(0));
    assert_eq!(unmerged(&[]), "");
    let names = run(&base, &["ls-files"]);
    for name in [
        "moved/added",
        "main-one",
        "main-two",
        "other-one",
        "other-two",
    ] {
        assert!(names.lines().any(|line| line == name), "{name}");
    }
    assert!(
        names
            .lines()
            .all(|line| !["one", "two", "plan.txt"].contains(&line))
    );
    println!(
        "Verified renamed files with changes of both sides, one that stays and one that goes, both that stay, and names that Git can't match."
    );
}
