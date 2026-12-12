mod document;
mod host;
mod terminal;
mod vsix;
mod webview;
mod workbench;
mod workspace;

use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Bounds, KeyBinding, Menu, MenuItem, TaskExt as _, TitlebarOptions, WindowBounds,
    WindowOptions, point, prelude::*, px, rgb, size,
};
use gpui_kit::component::{Theme, ThemeMode, input};
use std::{env, path::PathBuf};
use workbench::{COMMANDS, Cmd, Workbench};

struct Launch {
    root: PathBuf,
    files: Vec<PathBuf>,
    extensions: Vec<PathBuf>,
}

impl Launch {
    fn parse() -> Result<Self> {
        let mut args = env::args_os().skip(1);
        let mut root = None;
        let mut files = vec![];
        let mut extensions = vec![];
        while let Some(arg) = args.next() {
            if arg == "--version" || arg == "-V" {
                println!("Code GPUI {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            if arg == "--help" || arg == "-h" {
                println!(
                    "code-gpui [folder] [files...] [--extension <trusted-extension-directory-or-vsix>]...\nExtensions run as your user. Only load trusted code in trusted workspaces."
                );
                std::process::exit(0);
            }
            if arg == "--extension" {
                extensions.push(
                    PathBuf::from(args.next().context("Missing --extension path")?)
                        .canonicalize()?,
                );
                continue;
            }
            let path = PathBuf::from(arg);
            let path = path
                .canonicalize()
                .with_context(|| format!("Cannot open {}", path.display()))?;
            if path.is_dir() {
                ensure!(root.replace(path).is_none(), "Pass one workspace folder");
            } else {
                files.push(path);
            }
        }
        let root = root
            .or_else(|| files.first()?.parent().map(PathBuf::from))
            .unwrap_or(env::current_dir()?);
        Ok(Self {
            root,
            files,
            extensions,
        })
    }
}

fn open(launch: Launch, cx: &mut App) {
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
        cx.new(|cx| Workbench::new(launch, window, cx))
    })
    .detach_and_log_err(cx);
}

fn main() -> Result<()> {
    #[cfg(feature = "smoke")]
    let smoke = env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--smoke-test");
    #[cfg(not(feature = "smoke"))]
    let smoke = false;
    let launch = if smoke { None } else { Some(Launch::parse()?) };
    gpui_kit::application()
        .with_assets(workbench::EditorAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            let theme = Theme::global_mut(cx);
            theme.colors.background = rgb(0x1f1f1f).into();
            theme.colors.foreground = rgb(0xcccccc).into();
            theme.colors.selection = rgb(0x264f78).into();
            theme.colors.ring = rgb(0x0078d4).into();
            theme.mono_font_size = px(13.);
            theme.radius = px(2.);
            theme.focus_ring = false;
            let style = &mut std::sync::Arc::make_mut(&mut theme.highlight_theme).style;
            style.editor_background = Some(rgb(0x1f1f1f).into());
            style.editor_gutter_background = style.editor_background;
            style.editor_active_line = Some(rgb(0x262626).into());
            let token = |color: u32| {
                Some(
                    serde_json::from_value(serde_json::json!({"color":format!("#{color:06x}")}))
                        .unwrap(),
                )
            };
            let syntax = &mut style.syntax;
            syntax.keyword = token(0x569cd6);
            syntax.string = token(0xce9178);
            syntax.number = token(0xb5cea8);
            syntax.function = token(0xdcdcaa);
            syntax.type_ = token(0x4ec9b0);
            syntax.comment = token(0x6a9955);
            syntax.variable = token(0x9cdcfe);
            syntax.property = token(0x9cdcfe);
            syntax.constant = token(0x4fc1ff);
            Theme::sync_base(cx);
            for &(id, _, key) in COMMANDS {
                if !key.is_empty() {
                    let key = if cfg!(target_os = "macos") {
                        key.to_owned()
                    } else {
                        key.replace("cmd-", "ctrl-")
                    };
                    cx.bind_keys([KeyBinding::load(
                        &key,
                        Box::new(Cmd(id)),
                        None,
                        false,
                        None,
                        cx,
                    )
                    .expect("valid binding")]);
                }
            }
            cx.bind_keys([KeyBinding::new("f1", Cmd("commands"), None)]);
            cx.bind_keys([
                KeyBinding::new("cmd-z", input::Undo, Some("CustomEditor")),
                KeyBinding::new("cmd-shift-z", input::Redo, Some("CustomEditor")),
            ]);
            let item = |title: &'static str, id| MenuItem::action(title, Cmd(id));
            cx.set_menus([
                Menu::new("Code GPUI").items([
                    item("Command Palette…", "commands"),
                    MenuItem::separator(),
                    item("Quit Code GPUI", "quit"),
                ]),
                Menu::new("File").items([
                    item("New Text File", "new"),
                    item("Open File…", "open"),
                    item("Reopen Editor With…", "openWith"),
                    item("Open Folder…", "folder"),
                    MenuItem::separator(),
                    item("Save", "save"),
                    item("Save As…", "saveAs"),
                    item("Save All", "saveAll"),
                    item("Revert File", "revert"),
                    MenuItem::separator(),
                    item("Close Editor", "close"),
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
                    MenuItem::separator(),
                    item("Show Hover", "hover"),
                    item("Rename Symbol", "renameSymbol"),
                    item("Quick Fix…", "codeAction"),
                ]),
                Menu::new("View").items([
                    item("Explorer", "explorer"),
                    item("Source Control", "scm"),
                    item("Extensions", "extensions"),
                    item("Problems", "problems"),
                    item("Output", "output"),
                    item("Terminal", "terminal"),
                    MenuItem::separator(),
                    item("Toggle Primary Side Bar", "sidebar"),
                    item("Toggle Panel", "panel"),
                    item("Word Wrap", "wrap"),
                ]),
                Menu::new("Run").items([
                    item("Start Debugging / Continue", "debug.start"),
                    item("Pause", "debug.pause"),
                    item("Stop Debugging", "debug.stop"),
                    MenuItem::separator(),
                    item("Step Over", "debug.next"),
                    item("Step Into", "debug.stepIn"),
                    item("Step Out", "debug.stepOut"),
                    MenuItem::separator(),
                    item("Toggle Breakpoint", "debug.toggle"),
                    item("Run and Debug", "debug.view"),
                    item("Debug Console", "debug.console"),
                    item("Evaluate Expression…", "debug.evaluate"),
                ]),
                Menu::new("Go").items([
                    item("Go to File…", "quick"),
                    item("Go to Line…", "line"),
                    item("Go to Definition", "definition"),
                    item("Go to Declaration", "declaration"),
                    item("Go to Type Definition", "typeDefinition"),
                    item("Go to Implementations", "implementation"),
                    item("Go to References", "references"),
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
                workbench::smoke::run(cx);
                return;
            }
            cx.activate(true);
            let launch = launch.expect("launch arguments");
            // Finder starts a bundle in /. Never index the whole drive by default.
            if launch.root.parent().is_none() && env::args_os().len() == 1 {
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
                        Some(root) => open(Launch { root, ..launch }, cx),
                        None => cx.quit(),
                    });
                })
                .detach();
            } else {
                open(launch, cx);
            }
        });
    Ok(())
}
