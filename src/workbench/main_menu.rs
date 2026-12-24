//! The application menus, in the order VS Code uses. macOS draws them itself.
//! Other systems get the menu bar in `view/menu_bar.rs`.
use super::*;
use crate::workbench::menus::Added;
use gpui::{App, Menu, MenuItem};
use gpui_kit::component::input;
use std::sync::{LazyLock, Mutex};

/// What extensions of the window in front add on macOS.
static ADDED: LazyLock<Mutex<Added>> = LazyLock::new(Default::default);

// What macOS does for every app, if its menus ask for it.
gpui::actions!(mac, [Hide, HideOthers, ShowAll, Minimize, Zoom]);

pub fn bind_mac(cx: &mut App) {
    cx.bind_keys([
        gpui::KeyBinding::new("cmd-h", Hide, None),
        gpui::KeyBinding::new("cmd-alt-h", HideOthers, None),
        gpui::KeyBinding::new("cmd-m", Minimize, None),
    ]);
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| in_front(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| in_front(cx, |w| w.zoom_window()));
}

/// The window can still be busy with the key.
fn in_front(cx: &mut App, act: fn(&Window)) {
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, w, _| act(w));
        }
    });
}

fn item(title: &'static str, id: &'static str) -> MenuItem {
    MenuItem::action(say(title), Cmd(id))
}

fn submenu(title: &'static str, items: impl IntoIterator<Item = MenuItem>) -> MenuItem {
    MenuItem::submenu(Menu::new(say(title)).items(items))
}

fn line() -> MenuItem {
    MenuItem::separator()
}

/// Give the menus to the system.
pub fn publish(cx: &mut App) {
    let added = ADDED.lock().unwrap_or_else(|error| error.into_inner());
    cx.set_menus(menus(cfg!(target_os = "macos"), &added));
}

pub(super) fn add(added: Added, cx: &mut App) {
    let mut old = ADDED.lock().unwrap_or_else(|error| error.into_inner());
    if *old != added {
        *old = added;
        drop(old);
        publish(cx);
    }
}

pub(super) fn menus(mac: bool, added: &Added) -> Vec<Menu> {
    let mut menus = vec![];
    if mac {
        let mut items = vec![item("About Code GPUI", frame::ABOUT)];
        items.extend(update_step());
        items.extend([
            line(),
            preferences(),
            line(),
            MenuItem::os_submenu(say("Services"), gpui::SystemMenuType::Services),
            line(),
            MenuItem::action(say("Hide Code GPUI"), Hide),
            MenuItem::action(say("Hide Others"), HideOthers),
            MenuItem::action(say("Show All"), ShowAll),
            line(),
            item("Quit Code GPUI", windows::QUIT),
        ]);
        menus.push(Menu::new("Code GPUI").items(items));
    }
    menus.extend([
        file(mac, added.share()),
        edit(added.copy()),
        selection(),
        view(mac),
        go(),
        run(),
        terminal(),
    ]);
    if mac {
        // The system adds the windows, if the menu has this name.
        menus.push(Menu::new(locale::menu("Window")).items([
            MenuItem::action(say("Minimize"), Minimize),
            MenuItem::action(say("Zoom"), Zoom),
            line(),
            item("Switch Window…", windows::SWITCH),
        ]));
    }
    menus.push(help(mac));
    menus
}

fn preferences() -> MenuItem {
    submenu(
        "Preferences",
        [
            item("Settings…", "settings"),
            item("Profiles", profiles::MANAGE),
            item("Extensions", "extensions"),
            item(
                "Keyboard Shortcuts…",
                "workbench.action.openGlobalKeybindings",
            ),
            item("Keyboard Shortcuts (JSON)…", "keybindings"),
            item("Tasks (JSON)…", tasks::USER),
            item("Snippets…", snippet_files::OPEN),
            line(),
            item("Color Theme…", "theme"),
            item("File Icon Theme…", "workbench.action.selectIconTheme"),
            item(
                "Product Icon Theme…",
                "workbench.action.selectProductIconTheme",
            ),
            line(),
            item("Online Services Settings", settings::filtered::ONLINE),
            line(),
            item("Manage Workspace Trust…", "workbench.trust.manage"),
        ],
    )
}

fn file(mac: bool, share: Option<MenuItem>) -> Menu {
    let mut items = vec![
        item("New Text File", "new"),
        item("New File…", new_file::LIST),
        item("New Window", windows::NEW),
        item("New Window with Profile…", profiles::NEW_WINDOW),
        line(),
        item("Open File…", "open"),
        item("Open Folder…", "folder"),
        item("Open Workspace from File…", "openWorkspace"),
        item("Open Recent…", "recent"),
        item("Clear Recently Opened", "clearRecent"),
        line(),
        item("Add Folder to Workspace…", "addFolder"),
        item("Save Workspace As…", "saveWorkspaceAs"),
        item("Duplicate Workspace", projects::commands::DUPLICATE),
        line(),
        item("Save", "save"),
        item("Save As…", "saveAs"),
        item("Save All", "saveAll"),
        line(),
    ];
    items.extend(share.into_iter().flat_map(|share| [share, line()]));
    items.push(item("Auto Save", "autoSave"));
    if !mac {
        items.push(preferences());
    }
    items.extend([
        line(),
        item("Reopen Editor With…", "openWith"),
        item("Reopen Closed Editor", "reopenClosed"),
        item("Compare Active File with Saved", "compareSaved"),
        item("Revert File", "revert"),
        item("Close Editor", "close"),
        item("Close Folder", windows::CLOSE_FOLDER),
        item("Close Window", windows::CLOSE),
    ]);
    if !mac {
        items.extend([line(), item("Exit", windows::QUIT)]);
    }
    Menu::new(locale::menu("File")).items(items)
}

fn edit(copy: Option<MenuItem>) -> Menu {
    let first = [
        MenuItem::action(say("Undo"), input::Undo),
        MenuItem::action(say("Redo"), input::Redo),
        line(),
        MenuItem::action(say("Cut"), input::Cut),
        MenuItem::action(say("Copy"), input::Copy),
    ];
    let rest = [
        MenuItem::action(say("Paste"), input::Paste),
        line(),
        MenuItem::action(say("Find"), input::Search),
        item("Replace", finder::REPLACE),
        line(),
        item("Find in Files", "search"),
        item("Replace in Files", "search.replace"),
        line(),
        item("Toggle Line Comment", "editor.action.commentLine"),
        item("Toggle Block Comment", "editor.action.blockComment"),
        item("Remove Brackets", "editor.action.removeBrackets"),
        line(),
        item("Rename Symbol", "renameSymbol"),
        item("Quick Fix…", "codeAction"),
        item("Format Document", "format"),
        item("Format Selection", "formatSelection"),
    ];
    let items = first.into_iter().chain(copy).chain(rest);
    Menu::new(locale::menu("Edit")).items(items)
}

fn selection() -> Menu {
    Menu::new(locale::menu("Selection")).items([
        MenuItem::action(say("Select All"), input::SelectAll),
        item("Expand Selection", "expandSelection"),
        item("Shrink Selection", "shrinkSelection"),
        item("Select to Bracket", "editor.action.selectToBracket"),
        line(),
        item("Copy Line Up", "editor.action.copyLinesUpAction"),
        item("Copy Line Down", "editor.action.copyLinesDownAction"),
        item("Move Line Up", "editor.action.moveLinesUpAction"),
        item("Move Line Down", "editor.action.moveLinesDownAction"),
        item("Duplicate Selection", "editor.action.duplicateSelection"),
        line(),
        item("Add Cursor Above", "editor.action.insertCursorAbove"),
        item("Add Cursor Below", "editor.action.insertCursorBelow"),
        item(
            "Add Cursors to Line Ends",
            "editor.action.insertCursorAtEndOfEachLineSelected",
        ),
        item(
            "Add Next Occurrence",
            "editor.action.addSelectionToNextFindMatch",
        ),
        item(
            "Add Previous Occurrence",
            "editor.action.addSelectionToPreviousFindMatch",
        ),
        item("Select All Occurrences", "editor.action.selectHighlights"),
        item("Remove Secondary Cursors", "removeSecondaryCursors"),
        line(),
        item(
            if cfg!(target_os = "macos") {
                "Cmd+Click for Multi-Cursor"
            } else {
                "Ctrl+Click for Multi-Cursor"
            },
            selecting::MODIFIER,
        ),
        item("Column Selection Mode", selecting::COLUMNS),
    ])
}

fn view(mac: bool) -> Menu {
    let mut appearance = vec![
        item("Full Screen", frame::FULL_SCREEN),
        item("Zen Mode", zen::TOGGLE),
        item("Centered Layout", centered::TOGGLE),
        line(),
    ];
    if !mac {
        appearance.push(item("Menu Bar", frame::MENU_BAR));
        appearance.push(item("Custom Title Bar", frame::bar::TOGGLE));
    }
    appearance.extend([
        item("Primary Side Bar", "sidebar"),
        item("Secondary Side Bar", "secondary"),
        item("Status Bar", arrangement::TOGGLE_STATUS),
        item("Panel", "panel"),
        line(),
        submenu(
            "Primary Side Bar Position",
            [
                item("Left", arrangement::SIDE_LEFT),
                item("Right", arrangement::SIDE_RIGHT),
            ],
        ),
        submenu(
            "Activity Bar Position",
            arrangement::ActivityBar::MENU.map(|(title, id, _)| item(title, id)),
        ),
        submenu(
            "Panel Position",
            [
                item("Top", panel_position::TOP),
                item("Left", panel_position::LEFT),
                item("Right", panel_position::RIGHT),
                item("Bottom", panel_position::BOTTOM),
            ],
        ),
        submenu(
            "Align Panel",
            arrangement::Alignment::MENU.map(|(title, id, _)| item(title, id)),
        ),
        line(),
        item("Customize Layout…", arrangement::CUSTOMIZE),
        line(),
        item("Zoom In", frame::ZOOM_IN),
        item("Zoom Out", frame::ZOOM_OUT),
        item("Reset Zoom", frame::ZOOM_RESET),
    ]);
    let browser = browsers::HERE.then(|| item("Browser", browsers::OPEN_OR_LIST));
    let views = [
        item("Command Palette…", "commands"),
        line(),
        submenu("Appearance", appearance),
        submenu("Editor Layout", layout()),
        line(),
        item("Explorer", "explorer"),
        item("Search", "workbench.view.search"),
        item("Source Control", "scm"),
        item("Run", "debug.view"),
        item("Extensions", "extensions"),
        item("Testing", "workbench.view.testing"),
        line(),
        item("Problems", "problems"),
        item("Output", "output"),
        item("Debug Console", "debug.console"),
        item("Terminal", "terminal"),
    ];
    let looks = [
        line(),
        item("Word Wrap", "wrap"),
        submenu(
            "Editor Appearance",
            [
                item("Minimap", minimap::TOGGLE),
                item("Breadcrumbs", crumbs::TOGGLE),
                item("Sticky Scroll", sticky::TOGGLE),
                submenu(
                    "Render Whitespace",
                    [
                        item("None", "editor.action.renderWhitespace.none"),
                        item("Boundary", "editor.action.renderWhitespace.boundary"),
                        item("Selection", "editor.action.renderWhitespace.selection"),
                        item("Trailing", "editor.action.renderWhitespace.trailing"),
                        item("All", "editor.action.renderWhitespace.all"),
                    ],
                ),
                item("Render Control Characters", control_letters::TOGGLE),
                line(),
                item("Increase Editor Font Size", "editor.action.fontZoomIn"),
                item("Decrease Editor Font Size", "editor.action.fontZoomOut"),
                item("Reset Editor Font Size", "editor.action.fontZoomReset"),
            ],
        ),
        submenu(
            "Folding",
            [
                item("Fold", "editor.fold"),
                item("Unfold", "editor.unfold"),
                item("Toggle Fold", "editor.toggleFold"),
                item("Fold All", "editor.foldAll"),
                item("Unfold All", "editor.unfoldAll"),
            ],
        ),
    ];
    Menu::new(locale::menu("View")).items(views.into_iter().chain(browser).chain(looks))
}

fn layout() -> Vec<MenuItem> {
    vec![
        item("Split Up", "workbench.action.splitEditorUp"),
        item("Split Down", "split.down"),
        item("Split Left", "workbench.action.splitEditorLeft"),
        item("Split Right", "workbench.action.splitEditorRight"),
        line(),
        item("Split in Group", halves::SPLIT),
        item("Join in Group", halves::JOIN),
        line(),
        item("Single", "workbench.action.editorLayoutSingle"),
        item("Two Columns", "workbench.action.editorLayoutTwoColumns"),
        item("Three Columns", "workbench.action.editorLayoutThreeColumns"),
        item("Two Rows", "workbench.action.editorLayoutTwoRows"),
        item("Three Rows", "workbench.action.editorLayoutThreeRows"),
        item("Grid (2×2)", "workbench.action.editorLayoutTwoByTwoGrid"),
        item(
            "Two Rows Right",
            "workbench.action.editorLayoutTwoRowsRight",
        ),
        item(
            "Two Columns Bottom",
            "workbench.action.editorLayoutTwoColumnsBottom",
        ),
        line(),
        item("Flip Layout", "group.toggleLayout"),
        item("Join All Groups", "group.join"),
        submenu("New Group", new_group()),
        submenu("Move Group", move_group()),
        submenu("Duplicate Group", duplicate_group()),
        submenu("Group Sizes", group_sizes()),
        line(),
        item("Move Editor into New Window", detached::MOVE),
        item("Copy Editor into New Window", detached::COPY),
        line(),
        item("Move Editor Group into New Window", detached::MOVE_GROUP),
        item("Copy Editor Group into New Window", detached::COPY_GROUP),
        line(),
        item("Restore Editors into Main Window", detached::RESTORE),
        item("New Empty Editor Window", detached::EMPTY),
    ]
}

fn new_group() -> Vec<MenuItem> {
    vec![
        item("Above", "workbench.action.newGroupAbove"),
        item("Below", "workbench.action.newGroupBelow"),
        item("Left", "workbench.action.newGroupLeft"),
        item("Right", "workbench.action.newGroupRight"),
    ]
}

fn move_group() -> Vec<MenuItem> {
    vec![
        item("Up", "workbench.action.moveActiveEditorGroupUp"),
        item("Down", "workbench.action.moveActiveEditorGroupDown"),
        item("Left", "workbench.action.moveActiveEditorGroupLeft"),
        item("Right", "workbench.action.moveActiveEditorGroupRight"),
    ]
}

fn duplicate_group() -> Vec<MenuItem> {
    vec![
        item("Up", "workbench.action.duplicateActiveEditorGroupUp"),
        item("Down", "workbench.action.duplicateActiveEditorGroupDown"),
        item("Left", "workbench.action.duplicateActiveEditorGroupLeft"),
        item("Right", "workbench.action.duplicateActiveEditorGroupRight"),
    ]
}

fn group_sizes() -> Vec<MenuItem> {
    vec![
        item("Maximize", group_sizing::MAXIMIZE),
        item("Maximize and Hide Side Bars", group_sizing::MAXIMIZE_HIDE),
        item("Expand", group_sizing::EXPAND),
        item("Expand and Hide Side Bars", group_sizing::EXPAND_HIDE),
        item("Toggle Sizes", group_sizing::TOGGLE),
        item("Reset Sizes", group_sizing::EVEN),
        line(),
        item("Increase Width", group_sizing::WIDER),
        item("Decrease Width", group_sizing::NARROWER),
        item("Increase Height", group_sizing::TALLER),
        item("Decrease Height", group_sizing::SHORTER),
    ]
}

fn go() -> Menu {
    Menu::new(locale::menu("Go")).items([
        item("Back", "back"),
        item("Forward", "forward"),
        item("Last Edit Location", navigation::LAST_EDIT),
        line(),
        submenu(
            "Switch Editor",
            [
                item("Next Editor", "next"),
                item("Previous Editor", "previous"),
                line(),
                item("Next Used Editor", editor_walk::NEWER),
                item("Previous Used Editor", editor_walk::OLDER),
                line(),
                item("Next Editor in Group", editor_walk::NEXT),
                item("Previous Editor in Group", editor_walk::PREVIOUS),
                line(),
                item("All Editors by Appearance", editor_switch::SHOW),
                item("All Editors by Most Recently Used", editor_switch::SHOW_MRU),
                item("Editors in Active Group", editor_switch::SHOW_GROUP),
                line(),
                item("First Side in Editor", halves::FIRST),
                item("Second Side in Editor", halves::SECOND),
            ],
        ),
        submenu(
            "Switch Group",
            [
                item("Group 1", "group.first"),
                item("Group 2", "group.second"),
                item("Group 3", "group.third"),
                item("Group 4", "group.fourth"),
                item("Group 5", "group.fifth"),
                line(),
                item("Next Group", "group.next"),
                item("Previous Group", "group.previous"),
                line(),
                item("Group Left", "workbench.action.focusLeftGroup"),
                item("Group Right", "workbench.action.focusRightGroup"),
                item("Group Above", "workbench.action.focusAboveGroup"),
                item("Group Below", "workbench.action.focusBelowGroup"),
            ],
        ),
        submenu(
            "Move Editor",
            [
                item("Left", "workbench.action.moveEditorLeftInGroup"),
                item("Right", "workbench.action.moveEditorRightInGroup"),
                item("To Start", "workbench.action.moveEditorToStart"),
                item("To End", "workbench.action.moveEditorToEnd"),
                line(),
                item(
                    "Into Previous Group",
                    "workbench.action.moveEditorToPreviousGroup",
                ),
                item("Into Next Group", "workbench.action.moveEditorToNextGroup"),
                item(
                    "Into First Group",
                    "workbench.action.moveEditorToFirstGroup",
                ),
                item("Into Last Group", "workbench.action.moveEditorToLastGroup"),
                item("Into Group Left", "workbench.action.moveEditorToLeftGroup"),
                item(
                    "Into Group Right",
                    "workbench.action.moveEditorToRightGroup",
                ),
                item(
                    "Into Group Above",
                    "workbench.action.moveEditorToAboveGroup",
                ),
                item(
                    "Into Group Below",
                    "workbench.action.moveEditorToBelowGroup",
                ),
            ],
        ),
        line(),
        item("Go to File…", "quick"),
        item("Go to Symbol in Workspace…", "showAllSymbols"),
        line(),
        item("Go to Symbol in Editor…", "gotoSymbol"),
        item("Go to Definition", "definition"),
        item("Go to Declaration", "declaration"),
        item("Go to Type Definition", "typeDefinition"),
        item("Go to Implementations", "implementation"),
        item("Go to References", "references"),
        submenu(
            "Peek",
            [
                item("Peek Definition", "editor.action.peekDefinition"),
                item("Peek Declaration", "editor.action.peekDeclaration"),
                item("Peek Type Definition", "editor.action.peekTypeDefinition"),
                item("Peek Implementations", "editor.action.peekImplementation"),
                item("Peek References", "editor.action.referenceSearch.trigger"),
                item("Peek Call Hierarchy", "editor.showCallHierarchy"),
                item("Peek Type Hierarchy", "editor.showTypeHierarchy"),
            ],
        ),
        line(),
        item("Go to Line…", "line"),
        item("Go to Bracket", "editor.action.jumpToBracket"),
        line(),
        item("Next Symbol Highlight", "navigate.next"),
        item("Previous Symbol Highlight", "navigate.prev"),
        item("Next Change", "editor.action.dirtydiff.next"),
        item("Previous Change", "editor.action.dirtydiff.previous"),
    ])
}

fn run() -> Menu {
    Menu::new(locale::menu("Run")).items([
        item("Start Debugging / Continue", "debug.start"),
        item("Run Without Debugging", "debug.run"),
        item("Stop Debugging", "debug.stop"),
        item("Restart Debugging", "debug.restart"),
        item("Pause", "debug.pause"),
        line(),
        item("Select and Start Debugging…", "debug.selectAndStart"),
        item("Open Configurations", "debug.configure"),
        item("Add Configuration…", "debug.addConfiguration"),
        item("Select Debug Session…", "debug.selectSession"),
        item("Stop Launch Group", "debug.stopGroup"),
        item("Stop All Debug Sessions", "debug.stopAll"),
        line(),
        item("Step Over", "debug.next"),
        item("Step Into", "debug.stepIn"),
        item("Step Out", "debug.stepOut"),
        submenu(
            "More Steps",
            [
                item("Step Back", "debug.stepBack"),
                item("Reverse Continue", "debug.reverseContinue"),
                item("Step Into Target…", "debug.stepIntoTarget"),
                item("Run to Cursor", "debug.runToCursor"),
                item("Jump to Cursor", "debug.jumpToCursor"),
                item("Restart Frame", "debug.restartFrame"),
                item("Focus Next Paused Thread", "debug.nextThread"),
            ],
        ),
        line(),
        item("Toggle Breakpoint", "debug.toggle"),
        submenu(
            "New Breakpoint",
            [
                item("Conditional Breakpoint…", "debug.condition"),
                item("Hit Count Breakpoint…", "debug.hitCondition"),
                item("Function Breakpoint…", "debug.functionAdd"),
                item("Logpoint…", "debug.logMessage"),
            ],
        ),
        line(),
        item("Add Watch Expression…", "debug.watchAdd"),
        item("Evaluate Expression…", "debug.evaluate"),
        line(),
        item(
            "Install Additional Debuggers…",
            "debug.installAdditionalDebuggers",
        ),
    ])
}

fn terminal() -> Menu {
    Menu::new(locale::menu("Terminal")).items([
        item("New Terminal", "terminalNew"),
        item("New Terminal Window", auxiliary::NEW_TERMINAL),
        item("Split Terminal", "workbench.action.terminal.split"),
        item("New Terminal with Profile…", "terminalProfile"),
        item("New Terminal in Editor Area", terminals::editor::NEW),
        line(),
        item("Run Task…", "runTask"),
        item("Run Build Task…", "buildTask"),
        item("Run Active File", "workbench.action.terminal.runActiveFile"),
        item(
            "Run Selected Text",
            "workbench.action.terminal.runSelectedText",
        ),
        item("Run Test Task…", "testTask"),
        item("Rerun Last Task", "rerunTask"),
        line(),
        item("Show Running Tasks…", "runningTasks"),
        item("Restart Running Task…", "restartTask"),
        item("Terminate Task…", "stopTask"),
        line(),
        item("Configure Tasks…", tasks::CONFIGURE),
        item("Configure Default Build Task…", tasks::DEFAULT_BUILD),
    ])
}

/// What comes next for a new version.
fn update_step() -> Option<MenuItem> {
    let (title, id, runs) = updates::menu_step()?;
    Some(item(title, id).disabled(!runs))
}

fn help(mac: bool) -> Menu {
    let mut items = vec![
        item("Welcome", walkthroughs::OPEN),
        item("Show All Commands", "commands"),
        item("Open Walkthrough…", walkthroughs::LIST),
        item("Editor Playground", playground::OPEN),
        item(
            "Get Started with Accessibility Features",
            walkthroughs::ACCESS,
        ),
        item("Documentation", help::GUIDE),
        item("Show Release Notes", updates::NOTES),
        line(),
        item("Keyboard Shortcuts Reference", help::KEYS),
        item("Video Tutorials", help::VIDEOS),
        item("Tips and Tricks", help::TIPS),
        line(),
        item("Search Feature Requests", help::REQUESTS),
        line(),
        item("View License", help::LICENSE),
        line(),
        item(
            "Running Extensions",
            "workbench.action.showRuntimeExtensions",
        ),
        item("Startup Performance", "perfview.show"),
        item("Open Process Explorer", developer::processes::OPEN),
        item("Troubleshoot Issue…", developer::hunt::TROUBLE),
        item("Report Issue…", developer::report::OPEN),
    ];
    if !mac {
        items.push(line());
        items.extend(update_step());
        items.push(item("About Code GPUI", frame::ABOUT));
    }
    Menu::new(locale::menu("Help")).items(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{OwnedMenu, OwnedMenuItem};

    #[test]
    fn every_item_runs_a_command_and_no_menu_repeats_a_name() {
        fn check(menu: &OwnedMenu) {
            let mut names = std::collections::HashSet::new();
            for item in &menu.items {
                match item {
                    OwnedMenuItem::Action { name, action, .. } => {
                        assert!(names.insert(name.to_string()), "{name}");
                        if let Some(Cmd(id)) = action.as_any().downcast_ref() {
                            assert!(COMMANDS.iter().any(|command| command.0 == *id), "{id}");
                        }
                    }
                    OwnedMenuItem::Submenu(menu) => {
                        assert!(names.insert(menu.name.to_string()), "{}", menu.name);
                        check(menu);
                    }
                    _ => {}
                }
            }
        }
        for mac in [false, true] {
            menus(mac, &Added::default())
                .into_iter()
                .map(Menu::owned)
                .for_each(|menu| check(&menu));
        }
    }
}
