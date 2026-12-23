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
    App, Bounds, KeyBinding, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions, point,
    prelude::*, px, size,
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
        window_min_size: Some(size(px(400.), px(270.))),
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
                    let context = if id == workbench::frame::FULL_SCREEN {
                        // F11 steps into a call while debugging.
                        Some("!Debugging")
                    } else if id == "debug.stepIn" {
                        Some("Debugging")
                    } else if id.starts_with("workbench.action.browser.") {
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
            cx.set_menus(workbench::main_menu::menus(cfg!(target_os = "macos")));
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
