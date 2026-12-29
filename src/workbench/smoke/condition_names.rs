//! Names that conditions ask for: the views, the text, the comparison and the
//! providers behind them, in shortcuts and in the menus of extensions.
use super::*;
use crate::workbench::{menus::user::Keys, open_editors::Key};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("names");
    fs::create_dir_all(base.join("sub")).unwrap();
    for (name, text) in [
        ("one.txt", "one\n    two\n"),
        ("two.txt", "two\n"),
        ("sub/three.txt", "one\n"),
    ] {
        fs::write(base.join(name), text).unwrap();
    }
    let extension = root.with_file_name("names-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"names","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "commands":[{"command":"names.say","title":"Say","icon":"$(comment)"}],
          "menus":{"editor/title":[
            {"command":"names.say","group":"navigation","when":"outlineFollowsCursor && viewHasSearchPattern"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, window, CompletionItem } = require('vscode');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('names.say', () => window.showInformationMessage('did say')),
  languages.registerCompletionItemProvider({ pattern: '**/one.txt' }, {
    provideCompletionItems: () => [new CompletionItem('robin')],
  }));
",
    )
    .unwrap();
    let files = ["one.txt", "two.txt"].map(|name| base.join(name).into());
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: files.into(),
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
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
    // Some values come from the extension host.
    macro_rules! expect {
        ($($name:literal: $value:expr),+ $(,)?) => {{
            let wanted = [$(($name, $value.to_string())),+];
            let mut now = vec![];
            for _ in 0..200 {
                now = with!(cx, |app, w, c| {
                    let keys = Keys::new(app, app.binding_focus(w, c), w, c);
                    let value = |name| keys.value(name).map(|value| value.into_owned());
                    [$(($name, value($name).unwrap_or("?".into()))),+].to_vec()
                });
                if now == wanted {
                    break;
                }
                let pause = Duration::from_millis(20);
                cx.background_executor().timer(pause).await;
            }
            assert_eq!(now, wanted);
        }};
    }
    let run =
        |cx: &mut AsyncApp, id: &'static str| with!(cx, |app, w, c| app.command(&Cmd(id), w, c));
    let place = |cx: &mut AsyncApp, from: Pos, to: Pos| {
        with!(cx, |app, w, c| {
            app.focus_editor(w, c);
            app.set_selection(app.active, from, to, c);
        });
    };
    let pos = |line, character| Pos { line, character };
    let buttons = |app: &Workbench, cx: &App| app.editor_title_actions(500., 0, cx).len();
    let count = |app: &Workbench| {
        let said = app.output.iter().filter(|line| line.contains("did say"));
        said.count()
    };

    // The text, and what extensions offer for it.
    with!(cx, |app, w, c| app.activate(0, w, c));
    expect!("editorHasCompletionItemProvider": true, "editorHasInlayHintsProvider": false);
    place(cx, pos(1, 2), pos(1, 2));
    expect!("cursorInIndentation": true, "editor.hasSelection": false);
    place(cx, pos(1, 0), pos(1, 6));
    expect!("cursorInIndentation": false, "editor.hasSelection": true);
    with!(cx, |app, w, c| app.activate(1, w, c));
    expect!("editorHasCompletionItemProvider": false);

    // Groups and their list. A rule of the user asks for it as well.
    expect!("isTopRightEditorGroup": true, "openEditorsFocus": false);
    run(cx, "split");
    expect!("isTopRightEditorGroup": true);
    with!(cx, |app, w, c| app.focus_group_at(0, w, c));
    expect!("isTopRightEditorGroup": false);
    let (group, editor) = view.read_with(cx, |app, _| (app.groups.id(0), app.tabs[0].tab_id()));
    let choose = |cx: &mut AsyncApp, key: Key| {
        with!(cx, |app, _w, c| {
            app.open_editors.selected = Some(key);
            c.notify();
        });
    };
    choose(cx, Key::Group(group));
    expect!("groupFocusedInOpenEditors": true, "openEditorsSelectedFileOrUntitled": false);
    choose(cx, Key::Editor(editor));
    expect!("groupFocusedInOpenEditors": false, "openEditorsSelectedFileOrUntitled": true,
        "dirtyEditorFocusedInOpenEditors": false);

    // Outline and Search, with a shortcut and the button of an extension.
    let file = settings::profile().unwrap().join("keybindings.json");
    let rule = json!([{"key": "ctrl+alt+7", "command": "names.say",
        "when": "outlineSortMode == 1 && inTreeView && !searchResultListFocused"}]);
    fs::write(&file, rule.to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_user_keys());
    expect!("outlineFollowsCursor": false, "outlineSortMode": 0, "viewHasSearchPattern": false);
    assert_eq!(view.read_with(cx, buttons), 0);
    run(cx, outline::FOLLOW);
    run(cx, outline::BY_NAME);
    expect!("outlineFollowsCursor": true, "outlineSortMode": 1);
    key(cx, "cmd-shift-f");
    with!(cx, |app, w, c| {
        let query = app.search.query.clone();
        query.update(c, |query, c| query.insert("one", w, c));
    });
    wait_for!(|app: &Workbench, _: &App| !app.search.searching && app.search.matches.len() == 2);
    expect!("viewHasSearchPattern": true, "viewHasReplacePattern": false, "inputBoxFocus": true,
        "searchState": 0, "inTreeView": false, "viewHasSomeCollapsibleResult": true);
    wait_for!(|app: &Workbench, cx: &App| buttons(app, cx) == 1);
    draw(cx, "condition-names-button");
    key(cx, "ctrl-alt-7");
    run(cx, "search.action.viewAsTree");
    expect!("inTreeView": true);
    let list = |cx: &mut AsyncApp, row: usize| {
        with!(cx, |app, w, c| {
            let key = app.found.results.rows()[row].key(&app.search.matches);
            app.found.results.choose(key.unwrap());
            w.focus(&app.found.focus, c);
        });
    };
    list(cx, 0);
    expect!("searchResultListFocused": true, "folderMatchWithResourceFocus": true,
        "fileMatchOrFolderMatchWithResourceFocus": true, "isEditableItem": true);
    list(cx, 2);
    expect!("fileMatchOrFolderMatchWithResourceFocus": false, "isEditableItem": true);
    key(cx, "ctrl-alt-7");
    assert_eq!(view.read_with(cx, |app, _| count(app)), 0);
    place(cx, pos(0, 0), pos(0, 0));
    key(cx, "ctrl-alt-7");
    wait_for!(|app: &Workbench, _: &App| count(app) == 1);

    // The Extensions view.
    expect!("defaultExtensionViews": true, "searchInstalledExtensions": false);
    with!(cx, |app, w, c| {
        let query = app.gallery.query.clone();
        query.update(c, |query, c| query.insert("@installed @sort:name", w, c));
    });
    expect!("defaultExtensionViews": false, "searchInstalledExtensions": true,
        "extensionsSortByValue": "name", "extensionsSearchValue": "@installed @sort:name");

    // A comparison, and what never changes.
    with!(cx, |app, w, c| {
        app.comparing.first = None;
        app.activate(0, w, c);
        app.compare_command(file_commands::SELECT, None, w, c);
        app.activate(1, w, c);
        app.compare_command(file_commands::COMPARE, None, w, c);
    });
    wait_for!(|app: &Workbench, _: &App| app.diff_uri().is_some());
    let sides = with!(cx, |app, w, c| {
        let keys = Keys::new(app, app.binding_focus(w, c), w, c);
        ["diffEditorOriginalUri", "diffEditorModifiedUri"]
            .map(|name| keys.value(name).unwrap_or_default().into_owned())
    });
    assert!(
        sides[0].ends_with("/one.txt") && sides[1].ends_with("/two.txt"),
        "{sides:?}"
    );
    expect!("isSessionsWindow": false, "hasLocalServer": true, "hasWorkspaceSettings": true,
        "workbenchMode": "editor", "extensionsGalleryStatus": "available");

    // Every name has a value for Inspect Context Keys.
    let time = with!(cx, |app, w, c| {
        let all = Keys::new(app, 0, w, c).all().len();
        assert!(all > 450, "{all}");
        let start = std::time::Instant::now();
        (0..100).for_each(|_| app.sync_conditions(w, c));
        start.elapsed() / 100
    });
    println!("Conditions of a frame take {time:?}.");
    println!(
        "Verified names in conditions: texts, providers, groups, open editors, Outline, Search, Extensions and comparisons, in a shortcut and at a button."
    );
}
