mod address;
mod cli;
mod default_keys;
mod disk;
mod document;
mod elevated;
mod external;
mod glob;
mod host;
mod installed;
mod jsonc;
mod long_path;
mod pattern;
mod policies;
mod processes;
mod profile_lock;
mod proxies;
mod registry;
mod releases;
mod remote;
mod shell_env;
mod small_file;
mod system;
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
            cli::Begin::Open(options, input) => Some((*options, input)),
        }
    };
    let mut ask = workbench::profiles::Ask::Usual;
    // Nothing to open means the windows of the last time.
    let mut bare = false;
    let mut links = vec![];
    let (launch, startup, reply) = if let Some((options, mut input)) = begun {
        ask = cli::profile::read(&options)?;
        // Tests don't start in the folder of the last time.
        let develop = &cli::session().develop;
        bare = cli::is_bare(&options) && develop.tests.is_none();
        links.clone_from(&options.links);
        let asked = cli::Asked::read(&options)?;
        anyhow::ensure!(!worker || asked.wait, "Invalid --wait launch");
        if !worker
            && !develop.is_on()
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
            disk::never_wait_here();
            theme::init(cx);
            document::grammars::adapt();
            theme::find(theme::DARK).unwrap().apply(cx);
            let os = cx.platform_info().os;
            let commands: Vec<_> = COMMANDS.iter().map(|&(id, _, keys)| (id, keys)).collect();
            workbench::bind_text_keys(cx);
            for key in default_keys::early(os, &commands) {
                bind(&key.keys, key.id, key.place.as_deref(), cx);
            }
            workbench::bind_notebook_keys(cx);
            workbench::bind_page_keys(cx);
            for key in default_keys::late(os, &commands) {
                bind(&key.keys, key.id, key.place.as_deref(), cx);
            }
            // These press a button, whatever they do in the view around it.
            for key in ["enter", "space"] {
                let button = Some(workbench::parts::toolbar::CONTEXT);
                cx.bind_keys([KeyBinding::new(key, gpui::NoAction, button)]);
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
                KeyBinding::new("ctrl-insert", input::Copy, Some("ImagePreview")),
                // Menus show the last one.
                KeyBinding::new(copy, input::Copy, Some("ImagePreview")),
            ]);
            #[cfg(any(target_os = "macos", windows))]
            {
                let is_mac = cfg!(target_os = "macos");
                let mut find = |mac: &'static str, windows: &'static str, id| {
                    let keys = if is_mac { mac } else { windows };
                    cx.bind_keys([KeyBinding::new(keys, Cmd(id), Some("PdfPreview"))]);
                };
                find("cmd-f", "ctrl-f", "pdfPreview.find");
                find("cmd-g", "f3", "pdfPreview.findNext");
                find("cmd-shift-g", "shift-f3", "pdfPreview.findPrevious");
            }
            if cfg!(target_os = "macos") {
                workbench::main_menu::bind_mac(cx);
            }
            if let Some((keys, id, place)) = workbench::development::key() {
                bind(keys, id, Some(place), cx);
            }
            workbench::main_menu::publish(cx);
            cx.on_window_closed(|cx, _| {
                windows::closed(cx);
                if cx.windows().is_empty() {
                    windows::end(cx)
                }
            })
            .detach();
            workbench::proxy_sign_in::watch(cx);
            #[cfg(keyring)]
            workbench::keyring::watch(cx);
            #[cfg(drawn_pages)]
            cx.set_global(webview::PageClipboard {
                put: workbench::clipboard::put,
                get: workbench::clipboard::get,
            });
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
                workbench::development::listen(cx);
                workbench::launcher::begin(cx);
                workbench::app_links::listen(links, urls, cx);
            }
        });
    #[cfg(windows)]
    webview::cleanup_profiles();
    if let Some(code) = workbench::development::exit_code() {
        std::process::exit(code);
    }
    #[cfg(feature = "smoke")]
    if workbench::smoke::FAILED.load(std::sync::atomic::Ordering::Relaxed) {
        anyhow::bail!("Workbench smoke test failed");
    }
    Ok(())
}
