mod cli;
mod document;
mod elevated;
mod external;
mod host;
mod installed;
mod jsonc;
mod long_path;
mod pattern;
mod processes;
mod profile_lock;
mod registry;
mod releases;
mod shell_env;
mod terminal;
mod theme;
mod unc;
mod vsix;
mod webview;
mod window_picture;
mod workbench;
mod workspace;

use anyhow::Result;
use cli::Launch;
use gpui::KeyBinding;
use gpui_kit::component::input;
use std::env;
use workbench::{COMMANDS, Cmd, windows};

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
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    if let Some(code) = cli::helper::run(&env::args_os().skip(1).collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    #[cfg(feature = "smoke")]
    if let Some(code) = workbench::smoke::command_line() {
        std::process::exit(code);
    }
    // The shortcuts of the installer have the same name. A window that is pinned
    // to the taskbar then starts as they do, without a console.
    // SAFETY: The text is a constant, and no window exists yet.
    #[cfg(windows)]
    unsafe {
        use ::windows::{Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID, core::w};
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("CodeGPUI.Editor"));
    }
    workbench::developer::startup::begin();
    let mut args: Vec<_> = env::args_os().skip(1).collect();
    if let Some(done) = elevated::worker(&args) {
        return done;
    }
    #[cfg(unix)]
    if let Some(done) = shell_env::worker(&args) {
        return Ok(done?);
    }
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

    let begun = if smoke {
        None
    } else {
        match cli::begin(&args, worker)? {
            cli::Begin::Done(code) => std::process::exit(code),
            cli::Begin::Open(options, input) => Some((options, input)),
        }
    };
    let mut ask = workbench::profiles::Ask::Usual;
    // Nothing to open means the windows of the last time.
    let mut bare = false;
    let mut links = vec![];
    let (launch, startup, reply) = if let Some((options, mut input)) = begun {
        ask = cli::profile::read(&options)?;
        bare = cli::is_bare(&options);
        links.clone_from(&options.links);
        let asked = cli::Asked::read(&options)?;
        anyhow::ensure!(!worker || asked.wait, "Invalid --wait launch");
        if !worker
            && (bare && windows::wake::forward() || asked.hand_over(&options, input.as_mut()))
        {
            return Ok(());
        }
        if asked.takes_files()
            && ask == workbench::profiles::Ask::Usual
            && windows::arrivals::hand_over(asked.launch.files.clone())
        {
            // The window shows the text while more of it comes.
            if let Some(input) = &mut input {
                input.finish();
            }
            return Ok(());
        }
        let (wait, mode) = (asked.wait, asked.mode);
        let reply = worker.then(cli::wait::Reply::connect).transpose()?;
        let startup = if let cli::WindowMode::Reuse { explicit } = mode {
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            match cli::routing::forward(&asked.launch, explicit, wait)? {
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
                    if asked.last_window() {
                        return Ok(());
                    }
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
            let file = input.as_ref().map(|input| &input.path);
            let mut client = cli::wait::Client::spawn(&args, file)?;
            drop(client.child.stdin.take());
            let done = client.receive();
            if let Some(file) = file {
                // Nobody needs the text any more.
                let _ = std::fs::remove_file(file);
            }
            return done;
        }
        (Some(asked.launch), startup, reply)
    } else {
        let reply = worker.then(cli::wait::Reply::connect).transpose()?;
        (None, None, reply)
    };
    // The app would run without a window and say nothing.
    #[cfg(target_os = "linux")]
    if !["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
    {
        anyhow::bail!("Code GPUI needs a display. DISPLAY and WAYLAND_DISPLAY are not set");
    }
    #[cfg(unix)]
    if !smoke {
        shell_env::start();
    }
    let (sender, urls) = async_channel::unbounded();
    workbench::app_links::application(sender)
        .with_assets(workbench::EditorAssets)
        .run(move |cx| {
            theme::init(cx);
            document::grammars::adapt();
            theme::find(theme::DARK).unwrap().apply(cx);
            for &(id, _, key) in COMMANDS {
                if !key.is_empty() && workbench::merge_key_context(id).is_none() {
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
                    let context = if id == "saveAs" {
                        // The same key takes a picture for a report.
                        Some("!IssueReporter")
                    } else if id.starts_with("workbench.action.issueReporter.") {
                        Some("IssueReporter")
                    } else if id == workbench::frame::FULL_SCREEN {
                        // F11 steps into a call while debugging.
                        Some("!Debugging")
                    } else if id == "workbench.action.focusNextPart" {
                        // F6 pauses a program that runs.
                        Some("!Running")
                    } else if id == "debug.pause" {
                        Some("Running")
                    } else if matches!(
                        id,
                        "debug.stepIn" | "debug.stepIntoTarget" | "debug.restart"
                    ) {
                        Some("Debugging")
                    } else if id.starts_with("workbench.action.editor.") && id.ends_with("Change") {
                        // A comparison has its own commands with these keys.
                        Some("!Comparison && !MultiDiff")
                    } else if matches!(id, "navigate.next" | "navigate.prev") {
                        // They open the Accessible Diff Viewer in a comparison.
                        Some("!DiffEditor")
                    } else if matches!(
                        id,
                        "editor.action.marker.next" | "editor.action.marker.prev"
                    ) {
                        // These keys go through test messages while one is open.
                        Some("!TestPeek")
                    } else if id.starts_with("testing.goTo")
                        || id == "testing.toggleTestingPeekHistory"
                    {
                        Some("TestPeek")
                    } else if id.starts_with("testing.coverage.goTo") {
                        Some("CodeTextEditor")
                    } else if id == "workbench.action.keybindingsReference" {
                        // In a text this key reverts the selected lines.
                        Some("!(CodeTextEditor > Input) && !Comparison")
                    } else if id == "workbench.action.collapseVisibleComments" {
                        // The key is only taken while a comment is visible.
                        Some("CommentWidget > CodeTextEditor > Input")
                    } else if let Some(context) =
                        workbench::diff_key_context(id).or(workbench::halves::key_context(id))
                    {
                        Some(context)
                    } else if let Some(context) = workbench::multi_diff_key_context(id) {
                        Some(context)
                    } else if id == workbench::walkthroughs::BACK {
                        Some("WelcomePage")
                    } else if workbench::playground::scrolls(id) {
                        Some(workbench::playground::CONTEXT)
                    } else if id.starts_with("workbench.action.browser.") {
                        Some("IntegratedBrowser")
                    } else if workbench::is_repl_command(id) {
                        Some("Repls && !Terminal")
                    } else if id == "search.action.openInEditor" {
                        Some("SearchSidebar > Input")
                    } else if id == "rerunSearchEditorSearch" {
                        Some("SearchEditor")
                    } else if id == "editor.action.defineKeybinding" {
                        Some("KeyFile > Input")
                    } else if workbench::line_commands::is_command(id)
                        || workbench::editor_commands::handles(id)
                        || workbench::debug::in_editor(id)
                        || id == workbench::linked_editing::START
                        || id == workbench::detection::DETECT
                        || workbench::code_actions::handles(id)
                        || workbench::quick_diff::handles(id)
                        || id == workbench::menu_key::SHOW
                    {
                        // Match at the same depth as the editor's Enter binding.
                        Some("CodeTextEditor > Input")
                    } else if let Some(context) = workbench::git_key_context(id) {
                        Some(context)
                    } else if workbench::in_message(id) {
                        Some("ScmInput > Input")
                    } else if id.starts_with("workbench.action.moveActiveEditorGroup") {
                        // The same keys move a view that has the keyboard.
                        Some("!FocusedView")
                    } else if id.starts_with("views.moveView") {
                        Some("FocusedView")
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
                    if workbench::in_every_text(id) {
                        bind(&key, id, Some("Notebook > Input"), cx);
                    }
                }
            }
            let os = cx.platform_info().os;
            for (id, key) in workbench::trigger_keys(os) {
                bind(key, id, Some("CodeTextEditor > Input"), cx);
                bind(key, id, Some("Notebook > Input"), cx);
            }
            for (id, key) in workbench::editor_commands::keys(os) {
                let key = if os == gpui::OperatingSystem::Mac {
                    key.to_owned()
                } else {
                    key.replace("cmd-", "ctrl-")
                };
                bind(&key, id, Some("CodeTextEditor > Input"), cx);
            }
            workbench::bind_notebook_keys(cx);
            workbench::bind_page_keys(cx);
            // These come after the keys of an editor, to win over them.
            for &(id, _, key) in COMMANDS {
                if let Some(context) = workbench::merge_key_context(id) {
                    let key = if os == gpui::OperatingSystem::Mac {
                        key.to_owned()
                    } else {
                        key.replace("cmd-", "ctrl-")
                    };
                    bind(&key, id, Some(context), cx);
                }
            }
            // Breadcrumbs come before Replace with Next Value, as in VS Code.
            bind(
                "secondary-shift-.",
                workbench::PICK_CRUMBS,
                Some("CodeTextEditor > Input"),
                cx,
            );
            for (id, key) in workbench::selecting::COLUMN_KEYS {
                bind(key, id, Some("ColumnSelection > Input"), cx);
            }
            for (id, key) in windows::keys(os) {
                let key = if os == gpui::OperatingSystem::Mac {
                    key.to_owned()
                } else {
                    key.replace("cmd-", "ctrl-")
                };
                bind(&key, id, None, cx);
            }
            bind("f2", "explorer.rename", Some("ExplorerName > Input"), cx);
            for (id, key) in workbench::explorer::keys(os) {
                let key = if os == gpui::OperatingSystem::Mac {
                    key.to_owned()
                } else {
                    key.replace("cmd-", "ctrl-")
                };
                bind(&key, id, Some("Explorer"), cx);
            }
            for (id, key) in workbench::ports::keys(os) {
                bind(
                    &key.replace("cmd-", "secondary-"),
                    id,
                    Some("PortsView"),
                    cx,
                );
            }
            for (id, key, list) in workbench::debug::keys(os) {
                bind(&key.replace("cmd-", "secondary-"), id, Some(list), cx);
            }
            for (id, key, context) in workbench::search_keys(os) {
                let key = if os == gpui::OperatingSystem::Mac {
                    key.to_owned()
                } else {
                    key.replace("cmd-", "ctrl-")
                };
                bind(&key, id, Some(context), cx);
            }
            for key in ["f3", "secondary-alt-f"] {
                bind(key, "list.find", Some("Outline || Explorer"), cx);
            }
            bind(
                "escape",
                "editor.action.cancelSelectionAnchor",
                Some("SelectionAnchor > Input"),
                cx,
            );
            // These press a button, whatever they do in the view around it.
            for key in ["enter", "space"] {
                let button = Some(workbench::parts::toolbar::CONTEXT);
                cx.bind_keys([KeyBinding::new(key, gpui::NoAction, button)]);
            }
            for (id, key) in workbench::modal::KEYS.into_iter().skip(1) {
                bind(key, id, Some("ModalNavigation"), cx);
            }
            let menu = workbench::menu_key::SHOW;
            let in_window = "EditorWindow > Input";
            for context in ["CodeTextEditor > Input", "Notebook > Input", in_window] {
                bind(workbench::menu_key::KEY, menu, Some(context), cx);
            }
            bind("shift-f10", menu, Some(in_window), cx);
            for (id, key, context) in workbench::details_find_keys(os) {
                bind(key, id, Some(context), cx);
            }
            // Escape closes the find widget first.
            for context in workbench::finder::CONTEXTS {
                for (id, key) in workbench::finder::keys(os) {
                    bind(key, id, Some(context), cx);
                }
            }
            for (id, key, context) in workbench::webviews::keys(os) {
                bind(key, id, Some(context), cx);
            }
            // These win over the keys that work everywhere.
            for (id, key, context) in workbench::browser_keys(os) {
                bind(&key, id, Some(context), cx);
            }
            if let Some((id, key)) = workbench::browser_open_key(os) {
                bind(key, id, None, cx);
            }
            for (id, key) in workbench::accessible_view::keys(os) {
                bind(key, id, Some(workbench::accessible_view::CONTEXT), cx);
            }
            let (id, key, context) = workbench::reading::CURSOR_KEYS;
            bind(key, id, Some(context), cx);
            if os == gpui::OperatingSystem::Linux {
                // The desktop can have the other keys.
                bind("alt-f1", workbench::accessible_view::HELP, None, cx);
                bind("alt-f2", workbench::accessible_view::VIEW, None, cx);
            }
            for (id, key) in workbench::quick_diff::KEYS {
                let key = if os == gpui::OperatingSystem::Mac {
                    key.to_owned()
                } else {
                    key.replace("cmd-", "ctrl-")
                };
                bind(&key, id, Some("QuickDiff > Input"), cx);
            }
            for (id, key) in workbench::debug::exception_box::KEYS {
                bind(key, id, Some("Exception > Input"), cx);
                bind(key, id, Some("ExceptionBox"), cx);
            }
            for (id, key) in workbench::debug::edit::KEYS {
                use workbench::debug::edit::{ACCEPT, AROUND, CONTEXT};
                bind(key, id, Some(&format!("{CONTEXT} > Input")), cx);
                if id != ACCEPT {
                    bind(key, id, Some(CONTEXT), cx);
                    bind(key, id, Some(&format!("{AROUND} > Input")), cx);
                }
            }
            for (keys, id) in [
                ("-shift-=", workbench::frame::ZOOM_IN),
                ("-shift--", workbench::frame::ZOOM_OUT),
            ] {
                let held = if cfg!(target_os = "macos") {
                    "cmd"
                } else {
                    "ctrl"
                };
                bind(&format!("{held}{keys}"), id, None, cx);
            }
            bind(
                "ctrl-shift-5",
                "workbench.action.terminal.split",
                Some("Terminal"),
                cx,
            );
            let list = Some("TerminalTabs");
            let id = "workbench.action.terminal.splitActiveTab";
            bind("ctrl-shift-5", id, list, cx);
            let id = "workbench.action.terminal.killActiveTab";
            bind("delete", id, list, cx);
            #[cfg(target_os = "macos")]
            bind("cmd-backspace", id, list, cx);
            // Enter does it on macOS.
            #[cfg(not(target_os = "macos"))]
            bind("f2", "workbench.action.terminal.renameActiveTab", list, cx);
            let id = "workbench.action.terminal.sizeToContentWidth";
            bind("alt-z", id, Some("Terminal"), cx);
            #[cfg(target_os = "macos")]
            cx.bind_keys([KeyBinding::new(
                "cmd-\\",
                Cmd("workbench.action.terminal.split"),
                Some("Terminal"),
            )]);
            #[cfg(target_os = "macos")]
            cx.bind_keys([KeyBinding::new(
                "cmd-\\",
                Cmd("workbench.action.terminal.splitActiveTab"),
                Some("TerminalTabs"),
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
            if os != gpui::OperatingSystem::Mac {
                bind("ctrl-e", "quick", None, cx);
            }
            cx.bind_keys([
                KeyBinding::new(
                    if cfg!(target_os = "macos") {
                        "cmd-z"
                    } else {
                        "ctrl-z"
                    },
                    input::Undo,
                    Some("CustomEditor"),
                ),
                KeyBinding::new(
                    if cfg!(target_os = "macos") {
                        "cmd-shift-z"
                    } else {
                        "ctrl-shift-z"
                    },
                    input::Redo,
                    Some("CustomEditor"),
                ),
            ]);
            #[cfg(not(target_os = "macos"))]
            cx.bind_keys([KeyBinding::new("ctrl-y", input::Redo, Some("CustomEditor"))]);
            let copy = if cfg!(target_os = "macos") {
                "cmd-c"
            } else {
                "ctrl-c"
            };
            cx.bind_keys([
                KeyBinding::new(copy, input::Copy, Some("ImagePreview")),
                KeyBinding::new("ctrl-insert", input::Copy, Some("ImagePreview")),
            ]);
            #[cfg(windows)]
            cx.bind_keys([
                KeyBinding::new("ctrl-f", Cmd("pdfPreview.find"), Some("PdfPreview")),
                KeyBinding::new("f3", Cmd("pdfPreview.findNext"), Some("PdfPreview")),
                KeyBinding::new(
                    "shift-f3",
                    Cmd("pdfPreview.findPrevious"),
                    Some("PdfPreview"),
                ),
            ]);
            if cfg!(target_os = "macos") {
                workbench::main_menu::bind_mac(cx);
            }
            cx.set_menus(workbench::main_menu::menus(cfg!(target_os = "macos")));
            cx.on_window_closed(|cx, _| {
                windows::closed(cx);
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
            if reply.is_some() {
                // A command waits for this window alone.
                windows::open(launch, ask, reply, startup, cx);
            } else {
                windows::start(launch, ask, bare, startup, cx);
                workbench::launcher::begin(cx);
                workbench::app_links::listen(links, urls, cx);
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
