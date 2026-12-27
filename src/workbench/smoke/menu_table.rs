//! The menus of the table: what they have in a file, in Explorer, at a tab, in
//! Open Editors and in the menu bar, and what their conditions ask for.
use super::*;
use crate::workbench::{frame::bar, menus::items::TABLE, open_editors::Key, view::popup_menu};
use gpui::{AsyncApp, Focusable, point, px};

/// What only a row or its view knows, in the order of the alphabet. Only a merge
/// has a layout, and only Jupyter names its kernels.
const OF_PLACES: &str = "\
    breakWhenValueIsAccessedSupported breakWhenValueIsReadSupported canReply \
    canSetLanguage debugSetExpressionSupported debugSetVariableSupported \
    explorerResourceAvailableEditorIds explorerResourceReadonly \
    extensionDisallowInstall extensionHasAccountPreferences \
    extensionHasColorThemes extensionHasConfiguration extensionHasFileIconThemes \
    extensionHasGalleryLink extensionHasKeybindings extensionHasPreReleaseVersion \
    extensionHasProductIconThemes extensionHasReleaseVersion extensionIsPrivate \
    extensionIsUnsigned extensionSource extensionStatus focusedView \
    galleryExtensionHasPreReleaseVersion gitFreshRepository gitState \
    hasHiddenOutputs \
    installedExtensionIsOptedToPreRelease isActiveLanguagePackExtension \
    isApplicationScopedExtension isBuiltinExtension \
    isDefaultApplicationScopedExtension isExtensionAllowed isExtensionEnabled \
    isExtensionRecommended isExtensionWorkspaceRecommended isGalleryExtension \
    isPreReleaseExtensionAllowed isUserIgnoredRecommendation \
    isWorkspaceScopedExtension jupyter.kernel.isjupyter listDoubleSelection \
    listMultiSelection mergeEditorLayout portChangable protocolChangable \
    scmArtifactGroup scmArtifactGroupId scmArtifactIsHistoryItemRef \
    scmHistoryItemRef scmProvider scmProviderContext scmProviderHasRootUri \
    scmResourceGroup scmResourceState showPreReleaseVersion terminalSplitTerminal \
    testing.canRefresh testing.hasNonDefaultProfile \
    testing.isParentRunningContinuously testing.isRefreshing testing.peekHasStack \
    testing.testItemHasUri testing.testItemIsHidden timelineForWorkspace \
    timelineHasWorkspaceProvider timelineItem variableEvaluateNamePresent \
    variableIsReadonly variableValue view viewContainer";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("menus");
    fs::create_dir_all(base.join("sub")).unwrap();
    for name in ["notes.txt", "other.txt", "sub/page.html"] {
        fs::write(base.join(name), "one two\n").unwrap();
    }
    let file = base.join("notes.txt");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        files: vec![file.into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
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
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        with!(cx, |app, _w, c| {
            app.write_preference(false, name, value, c).unwrap();
            app.apply_settings(c);
        });
    };
    let run =
        |cx: &mut AsyncApp, id: &'static str| with!(cx, |app, w, c| app.command(&Cmd(id), w, c));
    let shown =
        |cx: &mut AsyncApp| with!(cx, |_app, w, c| popup_menu::shown(w, c)).unwrap_or_default();
    // The lines of the open menu, which closes then.
    macro_rules! lines {
        ($picture:literal) => {{
            let mut lines = vec![];
            for _ in 0..50 {
                lines = shown(cx);
                if !lines.is_empty() {
                    break;
                }
                let pause = Duration::from_millis(20);
                cx.background_executor().timer(pause).await;
            }
            draw(cx, $picture);
            key(cx, "escape");
            lines
        }};
    }
    // On macOS the system would draw them.
    set(cx, bar::MENUS, json!("custom"));
    let root = view.read_with(cx, |app, _| app.workspace.root.clone());
    let at = point(px(300.), px(60.));
    let reveal = file_commands::REVEAL_TITLE;

    // Everything else that the table asks for has a value.
    let lost = with!(cx, |app, w, c| {
        let facts = app.facts(0, w, c);
        let names = TABLE.values().flatten().flat_map(|entry| entry.names());
        let mut lost: Vec<_> = names.filter(|name| facts.value(name).is_none()).collect();
        // Not in the settings of VS Code either, only in this condition.
        lost.retain(|name| !name.ends_with(".openInPreviewEditor.enabled"));
        lost.sort_unstable();
        lost.dedup();
        lost.into_iter().map(str::to_owned).collect::<Vec<_>>()
    });
    let expected: Vec<_> = OF_PLACES.split_whitespace().collect();
    assert_eq!(lost, expected);

    // Explorer, with a file, a folder and the root.
    let explorer = |cx: &mut AsyncApp, name: &str| {
        let path = match name {
            "" => root.clone(),
            _ => root.join(name),
        };
        let folder = path.is_dir();
        with!(cx, |app, w, c| app.explorer_menu(path, folder, at, w, c));
    };
    explorer(cx, "notes.txt");
    let file = lines!("menu-table-file");
    assert_eq!(
        file,
        [
            "Open to the Side",
            reveal,
            "Open in Integrated Terminal",
            "-",
            "Select for Compare",
            "-",
            "Open Timeline",
            "-",
            "Cut",
            "Copy",
            "-",
            "Copy Path",
            "Copy Relative Path",
            "-",
            "Rename…",
            "Delete"
        ]
    );
    explorer(cx, "sub");
    let folder = lines!("menu-table-folder");
    assert_eq!(folder[..3], ["New File…", "New Folder…", reveal]);
    assert!(folder.contains(&"Find in Folder…".into()) && folder.contains(&"Paste".into()));
    explorer(cx, "");
    let top = lines!("menu-table-root");
    assert!(top.contains(&"Add Folder to Workspace…".into()));
    assert!(top.contains(&"Remove Folder from Workspace".into()));
    assert!(!top.contains(&"Rename…".into()) && !top.contains(&"Cut".into()));

    // A tab, the space beside the tabs, and an empty group.
    with!(cx, |app, w, c| {
        assert!(app.open_file(&root.join("other.txt"), None, w, c));
        app.keep_preview(app.active, c);
    });
    with!(cx, |app, w, c| app.open_tab_menu(0, at, w, c));
    let tab = lines!("menu-table-tab");
    assert_eq!(
        tab[..5],
        [
            "Close",
            "Close Others",
            "Close to the Right",
            "Close Saved",
            "Close All"
        ]
    );
    assert!(tab.contains(&"Split & Move".into()) && tab.contains(&"Pin".into()));
    assert!(!tab.contains(&"Save".into()));
    with!(cx, |app, w, c| app.table_menu("EditorTabsBarContext", w, c));
    let strip = lines!("menu-table-strip");
    assert_eq!(strip[..3], ["New Text File", "Open File…", "-"]);
    assert_eq!(strip.last().map(String::as_str), Some("Configure Tabs"));
    with!(cx, |app, w, c| app.table_menu(
        "EmptyEditorGroupContext",
        w,
        c
    ));
    let empty = lines!("menu-table-empty");
    assert!(empty.contains(&"Lock Group".into()) && !empty.contains(&"Close".into()));

    // Open Editors: a file, an unsaved one and a group.
    let editors = |cx: &mut AsyncApp, row: Key| {
        with!(cx, |app, w, c| app.open_editors_menu(&row, at, w, c));
    };
    let first = view.read_with(cx, |app, _| app.tabs[0].tab_id());
    editors(cx, Key::Editor(first));
    let editor = lines!("menu-table-open-editor");
    assert_eq!(editor[..2], ["Open to the Side", reveal]);
    assert!(editor.contains(&"Compare with Saved".into()) && editor.contains(&"Close".into()));
    let group = view.read_with(cx, |app, _| app.groups.id(0));
    editors(cx, Key::Group(group));
    let group = lines!("menu-table-group");
    assert_eq!(group, ["Save All", "-", "Close Saved", "Close All"]);

    // The text, and the button beside the tabs.
    with!(cx, |app, w, c| {
        app.focus_editor(w, c);
        app.text_items(w, c).show(at, w, c);
    });
    let text = lines!("menu-table-text");
    assert!(text.contains(&"Change All Occurrences".into()), "{text:?}");
    assert_eq!(text[text.len() - 2..], ["-", "Command Palette…"]);
    let cut = text.iter().position(|line| line == "Cut").unwrap();
    assert_eq!(text[cut..cut + 3], ["Cut", "Copy", "Paste"]);
    for (id, letter) in [("Cut", 'X'), ("Copy", 'C'), ("Paste", 'V')] {
        let keys = with!(cx, |app, w, c| {
            let id = format!("editor.action.clipboard{id}Action");
            let action = menus::user::input_action(&id).unwrap();
            let from = app.tabs[app.active].editor().unwrap().focus_handle(c);
            let binding = w.highest_precedence_binding_for_action_in(&*action, &from);
            menus::key_label(binding.unwrap().keystrokes(), c.platform_info().os)
        });
        assert!(
            keys.ends_with(letter) && !keys.contains("Shift"),
            "{id}: {keys}"
        );
    }
    with!(cx, |app, w, c| app
        .title_items(700., 0, w, c)
        .show(at, w, c));
    let title = lines!("menu-table-title");
    assert_eq!(
        title,
        [
            "Show Opened Editors",
            "-",
            "Close All",
            "Close Saved",
            "-",
            "Enable Preview Editors",
            "-",
            "Lock Group",
            "-",
            "Configure Editors"
        ]
    );

    // The menu bar has what holds when it opens.
    if !cfg!(target_os = "macos") {
        let path = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.menu_bar.path());
        key(cx, "alt-f");
        draw(cx, "menu-table-bar-file");
        assert_eq!(path(cx), "File > New Text File");
        // The menu with the recent files opens with its letter.
        for letter in ["o", "o", "o", "o", "right"] {
            key(cx, letter);
        }
        draw(cx, "menu-table-bar-recent");
        let at = path(cx);
        assert!(
            at.starts_with("File > Open Recent > ") && at.ends_with("menus"),
            "{at}"
        );
        key(cx, "escape");
        key(cx, "escape");
        key(cx, "escape");
        let entries = |cx: &mut AsyncApp, menu: &'static str| {
            with!(cx, |app, w, c| {
                let facts = app.bar_facts(w, c);
                let items = menus::items::Items::of(menu, &facts, &|id| Some(Box::new(Cmd(id))));
                items.bar().into_iter().map(gpui::MenuItem::owned)
            })
            .map(|item| match item {
                gpui::OwnedMenuItem::Action {
                    name,
                    checked,
                    disabled,
                    ..
                } => (name.to_string(), !disabled, checked),
                gpui::OwnedMenuItem::Submenu(menu) => (menu.name.to_string(), true, false),
                _ => ("-".to_owned(), true, false),
            })
            .collect::<Vec<_>>()
        };
        let row = |rows: &[(String, bool, bool)], name: &str| {
            let row = rows.iter().find(|row| row.0 == name);
            row.map(|row| (row.1, row.2))
        };
        let file = entries(cx, "MenubarFileMenu");
        assert_eq!(row(&file, "Save"), Some((true, false)));
        assert_eq!(row(&file, "Save All"), Some((false, false)));
        assert_eq!(row(&file, "Close Folder"), Some((true, false)));
        assert_eq!(row(&file, "Auto Save"), Some((true, false)));
        set(cx, "files.autoSave", json!("onFocusChange"));
        let file = entries(cx, "MenubarFileMenu");
        assert_eq!(row(&file, "Auto Save"), Some((true, true)));
        let bars = entries(cx, "MenubarAppearanceMenu");
        let side = row(&bars, "Primary Side Bar").unwrap();
        run(cx, "sidebar");
        let bars = entries(cx, "MenubarAppearanceMenu");
        assert_eq!(row(&bars, "Primary Side Bar"), Some((true, !side.1)));
        run(cx, "sidebar");
        let recent = entries(cx, "MenubarRecentMenu");
        assert!(
            recent.iter().any(|row| row.0.ends_with("menus")),
            "{recent:?}"
        );
        assert!(recent.iter().any(|row| row.0.ends_with("notes.txt")));
        assert_eq!(row(&recent, "Reopen Closed Editor"), Some((false, false)));
        let profiles = entries(cx, "OpenProfile");
        assert_eq!(row(&profiles, "Default"), Some((true, false)));
        assert_eq!(row(&profiles, "New Profile…"), Some((true, false)));

        // A folder of the list opens like any other.
        run(cx, "close");
        let recent = entries(cx, "MenubarRecentMenu");
        assert_eq!(row(&recent, "Reopen Closed Editor"), Some((true, false)));
        let entry = view.read_with(cx, |_, cx| {
            let known = recent::known(cx);
            let named = |entry: &recent::Entry| entry.label() == "other.txt";
            known.into_iter().find(named).unwrap()
        });
        let picked = main_menu::Listed::Recent(entry);
        with!(cx, |app, w, c| app.run_listed(&picked, w, c));
        view.read_with(cx, |app, _| {
            assert_eq!(app.active_path(), Some(root.join("other.txt").as_path()));
        });
    }

    println!(
        "Verified the menus of the table: Explorer, tabs, groups, Open Editors, a text, the title and the menu bar with check marks, recent files and profiles."
    );
}
