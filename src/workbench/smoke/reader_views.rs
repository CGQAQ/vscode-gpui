//! Views that a screen reader finds beside the usual lists and bars. Each one
//! is open at least once while the window tells its tree. Two elements with the
//! same place in there would stop the program.
use super::*;
use crate::workbench::{
    developer, gallery::shelves::Shelf, media::carousel, notices, profiles, refactor,
};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::{Rgba, RgbaImage};

/// Commands of the extension, and what it knows about the text.
pub(super) const MORE: &str = r"
const birds = require('vscode');
exports.more = context => {
  const file = name => birds.Uri.joinPath(birds.workspace.workspaceFolders[0].uri, name);
  const at = (name, line) => new birds.Location(file(name), new birds.Range(line, 0, line, 3));
  context.subscriptions.push(
    birds.commands.registerCommand('reader.log', () => {}),
    birds.commands.registerCommand('reader.tell', () => {
      birds.window.showWarningMessage('Two owls are awake. See [the log](command:reader.log).', 'Count Again');
    }),
    birds.commands.registerCommand('reader.change', () => {
      const edit = new birds.WorkspaceEdit();
      const asks = { label: 'New names', needsConfirmation: true };
      edit.replace(file('main.steps'), new birds.Range(0, 0, 0, 5), 'begin', asks);
      return birds.workspace.applyEdit(edit);
    }),
    birds.languages.registerReferenceProvider('steps', {
      provideReferences: () => [at('main.steps', 0), at('main.steps', 1), at('other.steps', 0)],
    }),
    birds.languages.registerHoverProvider('steps', {
      provideHover: () => new birds.Hover(['A step', 'See [birds](https://code-gpui.invalid/birds)']),
    }));
};
";

pub(super) fn files(root: &Path, base: &Path) {
    let picture = RgbaImage::from_pixel(40, 30, Rgba([200, 40, 40, 255]));
    fs::create_dir(base.join("views")).unwrap();
    for name in ["photo.png", "views/one.png", "views/two.png"] {
        picture.save(base.join(name)).unwrap();
    }
    fs::write(base.join("other.raw"), b"\0\x01\x02").unwrap();
    super::coverage_view_probe::files(base);
    // A sound without anything to hear.
    let silence = "UklGRiQAAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YQAAAAA=";
    fs::write(
        base.join("quiet.wav"),
        BASE64_STANDARD.decode(silence).unwrap(),
    )
    .unwrap();
    super::terminal_suggest_probe::shells(root);
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    base: &Path,
    draw: &impl Fn(&mut AsyncApp, &str),
    key: &impl Fn(&mut AsyncApp, &'static str),
    tree: &impl Fn(&mut AsyncApp) -> Tree,
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        draw(cx, "");
    };
    let rest = async |cx: &mut AsyncApp| {
        let timer = cx.background_executor().timer(Duration::from_millis(60));
        timer.await;
        draw(cx, "");
    };
    // On a busy machine an extension can answer too late. Then ask again.
    macro_rules! ask {
        ($condition:expr, $ask:expr) => {{
            for turn in 0..900 {
                if view.read_with(cx, $condition) {
                    break;
                }
                if turn % 300 == 0 {
                    $ask;
                }
                rest(cx).await;
            }
            wait_for!($condition);
        }};
    }
    macro_rules! open {
        ($name:expr) => {{
            let path = base.join($name);
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.open_file(&path, None, w, cx);
                    app.focus_editor(w, cx);
                })
                .unwrap();
            wait_for!(|app: &Workbench, _: &App| {
                app.tabs.get(app.active).is_some() && app.tab_name(app.active) == $name
            });
        }};
    }
    let show = |cx: &mut AsyncApp, picture: &str| {
        let tree = tree(cx);
        draw(cx, picture);
        tree
    };
    // The list with the keyboard and the row that is read, as the picture has it.
    let row = |cx: &mut AsyncApp, picture: &str, list: &str, name: &str| {
        let tree = show(cx, picture);
        assert_eq!(tree.row(), (list, name));
        tree
    };

    // The menus of the window.
    #[cfg(not(target_os = "macos"))]
    {
        press(cx, &["alt-v"]);
        let found = row(cx, "reader-menu", "Menu Bar", "Command Palette…");
        assert_eq!(found.find("MenuItem", "View")["expanded"], true);
        assert_eq!(found.find("MenuItem", "File")["expanded"], false);
        found.find("Menu", "View");
        press(cx, &["down", "down"]);
        row(cx, "", "Menu Bar", "Appearance");
        press(cx, &["down"]);
        row(cx, "", "Menu Bar", "Editor Layout");
        press(cx, &["right"]);
        let found = row(cx, "reader-menu-rows", "Menu Bar", "Split Up");
        found.find("Menu", "Editor Layout");
        press(cx, &["escape", "escape", "escape"]);
        assert_eq!(tree(cx).count("Menu", "View"), 0);
    }

    // Messages: new ones, and the list of all.
    view.read_with(cx, |app, _| app.execute("reader.tell"));
    wait_for!(|app: &Workbench, _: &App| app.notices.list.toasts().count() == 1);
    let message = "Warning: Two owls are awake. See the log., notification, source: reader";
    let found = show(cx, "reader-message");
    found.find("Alert", message);
    found.find("Button", "Count Again");
    command(cx, notices::SHOW);
    let found = row(cx, "", "Notifications List", message);
    found.find("Group", "Notifications");
    found.find("ListItem", message);
    found.find("Button", "Clear All Notifications");
    press(cx, &["tab"]);
    row(cx, "", "Notifications List", "the log");
    press(cx, &["tab"]);
    row(cx, "reader-messages", "Notifications List", "Count Again");
    command(cx, notices::CLEAR_ALL);

    // The lists of extensions.
    command(cx, "workbench.views.extensions.installed.focus");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            w.focus(&app.gallery.shelves.focus(Shelf::Session).body, cx)
        })
        .unwrap();
    press(cx, &["home"]);
    let shelf = "Loaded for Session";
    let found = row(cx, "reader-shelves", shelf, "reader, fixture v1.0.0");
    assert_eq!(found.find("Tree", shelf)["size_of_set"], 3);
    found.find("Button", "Loaded for Session, 3");
    found.find("TreeItem", "coverage-view-fixture, gpui v1.0.0");

    // Terminals, their list, and suggestions for a line.
    command(cx, "terminalNew");
    command(cx, "terminalNew");
    command(cx, "workbench.action.terminal.focusTabs");
    let found = show(cx, "reader-terminals");
    let (list, shell) = found.row();
    assert_eq!(list, "Terminals");
    assert_eq!(found.count("TreeItem", shell), 2);
    press(cx, &["enter"]);
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).suggest_state().available);
    // The shell answers each key before the next one.
    for (name, text) in [("c", "c"), ("d", "cd"), ("space", "cd"), ("s", "cd s")] {
        press(cx, &[name]);
        rest(cx).await;
        wait_for!(|_: &Workbench, cx: &App| {
            let typed = term.read(cx).typed_text();
            typed.is_some_and(|typed| typed.trim_end() == text)
        });
    }
    ask!(
        |_: &Workbench, cx: &App| term.read(cx).suggestions().len() == 2,
        {
            if term.read_with(cx, |term, _| term.suggest_state().visible) {
                press(cx, &["escape"]);
            }
            press(cx, &["ctrl-space"]);
        }
    );
    let found = show(cx, "reader-terminal-suggestions");
    found.find("ListBox", "Suggestions");
    let said = view.update(cx, |app, _| app.signals.said());
    let is_first = said
        .last()
        .is_some_and(|text| text.contains("src") && text.ends_with(", 1 of 2"));
    assert!(is_first, "{said:?}");
    press(cx, &["escape"]);
    command(cx, "workbench.action.terminal.killAll");

    // Pictures, sound, and files that can't be shown.
    open!("photo.png");
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_viewer(cx)
            .is_some_and(|viewer| viewer.read(cx).shown().is_some())
    });
    let picture = "photo.png, 40x30, Whole Image";
    let found = row(cx, "reader-picture", picture, "nothing");
    found.find("Image", picture);
    found.find("Paragraph", "40x30");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Explorer, w, cx);
            let folder = base.join("views");
            app.show_in_tree(&folder, true);
            app.explorer.selection.single(Some(folder));
            w.focus(&app.explorer.focus, cx);
            app.command(&Cmd(carousel::OPEN), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Carousel(_))
    ));
    wait_for!(|app: &Workbench, cx: &App| {
        let Some(Tab::Carousel(page)) = app.tabs.get(app.active) else {
            return false;
        };
        let viewer = page.carousel.read(cx).viewer();
        viewer.is_some_and(|viewer| viewer.read(cx).shown().is_some())
    });
    let found = show(cx, "reader-carousel");
    found.find("Image", "one.png, 40x30, Whole Image");
    found.find("ListBox", "Images");
    assert_eq!(found.find("ListBoxOption", "one.png")["selected"], true);
    assert_eq!(found.find("ListBoxOption", "two.png")["selected"], false);
    open!("quiet.wav");
    show(cx, "reader-sound").find("Group", "quiet.wav");
    open!("other.raw");
    show(cx, "reader-unopened").find("Button", "Open Anyway");

    // Code: places in several files, what is known about a word, a comparison
    // and the list below a breadcrumb.
    open!("main.steps");
    press(cx, &["cmd-home"]);
    command(cx, "editor.action.referenceSearch.trigger");
    wait_for!(|app: &Workbench, _: &App| {
        app.peek
            .as_ref()
            .is_some_and(|peek| peek.places.list.len() == 3)
    });
    let found = row(cx, "reader-peek", "Places", "start, main.steps, line 1");
    let place = view.read_with(cx, |app, _| {
        workspace::full_label(&app.workspace.project.folders[0].path)
    });
    let title = format!("main.steps, {place}, References (3)");
    found.find("Button", &title);
    found.find("TreeItem", "main.steps, 2 places");
    press(cx, &["escape", "escape"]);
    ask!(
        |app: &Workbench, _: &App| app.hovers.card.is_some(),
        command(cx, "editor.action.showHover")
    );
    show(cx, "reader-hover").find("Group", "Hover");
    press(cx, &["escape"]);
    command(cx, crate::workbench::crumbs::PICK);
    wait_for!(|app: &Workbench, _: &App| app.crumbs.list.is_some());
    row(cx, "reader-crumbs", "Breadcrumbs", "part, Constant");
    press(cx, &["escape", "escape"]);
    let [old, new] = ["main.steps", "other.steps"].map(|name| base.join(name));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.compare_files(old, new, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(..))));
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Diff(diff, _)) if diff.is_live() && diff.known()[0])
    });
    let found = show(cx, "reader-comparison");
    found.find("Tab", "main.steps ↔ other.steps");
    found.find("Button", "Next Change");
    let line = "other start, line 1, added";
    found.find("ListItem", line);
    let list = "Comparison, main.steps ↔ other.steps";
    assert_eq!(found.find("List", list)["size_of_set"], 4);
    // The other side is an editor, which has its text for readers.
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    assert!(said(cx).iter().all(|text| text != line));
    command(cx, "diffEditor.switchSide");
    let old = "start, line 1, removed";
    let words = said(cx);
    assert!(words.iter().any(|text| text == old), "{words:?}");
    command(cx, "diffEditor.switchSide");
    let at = Pos {
        line: 0,
        character: 7,
    };
    assert!(view.update(cx, |app, cx| app.reveal_modified(at, cx)));
    ask!(
        |app: &Workbench, _: &App| app.hovers.card.is_some(),
        command(cx, "editor.action.showHover")
    );
    show(cx, "reader-comparison-hover").find("Group", "Hover");
    press(cx, &["escape"]);

    // Lists of the panel: comments, coverage, and changes to look at first.
    open!("notes.md");
    wait_for!(|app: &Workbench, _: &App| app.comments.list.total == 4);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_bottom(Bottom::Comments, w, cx);
            app.focus_comment_list(w, cx);
        })
        .unwrap();
    press(cx, &["home"]);
    let found = row(cx, "", "Comments", "notes.md, Code Review");
    assert_eq!(found.cursor().unwrap()["expanded"], true);
    press(cx, &["down"]);
    let found = show(cx, "reader-comments");
    let (list, comment) = found.row();
    assert_eq!(list, "Comments");
    assert!(comment.starts_with("Comment by Ada, Add a title., line 1, "));
    assert!(comment.ends_with(", 5 replies"), "{comment}");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_side(Sidebar::Testing, w, cx))
        .unwrap();
    show(cx, "").find("TreeItem", "divides numbers (Not yet run)");
    command(cx, "testing.coverageAll");
    wait_for!(|app: &Workbench, _: &App| app.coverage.is_open() && !app.testing.running);
    command(cx, crate::workbench::coverage::VIEW);
    press(cx, &["home", "down"]);
    let part = "lib\\old, 0/2 statements covered (0.00%)";
    #[cfg(not(windows))]
    let part = &*part.replace('\\', "/");
    row(cx, "reader-coverage", "Test Coverage", part);
    view.read_with(cx, |app, _| app.execute("reader.change"));
    wait_for!(|app: &Workbench, _: &App| app.refactoring());
    press(cx, &["home", "down"]);
    let change = "line 1, replacing start with begin, New names";
    let found = row(cx, "reader-changes", "Refactor Preview", change);
    assert_eq!(found.count("CheckBox", "Include"), 2);
    command(cx, refactor::DISCARD);

    // Pages of the app.
    command(cx, profiles::MANAGE);
    let found = row(cx, "reader-profiles", "Profiles", "Default, Active");
    found.find("CheckBox", "Use this profile for the current window");
    command(cx, developer::processes::OPEN);
    wait_for!(|app: &Workbench, _: &App| !app.developer.processes.list.is_empty());
    let found = show(cx, "reader-processes");
    let own = format!(", process {}", std::process::id());
    let is_own = |row: &Value| row["label"].as_str().unwrap_or_default().ends_with(&own);
    assert!(found.all().any(is_own));
    command(cx, developer::running::OPEN);
    wait_for!(|app: &Workbench, _: &App| app.developer.running.list.len() >= 3);
    let found = show(cx, "reader-running");
    let is_known = |row: &Value| {
        let name = row["label"].as_str().unwrap_or_default();
        row["role"] == "ListItem" && name.starts_with("reader, 1.0.0")
    };
    assert!(found.all().any(is_known));
    command(cx, "workbench.action.closeAllEditors");
    show(cx, "reader-welcome").find("Link", "New File…");
}
