mod cli;
mod document;
mod host;
mod installed;
mod jsonc;
mod pattern;
mod profile_lock;
mod registry;
mod terminal;
mod theme;
mod vsix;
mod webview;
mod workbench;
mod workspace;

use anyhow::Result;
use cli::Launch;
use gpui::{
    App, Bounds, KeyBinding, Menu, MenuItem, TaskExt as _, TitlebarOptions, WindowBounds,
    WindowOptions, point, prelude::*, px, size,
};
use gpui_kit::component::input;
use std::env;
use workbench::{COMMANDS, Cmd, Workbench};

fn open(launch: Launch, cx: &mut App) {
    open_startup(launch, None, None, cx);
}

fn open_startup(
    launch: Launch,
    reply: Option<cli::wait::Reply>,
    startup: Option<std::fs::File>,
    cx: &mut App,
) {
    let bounds = Bounds::centered(None, size(px(1260.), px(820.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(700.), px(420.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Code GPUI".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(11.))),
        }),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        let view = cx.new(|cx| Workbench::new_with_wait(launch, reply, window, cx));
        // Publish the first recipient before another --reuse-window launch
        // may decide that it, too, should open a workbench.
        drop(startup);
        view
    })
    .detach_and_log_err(cx);
}

// Menus show the first binding, so keep the one that names the physical key.
fn bind(keys: &str, id: &'static str, context: Option<&str>, cx: &mut gpui::App) {
    let load = |keys: &str, cx: &gpui::App| {
        KeyBinding::load(
            keys,
            Box::new(Cmd(id)),
            context.map(|key| gpui::KeyBindingContextPredicate::parse(key).unwrap().into()),
            false,
            None,
            cx,
        )
        .expect("valid binding")
    };
    let binding = load(keys, cx);
    cx.bind_keys([binding]);
    #[cfg(not(windows))]
    if let Some(typed) = workbench::shifted::typed(keys, cx.platform_info().os) {
        let binding = load(&typed, cx);
        cx.bind_keys([binding]);
    }
}

fn main() -> Result<()> {
    let mut args: Vec<_> = env::args_os().skip(1).collect();
    let worker = args.first().is_some_and(|arg| arg == cli::wait::WORKER);
    if worker {
        args.remove(0);
    }
    #[cfg(feature = "smoke")]
    let smoke = args.first().is_some_and(|arg| arg == "--smoke-test");
    #[cfg(not(feature = "smoke"))]
    let smoke = false;
    #[cfg(feature = "smoke")]
    if smoke
        && !worker
        && (env::var_os("CODE_GPUI_WAIT_PROBE").is_some()
            || env::var_os("CODE_GPUI_MERGE_CLI_PROBE").is_some())
    {
        return workbench::smoke::wait_probe::client();
    }

    let (launch, startup, reply) = if smoke {
        (
            None,
            None,
            worker.then(cli::wait::Reply::connect).transpose()?,
        )
    } else {
        let (launch, wait, mode) = Launch::parse_window(args.iter().cloned())?;
        anyhow::ensure!(!worker || wait, "Invalid --wait launch");
        let reply = worker.then(cli::wait::Reply::connect).transpose()?;
        let startup = if let cli::WindowMode::Reuse { explicit } = mode {
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            match cli::routing::forward(&launch, explicit, wait)? {
                cli::routing::Forward::Handled => {
                    if let Some(reply) = reply {
                        reply.complete();
                    }
                    return Ok(());
                }
                cli::routing::Forward::Start(lock) => {
                    #[cfg(feature = "smoke")]
                    anyhow::ensure!(
                        env::var_os("CODE_GPUI_ROUTING_PROBE").is_none(),
                        "No routing fixture is listening"
                    );
                    Some(lock)
                }
            }
            #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
            {
                let _ = explicit;
                anyhow::bail!(
                    "--reuse-window requires local user-verified IPC on macOS, Linux or Windows"
                )
            }
        } else {
            None
        };
        if wait && !worker {
            // The --wait worker repeats discovery while holding its own lock.
            drop(startup);
            let mut client = cli::wait::Client::spawn(&args)?;
            drop(client.child.stdin.take());
            return client.receive();
        }
        (Some(launch), startup, reply)
    };
    gpui_kit::application()
        .with_assets(workbench::EditorAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::builtins()[0].apply(cx);
            for &(id, _, key) in COMMANDS {
                if !key.is_empty() {
                    if id == "recent" {
                        // Ctrl+R belongs to shell history when a terminal has focus.
                        cx.bind_keys([KeyBinding::new(key, Cmd(id), Some("!Terminal"))]);
                        continue;
                    }
                    let key = if cfg!(target_os = "macos") {
                        key.to_owned()
                    } else {
                        key.replace("cmd-", "ctrl-")
                    };
                    let context = if id.starts_with("workbench.action.browser.") {
                        Some("IntegratedBrowser")
                    } else if id == "search.action.openInEditor" {
                        Some("SearchSidebar > Input")
                    } else if id == "rerunSearchEditorSearch" {
                        Some("SearchEditor")
                    } else if workbench::line_commands::is_command(id)
                        || workbench::editor_commands::handles(id)
                    {
                        // Match at the same depth as the editor's Enter binding.
                        Some("CodeTextEditor > Input")
                    } else if matches!(
                        id,
                        "editor.action.addSelectionToNextFindMatch"
                            | "editor.action.selectHighlights"
                            | "editor.action.insertCursorAtEndOfEachLineSelected"
                            | "editor.action.moveSelectionToNextFindMatch"
                            | "editor.action.changeAll"
                    ) {
                        Some("CodeTextEditor")
                    } else {
                        None
                    };
                    bind(&key, id, context, cx);
                }
            }
            let os = cx.platform_info().os;
            for (id, key) in workbench::editor_commands::keys(os) {
                let key = if os == gpui::OperatingSystem::Mac {
                    key.to_owned()
                } else {
                    key.replace("cmd-", "ctrl-")
                };
                bind(&key, id, Some("CodeTextEditor > Input"), cx);
            }
            bind(
                "escape",
                "editor.action.cancelSelectionAnchor",
                Some("SelectionAnchor > Input"),
                cx,
            );
            bind(
                "ctrl-shift-5",
                "workbench.action.terminal.split",
                Some("Terminal"),
                cx,
            );
            #[cfg(target_os = "macos")]
            cx.bind_keys([KeyBinding::new(
                "cmd-\\",
                Cmd("workbench.action.terminal.split"),
                Some("Terminal"),
            )]);
            for (mac, other, id) in [
                (
                    "cmd-alt-left",
                    "alt-left",
                    "workbench.action.terminal.focusPreviousPane",
                ),
                (
                    "cmd-alt-up",
                    "alt-up",
                    "workbench.action.terminal.focusPreviousPane",
                ),
                (
                    "cmd-alt-right",
                    "alt-right",
                    "workbench.action.terminal.focusNextPane",
                ),
                (
                    "cmd-alt-down",
                    "alt-down",
                    "workbench.action.terminal.focusNextPane",
                ),
            ] {
                cx.bind_keys([KeyBinding::new(
                    if cfg!(target_os = "macos") {
                        mac
                    } else {
                        other
                    },
                    Cmd(id),
                    Some("SplitTerminal > Terminal"),
                )]);
            }
            cx.bind_keys([KeyBinding::new("f1", Cmd("commands"), None)]);
            cx.bind_keys([
                KeyBinding::new("f2", Cmd("explorer.rename"), Some("Explorer")),
                KeyBinding::new(
                    if cfg!(windows) {
                        "delete"
                    } else {
                        "cmd-backspace"
                    },
                    Cmd("explorer.trash"),
                    Some("Explorer"),
                ),
                KeyBinding::new(
                    if cfg!(windows) { "ctrl-z" } else { "cmd-z" },
                    input::Undo,
                    Some("CustomEditor"),
                ),
                KeyBinding::new(
                    if cfg!(windows) {
                        "ctrl-shift-z"
                    } else {
                        "cmd-shift-z"
                    },
                    input::Redo,
                    Some("CustomEditor"),
                ),
            ]);
            #[cfg(windows)]
            cx.bind_keys([KeyBinding::new("ctrl-y", input::Redo, Some("CustomEditor"))]);
            let item = |title: &'static str, id| MenuItem::action(title, Cmd(id));
            cx.set_menus([
                Menu::new("Code GPUI").items([
                    item("Command Palette…", "commands"),
                    item("Settings…", "settings"),
                    item(
                        "Keyboard Shortcuts…",
                        "workbench.action.openGlobalKeybindings",
                    ),
                    item("Keyboard Shortcuts (JSON)…", "keybindings"),
                    item("Color Theme…", "theme"),
                    item("File Icon Theme…", "workbench.action.selectIconTheme"),
                    item(
                        "Product Icon Theme…",
                        "workbench.action.selectProductIconTheme",
                    ),
                    item("Manage Workspace Trust…", "workbench.trust.manage"),
                    MenuItem::separator(),
                    item("Quit Code GPUI", "quit"),
                ]),
                Menu::new("File").items([
                    item("New Text File", "new"),
                    item("Open File…", "open"),
                    item("Reopen Editor With…", "openWith"),
                    item("Open Folder…", "folder"),
                    item("Open Workspace from File…", "openWorkspace"),
                    item("Open Recent…", "recent"),
                    item("Clear Recently Opened", "clearRecent"),
                    item("Add Folder to Workspace…", "addFolder"),
                    item("Save Workspace As…", "saveWorkspaceAs"),
                    MenuItem::separator(),
                    item("Save", "save"),
                    item("Save As…", "saveAs"),
                    item("Save All", "saveAll"),
                    item("Toggle Auto Save", "autoSave"),
                    item("Revert File", "revert"),
                    item("Compare Active File with Saved", "compareSaved"),
                    MenuItem::separator(),
                    item("Close Editor", "close"),
                    item("Reopen Closed Editor", "reopenClosed"),
                ]),
                Menu::new("Edit").items([
                    MenuItem::action("Undo", input::Undo),
                    MenuItem::action("Redo", input::Redo),
                    MenuItem::separator(),
                    MenuItem::action("Cut", input::Cut),
                    MenuItem::action("Copy", input::Copy),
                    MenuItem::action("Paste", input::Paste),
                    MenuItem::action("Select All", input::SelectAll),
                    MenuItem::separator(),
                    MenuItem::action("Find", input::Search),
                    item("Find in Files", "search"),
                    item("Replace in Files", "search.replace"),
                    MenuItem::separator(),
                    item("Toggle Line Comment", "editor.action.commentLine"),
                    item("Toggle Block Comment", "editor.action.blockComment"),
                    item("Remove Brackets", "editor.action.removeBrackets"),
                    MenuItem::separator(),
                    item("Show Hover", "hover"),
                    item("Rename Symbol", "renameSymbol"),
                    item("Quick Fix…", "codeAction"),
                    MenuItem::separator(),
                    item("Format Document", "format"),
                    item("Format Selection", "formatSelection"),
                ]),
                Menu::new("Selection").items([
                    item("Expand Selection", "expandSelection"),
                    item("Shrink Selection", "shrinkSelection"),
                    item("Select to Bracket", "editor.action.selectToBracket"),
                    MenuItem::separator(),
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
                    item("Move Line Up", "editor.action.moveLinesUpAction"),
                    item("Move Line Down", "editor.action.moveLinesDownAction"),
                    item("Copy Line Up", "editor.action.copyLinesUpAction"),
                    item("Copy Line Down", "editor.action.copyLinesDownAction"),
                    item("Duplicate Selection", "editor.action.duplicateSelection"),
                ]),
                Menu::new("View").items([
                    item("Explorer", "explorer"),
                    item("Source Control", "scm"),
                    item("Extensions", "extensions"),
                    item("Problems", "problems"),
                    item("Output", "output"),
                    item("Terminal", "terminal"),
                    MenuItem::separator(),
                    item(
                        "Show All Editors by Appearance",
                        "workbench.action.showAllEditors",
                    ),
                    item(
                        "Show All Editors by Most Recently Used",
                        "workbench.action.showAllEditorsByMostRecentlyUsed",
                    ),
                    item(
                        "Show Editors in Active Group",
                        "workbench.action.showEditorsInActiveGroup",
                    ),
                    MenuItem::separator(),
                    item("Split Editor", "split"),
                    item(
                        "Split Editor Orthogonal",
                        "workbench.action.splitEditorOrthogonal",
                    ),
                    MenuItem::submenu(Menu::new("Editor Layout").items([
                        item("Split Up", "workbench.action.splitEditorUp"),
                        item("Split Down", "split.down"),
                        item("Split Left", "workbench.action.splitEditorLeft"),
                        item("Split Right", "workbench.action.splitEditorRight"),
                        MenuItem::separator(),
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
                    ])),
                    MenuItem::submenu(Menu::new("Editor Group Sizes").items([
                        item(
                            "Toggle Maximize Editor Group",
                            "workbench.action.toggleMaximizeEditorGroup",
                        ),
                        item(
                            "Maximize Editor Group and Hide Side Bars",
                            "workbench.action.maximizeEditorHideSidebar",
                        ),
                        item(
                            "Expand Editor Group",
                            "workbench.action.minimizeOtherEditors",
                        ),
                        item(
                            "Expand Editor Group and Hide Side Bars",
                            "workbench.action.minimizeOtherEditorsHideSidebar",
                        ),
                        item(
                            "Toggle Editor Group Sizes",
                            "workbench.action.toggleEditorWidths",
                        ),
                        item(
                            "Reset Editor Group Sizes",
                            "workbench.action.evenEditorWidths",
                        ),
                        item(
                            "Increase Current View Size",
                            "workbench.action.increaseViewSize",
                        ),
                        item(
                            "Decrease Current View Size",
                            "workbench.action.decreaseViewSize",
                        ),
                        item(
                            "Increase Editor Width",
                            "workbench.action.increaseViewWidth",
                        ),
                        item(
                            "Decrease Editor Width",
                            "workbench.action.decreaseViewWidth",
                        ),
                        item(
                            "Increase Editor Height",
                            "workbench.action.increaseViewHeight",
                        ),
                        item(
                            "Decrease Editor Height",
                            "workbench.action.decreaseViewHeight",
                        ),
                    ])),
                    item("Toggle Editor Group Layout", "group.toggleLayout"),
                    MenuItem::submenu(Menu::new("Move Editor").items([
                        item("Move Editor Left", "workbench.action.moveEditorLeftInGroup"),
                        item(
                            "Move Editor Right",
                            "workbench.action.moveEditorRightInGroup",
                        ),
                        item("Move Editor to Start", "workbench.action.moveEditorToStart"),
                        item("Move Editor to End", "workbench.action.moveEditorToEnd"),
                        item(
                            "Move Editor into Previous Group",
                            "workbench.action.moveEditorToPreviousGroup",
                        ),
                        item(
                            "Move Editor into Next Group",
                            "workbench.action.moveEditorToNextGroup",
                        ),
                        item(
                            "Move Editor into First Group",
                            "workbench.action.moveEditorToFirstGroup",
                        ),
                        item(
                            "Move Editor into Last Group",
                            "workbench.action.moveEditorToLastGroup",
                        ),
                        item(
                            "Move Editor into Group Left",
                            "workbench.action.moveEditorToLeftGroup",
                        ),
                        item(
                            "Move Editor into Group Right",
                            "workbench.action.moveEditorToRightGroup",
                        ),
                        item(
                            "Move Editor into Group Above",
                            "workbench.action.moveEditorToAboveGroup",
                        ),
                        item(
                            "Move Editor into Group Below",
                            "workbench.action.moveEditorToBelowGroup",
                        ),
                    ])),
                    MenuItem::submenu(Menu::new("New Editor Group").items([
                        item("New Editor Group Left", "workbench.action.newGroupLeft"),
                        item("New Editor Group Right", "workbench.action.newGroupRight"),
                        item("New Editor Group Above", "workbench.action.newGroupAbove"),
                        item("New Editor Group Below", "workbench.action.newGroupBelow"),
                    ])),
                    MenuItem::submenu(Menu::new("Duplicate Editor Group").items([
                        item(
                            "Duplicate Group Left",
                            "workbench.action.duplicateActiveEditorGroupLeft",
                        ),
                        item(
                            "Duplicate Group Right",
                            "workbench.action.duplicateActiveEditorGroupRight",
                        ),
                        item(
                            "Duplicate Group Up",
                            "workbench.action.duplicateActiveEditorGroupUp",
                        ),
                        item(
                            "Duplicate Group Down",
                            "workbench.action.duplicateActiveEditorGroupDown",
                        ),
                    ])),
                    item("Move Editor into Other Group", "group.move"),
                    MenuItem::submenu(Menu::new("Navigate Editor Groups").items([
                        item("Focus Left", "workbench.action.focusLeftGroup"),
                        item("Focus Right", "workbench.action.focusRightGroup"),
                        item("Focus Above", "workbench.action.focusAboveGroup"),
                        item("Focus Below", "workbench.action.focusBelowGroup"),
                        MenuItem::separator(),
                        item(
                            "Move Group Left",
                            "workbench.action.moveActiveEditorGroupLeft",
                        ),
                        item(
                            "Move Group Right",
                            "workbench.action.moveActiveEditorGroupRight",
                        ),
                        item("Move Group Up", "workbench.action.moveActiveEditorGroupUp"),
                        item(
                            "Move Group Down",
                            "workbench.action.moveActiveEditorGroupDown",
                        ),
                    ])),
                    item("Focus First Editor Group", "group.first"),
                    item("Focus Second Editor Group", "group.second"),
                    item("Focus Next Editor Group", "group.next"),
                    item("Focus Previous Editor Group", "group.previous"),
                    item("Join All Editor Groups", "group.join"),
                    MenuItem::separator(),
                    item("Toggle Primary Side Bar", "sidebar"),
                    item("Toggle Secondary Side Bar", "secondary"),
                    item("Toggle Panel", "panel"),
                    item(
                        "Toggle Centered Layout",
                        "workbench.action.toggleCenteredLayout",
                    ),
                    item("Toggle Zen Mode", "workbench.action.toggleZenMode"),
                    item("Word Wrap", "wrap"),
                    item("Editor Sticky Scroll", "editor.action.toggleStickyScroll"),
                    MenuItem::submenu(Menu::new("Render Whitespace").items([
                        item("None", "editor.action.renderWhitespace.none"),
                        item("Boundary", "editor.action.renderWhitespace.boundary"),
                        item("Selection", "editor.action.renderWhitespace.selection"),
                        item("Trailing", "editor.action.renderWhitespace.trailing"),
                        item("All", "editor.action.renderWhitespace.all"),
                    ])),
                    item("Increase Editor Font Size", "editor.action.fontZoomIn"),
                    item("Decrease Editor Font Size", "editor.action.fontZoomOut"),
                    item("Reset Editor Font Size", "editor.action.fontZoomReset"),
                    MenuItem::separator(),
                    item("Fold", "editor.fold"),
                    item("Unfold", "editor.unfold"),
                    item("Toggle Fold", "editor.toggleFold"),
                    item("Fold All", "editor.foldAll"),
                    item("Unfold All", "editor.unfoldAll"),
                ]),
                Menu::new("Run").items([
                    item("Start Debugging / Continue", "debug.start"),
                    item("Run Without Debugging", "debug.run"),
                    item("Select and Start Debugging…", "debug.selectAndStart"),
                    item("Select Debug Session…", "debug.selectSession"),
                    item("Pause", "debug.pause"),
                    item("Stop Debugging", "debug.stop"),
                    item("Stop Launch Group", "debug.stopGroup"),
                    item("Stop All Debug Sessions", "debug.stopAll"),
                    MenuItem::separator(),
                    item("Step Over", "debug.next"),
                    item("Step Into", "debug.stepIn"),
                    item("Step Out", "debug.stepOut"),
                    item("Step Back", "debug.stepBack"),
                    item("Reverse Continue", "debug.reverseContinue"),
                    item("Step Into Target…", "debug.stepIntoTarget"),
                    item("Run to Cursor", "debug.runToCursor"),
                    item("Jump to Cursor", "debug.jumpToCursor"),
                    item("Restart Frame", "debug.restartFrame"),
                    item("Focus Next Paused Thread", "debug.nextThread"),
                    MenuItem::separator(),
                    item("Toggle Breakpoint", "debug.toggle"),
                    item("Add Function Breakpoint…", "debug.functionAdd"),
                    item("Run and Debug", "debug.view"),
                    item("Debug Console", "debug.console"),
                    item("Add Watch Expression…", "debug.watchAdd"),
                    item("Evaluate Expression…", "debug.evaluate"),
                ]),
                Menu::new("Go").items([
                    item("Go to File…", "quick"),
                    item("Go to Line…", "line"),
                    item("Go to Bracket", "editor.action.jumpToBracket"),
                    item("Go to Symbol in Editor…", "gotoSymbol"),
                    item("Go to Symbol in Workspace…", "showAllSymbols"),
                    item("Go to Definition", "definition"),
                    item("Go to Declaration", "declaration"),
                    item("Go to Type Definition", "typeDefinition"),
                    item("Go to Implementations", "implementation"),
                    item("Go to References", "references"),
                    item("Show Call Hierarchy", "editor.showCallHierarchy"),
                    item("Show Type Hierarchy", "editor.showTypeHierarchy"),
                    item("Go to Next Change", "workbench.action.editor.nextChange"),
                    item(
                        "Go to Previous Change",
                        "workbench.action.editor.previousChange",
                    ),
                    item("Go to Next Symbol Highlight", "navigate.next"),
                    item("Go to Previous Symbol Highlight", "navigate.prev"),
                    MenuItem::separator(),
                    item("Back", "back"),
                    item("Forward", "forward"),
                ]),
            ]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            #[cfg(feature = "smoke")]
            if smoke {
                if let Some(reply) = reply {
                    workbench::smoke::wait_probe::window(&args[1..], reply, cx);
                } else {
                    workbench::smoke::run(cx);
                }
                return;
            }
            cx.activate(true);
            let launch = launch.expect("launch arguments");
            // Finder starts a bundle in /. Never index the whole drive by default.
            if launch.project.folders[0].path.parent().is_none() && env::args_os().len() == 1 {
                let selection = cx.prompt_for_paths(gpui::PathPromptOptions {
                    directories: true,
                    files: false,
                    multiple: false,
                    prompt: Some("Open Folder".into()),
                });
                cx.spawn(async move |cx| {
                    let chosen = selection
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                        .and_then(|mut paths| paths.pop());
                    cx.update(|cx| match chosen {
                        Some(root) => open(
                            Launch {
                                project: workspace::Project::single(root),
                                ..launch
                            },
                            cx,
                        ),
                        None => cx.quit(),
                    });
                })
                .detach();
            } else {
                open_startup(launch, reply, startup, cx);
            }
        });
    #[cfg(windows)]
    webview::cleanup_profiles();
    #[cfg(feature = "smoke")]
    if workbench::smoke::FAILED.load(std::sync::atomic::Ordering::Relaxed) {
        anyhow::bail!("Workbench smoke test failed");
    }
    Ok(())
}
