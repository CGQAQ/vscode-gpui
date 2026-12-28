//! Links into this app that a browser or another program opens. One names a
//! file, as `code-gpui://file/C:/a.txt:3`, a folder of another computer, as
//! `code-gpui://vscode-remote/ssh-remote+box/work`, or an extension that handles
//! the rest of it. None of this happens before the user agrees. Others only show
//! the page of an extension or a setting.
use super::{
    notices::{
        model::{Act, Button, Level, Notice},
        text::Text,
    },
    windows::Place,
    *,
};
use crate::{cli, registry, remote};
use gpui::{App, WeakEntity};
use std::time::Instant;

pub(super) const SETTING: &str = "security.promptForLocalFileProtocolHandling";
/// The same for files of other computers.
pub(super) const THERE: &str = "security.promptForRemoteFileProtocolHandling";
const START: &str = "code-gpui:";
const LONGEST: usize = 64 * 1024;
/// How long a link waits for the extension host. A slow start is no refusal.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Link {
    Path {
        /// As it is written, maybe with a line and a column.
        text: String,
        /// Whether it wants a window of its own.
        new: bool,
    },
    /// Something on another computer.
    There {
        /// The address as people read it.
        text: String,
        path: PathBuf,
        /// Nobody here knows what is there. As in VS Code, a line makes it a
        /// file, and everything else is a folder.
        at: Option<Pos>,
        new: bool,
    },
    Extension {
        id: String,
        url: String,
    },
    /// The page of an extension.
    Page(String),
    /// The settings, maybe only one of them.
    Settings(Option<String>),
}

/// The number of the window that a link wants to come back to.
pub(super) fn window(url: &str) -> Option<u32> {
    let url = url::Url::parse(url).ok()?;
    let mut all = url.query_pairs();
    let (_, value) = all.find(|(name, _)| name == "windowId")?;
    value.parse().ok()
}

impl Link {
    /// This looks at the text only. A path can name another computer, which
    /// must not notice anything before the user agrees.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let known = text
            .get(..START.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(START));
        if !known || text.len() > LONGEST {
            return None;
        }
        let url = url::Url::parse(text).ok()?;
        let Some(host) = url.host_str() else {
            if url.path() == "workspace" {
                return Some(Self::Path {
                    text: file_in(url.query()?)?,
                    new: false,
                });
            }
            // `code-gpui:extension/publisher.name`
            let (publisher, name) = registry::split(url.path().strip_prefix("extension/")?)?;
            return Some(Self::Page(format!("{publisher}.{name}")));
        };
        match &*host.to_ascii_lowercase() {
            "file" => {}
            "vscode-remote" => return Self::there(&url),
            "settings" => {
                let mut parts = url.path().split('/').filter(|part| !part.is_empty());
                let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
                let name = parts.next().filter(|name| name.chars().all(plain));
                return Some(Self::Settings(name.map(str::to_owned)));
            }
            host => {
                let (publisher, name) = registry::split(host)?;
                return Some(Self::Extension {
                    id: format!("{publisher}.{name}"),
                    url: text.to_owned(),
                });
            }
        }
        let path = percent_encoding::percent_decode_str(url.path());
        let path = path.decode_utf8().ok()?;
        Some(Self::Path {
            text: native(&path)?,
            new: wants_window(&url),
        })
    }

    /// The first part of the path is the computer.
    fn there(url: &url::Url) -> Option<Self> {
        let whole = percent_encoding::percent_decode_str(url.path());
        let whole = whole.decode_utf8().ok().filter(|whole| is_plain(whole))?;
        let whole = whole.strip_prefix('/')?;
        let (authority, path) = match whole.find('/') {
            Some(at) => whole.split_at(at),
            None => (whole, "/"),
        };
        let text = format!("vscode-remote://{authority}{path}");
        let path = remote::path(authority, path)?;
        let (path, at) = match cli::goto_target(&path) {
            Ok((path, at)) => (path.to_owned(), at),
            Err(_) => (path, None),
        };
        let new = wants_window(url);
        Some(Self::There {
            text,
            path,
            at,
            new,
        })
    }

    /// Whether this window has the folder for it.
    fn fits(&self, app: &Workbench) -> bool {
        let mut folders = app.workspace.project.folders.iter();
        match self {
            Self::Path { text, .. } => folders.any(|folder| is_inside(text, &folder.path)),
            Self::There { path, .. } => folders.any(|folder| path.starts_with(&folder.path)),
            _ => false,
        }
    }

    /// Whether this window is at least connected to the computer of a file.
    fn is_near(&self, app: &Workbench) -> bool {
        matches!(self, Self::There { path, at: Some(_), .. } if app.is_on_computer_of(path))
    }
}

fn wants_window(url: &url::Url) -> bool {
    let mut names = url.query_pairs();
    names.any(|(name, value)| name == "windowId" && value == "_blank")
}

/// Characters that turn the direction of a text can hide in the question what
/// a path really is.
fn is_plain(text: &str) -> bool {
    let turns = |c: char| matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    !text.chars().any(|c| c.is_control() || turns(c))
}

/// The file that `env.asExternalUri` has made a link for.
fn file_in(address: &str) -> Option<String> {
    // It is escaped a second time unless somebody made it easier to read.
    let whole = percent_encoding::percent_decode_str(address);
    let whole = match address.starts_with("file:") {
        true => address.into(),
        false => whole.decode_utf8().ok()?,
    };
    let url = url::Url::parse(&whole).ok()?;
    let path = percent_encoding::percent_decode_str(url.path());
    let path = path.decode_utf8().ok()?;
    let path = match url.host_str() {
        Some(host) => format!("//{host}{path}"),
        None => path.into_owned(),
    };
    (url.scheme() == "file").then(|| native(&path)).flatten()
}

/// The path of an address as this system writes it.
fn native(path: &str) -> Option<String> {
    let mut text = path.to_owned();
    if cfg!(windows) {
        let bytes = path.as_bytes();
        // `/C:/a.txt` has a slash in front that no path has.
        if bytes.get(2) == Some(&b':') && bytes[1].is_ascii_alphabetic() {
            text.remove(0);
        }
        text = text.replace('/', "\\");
    }
    (is_plain(&text) && Path::new(&text).is_absolute()).then_some(text)
}

/// Whether a folder has this path, as far as the texts say. Windows doesn't
/// tell capital letters from small ones.
fn is_inside(path: &str, folder: &Path) -> bool {
    if cfg!(windows) {
        let folder = folder.to_string_lossy().to_lowercase();
        return Path::new(&path.to_lowercase()).starts_with(folder);
    }
    Path::new(path).starts_with(folder)
}

/// What the user wants to open, now that they agreed.
fn target(text: &str) -> (PathBuf, Option<Pos>) {
    let whole = Path::new(text);
    if whole.exists() {
        return (whole.to_owned(), None);
    }
    match cli::goto_target(whole) {
        Ok((path, position)) => (path.to_owned(), position),
        Err(_) => (whole.to_owned(), None),
    }
}

/// Extension links that came before their extension could run.
#[derive(Default)]
pub(super) struct Links {
    /// This window in links that lead back to it.
    own: u32,
    waiting: Vec<(Instant, String, String)>,
}

impl Links {
    pub fn new() -> Self {
        let id = u64::from_str_radix(&windows::window_id(), 16).unwrap_or_default();
        Self {
            // Zero is no window.
            own: (id as u32).max(1),
            waiting: vec![],
        }
    }

    pub fn own(&self) -> u32 {
        self.own
    }
}

/// The app, which passes on what the system wants to open later.
pub(crate) fn application(sender: async_channel::Sender<Vec<String>>) -> gpui::Application {
    let system = gpui_kit::platform::current_platform(false);
    #[cfg(all(windows, feature = "smoke"))]
    let system = match crate::zoomed::is_on() {
        true => crate::zoomed::platform(system),
        false => system,
    };
    #[cfg(not(windows))]
    let system = crate::zoomed::platform(system);
    let app = gpui::Application::with_platform(system);
    app.on_open_urls(move |urls| {
        let _ = sender.try_send(urls);
    });
    app
}

/// Open the links of this start, and what the system sends later. macOS starts
/// no second process for a link, or for a file that somebody opens in Finder.
pub(crate) fn listen(
    mut links: Vec<String>,
    later: async_channel::Receiver<Vec<String>>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        loop {
            // The windows of a start take a moment.
            while !links.is_empty() && cx.update(|cx| windows::views(cx).is_empty()) {
                let timer = cx.background_executor().timer(Duration::from_millis(50));
                timer.await;
            }
            cx.update(|cx| {
                let mut files = vec![];
                for link in links.drain(..) {
                    match document(&link) {
                        Some(path) if is_text(&path) => files.push(path),
                        Some(path) => open_document(path, cx),
                        None => receive(&link, cx),
                    }
                }
                open_documents(files, cx);
            });
            match later.recv().await {
                Ok(next) => links = next,
                Err(_) => break,
            }
        }
    })
    .detach();
}

/// Only the system names a file so. `--open-url` doesn't come here with one.
fn document(url: &str) -> Option<PathBuf> {
    let url = url::Url::parse(url).ok()?;
    let file = url.scheme() == "file";
    file.then(|| url.to_file_path().ok()).flatten()
}

/// Folders and workspaces have a setting of their own.
fn is_text(path: &Path) -> bool {
    path.is_file() && path.extension().is_none_or(|end| end != "code-workspace")
}

/// Files that somebody opened at once stay together.
fn open_documents(files: Vec<PathBuf>, cx: &mut App) {
    if files.is_empty() {
        return;
    }
    let last = windows::views(cx).pop();
    let app = last.as_ref().and_then(|(_, view)| view.upgrade());
    // A start without anything has a window that nobody uses yet.
    let unused = app.is_some_and(|app| {
        let app = app.read(cx);
        let project = &app.workspace.project;
        app.tabs.is_empty() && project.is_empty() && project.file.is_none()
    });
    let apart = windows::arrivals::apart(windows::arrivals::Source::Finder, cx);
    if unused || !apart {
        for file in files {
            open_document(file, cx);
        }
    } else if let Some((handle, view)) = last {
        let _ = handle.update(cx, |_, _, cx| {
            view.update(cx, |app, cx| app.open_in_empty_window(files, cx))
        });
    }
}

fn open_document(path: PathBuf, cx: &mut App) {
    let views = windows::views(cx);
    let holds = |view: &WeakEntity<Workbench>| {
        let app = view.upgrade()?;
        let mut folders = app.read(cx).workspace.project.folders.iter();
        folders
            .any(|folder| path.starts_with(&folder.path))
            .then_some(())
    };
    let best = views.iter().rev().find(|(_, view)| holds(view).is_some());
    let Some((handle, view)) = best.or(views.last()).cloned() else {
        return;
    };
    let _ = handle.update(cx, |_, w, cx| {
        crate::workbench::front::bring_app(w, cx);
        view.update(cx, |app, cx| {
            app.open_linked_path(&path.to_string_lossy(), false, w, cx)
        })
    });
}

/// Give a link to the window that it belongs to.
pub(crate) fn receive(url: &str, cx: &mut App) {
    let views = windows::views(cx);
    let Some(link) = Link::read(url) else {
        if let Some((handle, view)) = views.last().cloned() {
            let _ = handle.update(cx, |_, _, cx| {
                view.update(cx, |app, cx| {
                    app.message("warn", "Code GPUI doesn't know what this link is for.", cx);
                })
            });
        }
        return;
    };
    let number = window(url);
    let fits = |app: &Workbench| match &link {
        Link::Extension { .. } => number == Some(app.app_links.own),
        link => link.fits(app),
    };
    let find = |fits: &dyn Fn(&Workbench) -> bool| {
        views.iter().rev().find(|(_, view)| {
            let app = view.upgrade();
            app.is_some_and(|app| fits(app.read(cx)))
        })
    };
    let best = find(&fits).or_else(|| find(&|app| link.is_near(app)));
    let Some((handle, view)) = best.or(views.last()).cloned() else {
        return;
    };
    let _ = handle.update(cx, |_, w, cx| {
        crate::workbench::front::bring_app(w, cx);
        view.update(cx, |app, cx| app.open_link(link, w, cx))
    });
}

impl Workbench {
    pub(super) fn open_link(&mut self, link: Link, w: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::Path { .. } | Link::There { .. } => self.ask_about_path(link, w, cx),
            Link::Page(id) => self.show_extension(&id, w, cx),
            Link::Settings(name) => self.show_settings(name.as_deref(), w, cx),
            Link::Extension { id, url } => {
                if self.is_loaded(&id) && self.host.is_some() {
                    return self.send(json!({"type":"appLink", "url":url}));
                }
                // One that is built in only runs when somebody needs it.
                let built_in = crate::installed::built_in::version(&id).is_some();
                if built_in && self.host.is_none() {
                    self.start_host(w, cx);
                }
                let installed = self.installed.iter().any(|path| {
                    let name = path.file_stem().and_then(|name| name.to_str());
                    name.is_some_and(|name| name.eq_ignore_ascii_case(&id))
                });
                let off = self.disabled_reason(&id).is_some();
                let ready = self.developer.marks.has(developer::startup::READY);
                let soon = self.host.is_some() && !ready;
                let runs = built_in || installed && self.is_trusted();
                if !off && (soon || runs && self.host.is_none()) {
                    self.app_links.waiting.push((Instant::now(), id, url));
                    return;
                }
                self.miss_extension(&id, installed || built_in, cx);
            }
        }
    }

    /// The extensions run. Links can wait for them, but not for ever.
    pub(super) fn open_waiting_links(&mut self, cx: &mut Context<Self>) {
        for (since, id, url) in std::mem::take(&mut self.app_links.waiting) {
            if since.elapsed() > PATIENCE {
                continue;
            }
            if self.is_loaded(&id) {
                self.send(json!({"type":"appLink", "url":url}));
            } else {
                self.miss_extension(&id, true, cx);
            }
        }
    }

    fn miss_extension(&mut self, id: &str, here: bool, cx: &mut Context<Self>) {
        let what = match here {
            true => "does not run in this window",
            false => "is not installed",
        };
        let text = format!("A link wants to open the extension '{id}', which {what}.");
        let notice = Notice::new(Level::Info, Text::plain(text));
        let button = Button {
            label: "Show Extension".into(),
            act: Act::Find(id.to_owned()),
        };
        self.post(notice.with_buttons(vec![button]), cx);
    }

    /// Ask as VS Code does. Any page of the web can open such a link.
    fn ask_about_path(&mut self, link: Link, w: &mut Window, cx: &mut Context<Self>) {
        let (text, setting) = match &link {
            Link::Path { text, .. } => (text, SETTING),
            Link::There { text, .. } => (text, THERE),
            _ => return,
        };
        if windows::preferences(cx)[setting] == false {
            return self.open_agreed(link, w, cx);
        }
        let workspace = text.to_lowercase().ends_with(".code-workspace");
        let what = match &link {
            _ if workspace => "workspace file",
            Link::There { at: None, .. } => "folder",
            _ => "file or folder",
        };
        let question = format!(
            "An external application wants to open '{text}' in Code GPUI. Do you want to open this {what}?"
        );
        let prompt = w.ask(
            PromptLevel::Warning,
            &question,
            Some(
                "If you did not initiate this request, it may represent an attempted attack on your system. Unless you took an explicit action to initiate this request, you should press 'No'.",
            ),
            &["No", "Yes", "Yes, and Don't Ask Again"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = prompt.await.unwrap_or(0);
            if answer == 0 {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                if answer == 2
                    && let Err(error) = app.write_preference(false, setting, json!(false), cx)
                {
                    app.message("error", format!("{error:#}"), cx);
                }
                app.open_agreed(link, w, cx);
            });
        })
        .detach();
    }

    fn open_agreed(&mut self, link: Link, w: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::Path { text, new } => self.open_linked_path(&text, new, w, cx),
            Link::There { path, at, new, .. } => self.open_linked_there(path, at, new, w, cx),
            _ => {}
        }
    }

    fn is_on_computer_of(&self, path: &Path) -> bool {
        let there = remote::authority(path).unwrap_or_default();
        (self.authority()).is_some_and(|here| here.eq_ignore_ascii_case(there))
    }

    fn open_linked_there(
        &mut self,
        path: PathBuf,
        at: Option<Pos>,
        new: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if at.is_none() {
            let place = if new { Place::New } else { Place::Usual };
            return self.open_project(workspace::Project::open(vec![path]), place, w, cx);
        }
        if !new && self.is_on_computer_of(&path) {
            self.open_file(&path, at, w, cx);
            return;
        }
        let there = remote::authority(&path).unwrap_or_default();
        let Some(project) = workspace::Project::empty_at(windows::window_id(), there) else {
            return;
        };
        let launch = Launch {
            project,
            files: vec![cli::StartupEditor::File(path, at)],
            extensions: vec![],
            disable_extensions: self.disable_extensions,
        };
        cx.defer(move |cx| windows::open(launch, Default::default(), None, None, cx));
    }

    fn open_linked_path(&mut self, text: &str, new: bool, w: &mut Window, cx: &mut Context<Self>) {
        let (path, position) = target(text);
        let path = workspace::canonicalize(&path).unwrap_or(path);
        let workspace = path.extension().is_some_and(|end| end == "code-workspace");
        if path.is_dir() || workspace && path.is_file() {
            let place = if new { Place::New } else { Place::Usual };
            let project = workspace::Project::open(vec![path]);
            return self.open_project(project, place, w, cx);
        }
        if !path.is_file() {
            let text = format!(
                "The path '{}' does not exist on this computer.",
                path.display()
            );
            return self.message("error", text, cx);
        }
        if !new {
            self.open_file(&path, position, w, cx);
            return;
        }
        let launch = Launch {
            project: workspace::Project::empty(windows::window_id()),
            files: vec![cli::StartupEditor::File(path, position)],
            extensions: vec![],
            disable_extensions: self.disable_extensions,
        };
        cx.defer(move |cx| windows::open(launch, Default::default(), None, None, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(url: &str) -> Option<(String, bool)> {
        match Link::read(url)? {
            Link::Path { text, new } => Some((text, new)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_link_names_a_path_of_this_system() {
        let (url, text) = if cfg!(windows) {
            (
                "code-gpui://file/c:/My%20work/%C3%A4.txt:3:4",
                r"c:\My work\ä.txt:3:4",
            )
        } else {
            (
                "code-gpui://file/My%20work/%C3%A4.txt:3:4",
                "/My work/ä.txt:3:4",
            )
        };
        assert_eq!(path(url), Some((text.into(), false)));
        let own = format!("{url}?windowId=_blank");
        assert_eq!(path(&own), Some((text.into(), true)));
        assert_eq!(
            path(&url.replace("code-gpui", "Code-GPUI")),
            Some((text.into(), false))
        );
        #[cfg(windows)]
        assert_eq!(
            path("code-gpui://file//server/share/a.txt"),
            Some((r"\\server\share\a.txt".into(), false))
        );
        // This is what extensions get for a file.
        let own = url.replacen("code-gpui://file", "code-gpui:workspace?file://", 1);
        assert_eq!(path(&own), Some((text.into(), false)));
        let own = own
            .replace('%', "%25")
            .replacen("file://", "file%3A%2F%2F", 1);
        assert_eq!(path(&own), Some((text.into(), false)));
        #[cfg(windows)]
        assert_eq!(
            path("code-gpui:workspace?file://server/share/a.txt"),
            Some((r"\\server\share\a.txt".into(), false))
        );
        for wrong in [
            "code-gpui:workspace",
            "code-gpui:workspace?shelf:/a.txt",
            "code-gpui:workspace?C:/a.txt",
            "code-gpui://file",
            "code-gpui://file/a%00b",
            "code-gpui://file/a%0Ab",
            "code-gpui://file/%FF",
            "code-gpui:file/c:/a",
            "code-gpui:extension/a",
            "code-gpui:extension/a.b/c",
            "code-gpui:extensions/a.b",
            "vscode://file/c:/a.txt",
            "file:///c:/a.txt",
            "code-gpui://",
            "code-gpui://workspace/x",
        ] {
            assert_eq!(Link::read(wrong), None, "{wrong}");
        }
        assert_eq!(Link::read(&format!("{url}{}", "a".repeat(LONGEST))), None);
        assert_eq!(Link::read(&url.replace("%C3%A4", "%E2%80%AEtxt")), None);
        #[cfg(windows)]
        assert_eq!(Link::read("code-gpui://file/a.txt"), None);
    }

    #[test]
    fn a_link_names_a_place_on_another_computer() {
        let there = |url: &str| match Link::read(url)? {
            Link::There {
                text,
                path,
                at,
                new,
            } => Some((text, path, at, new)),
            other => panic!("{other:?}"),
        };
        let at = |path: &str| remote::path("ssh-remote+box", path).unwrap();
        let start = "code-gpui://vscode-remote/ssh-remote+box";
        let text = |path: &str| format!("vscode-remote://ssh-remote+box{path}");
        let line = |line, character| Some(Pos { line, character });
        for (end, path, position, new) in [
            ("/home/me", "/home/me", None, false),
            ("/home/me/?windowId=_blank", "/home/me/", None, true),
            ("/My%20work/a.txt", "/My work/a.txt", None, false),
            ("/a.txt:3?windowId=_blank", "/a.txt", line(2, 0), true),
            ("/c:/a.txt:3:4", "/c:/a.txt", line(2, 3), false),
            ("/c:", "/c:", None, false),
            ("/a.txt:x", "/a.txt:x", None, false),
            ("", "/", None, false),
        ] {
            let (said, found, found_at, own) = there(&format!("{start}{end}")).unwrap();
            assert_eq!((found, found_at, own), (at(path), position, new), "{end}");
            assert!(said.starts_with(&text(path)), "{said}");
        }
        // A plus sign and the name of the computer can be escaped.
        let (said, path, ..) = there("code-gpui://vscode-remote/ssh-remote%2Bbox/a").unwrap();
        assert_eq!((said, path), (text("/a"), at("/a")));
        for wrong in [
            "",
            "/",
            "//a",
            "/a%2Fb%00/c",
            "/box/%E2%80%AEtxt",
            "/box/a%0Ab",
        ] {
            let url = format!("code-gpui://vscode-remote{wrong}");
            assert_eq!(Link::read(&url), None, "{wrong}");
        }
    }

    #[test]
    fn other_links_belong_to_extensions() {
        let url = "code-gpui://Some.Extension/done?code=a%20b&windowId=17";
        assert_eq!(
            Link::read(&format!(" {url}\n")),
            Some(Link::Extension {
                id: "some.extension".into(),
                url: url.into(),
            })
        );
        assert_eq!(window(url), Some(17));
        assert_eq!(window("code-gpui://a.b/c?windowId=_blank"), None);
        assert_eq!(window("code-gpui://a.b/c"), None);
    }

    #[test]
    fn some_links_only_show_something() {
        let page = Some(Link::Page("Some.Extension".into()));
        assert_eq!(Link::read("code-gpui:extension/Some.Extension"), page);
        for (end, name) in [
            ("", None),
            ("/", None),
            ("/editor.fontSize", Some("editor.fontSize")),
            ("/a%20b", None),
        ] {
            let found = Link::read(&format!("code-gpui://settings{end}"));
            assert_eq!(found, Some(Link::Settings(name.map(str::to_owned))));
        }
    }

    #[test]
    fn files_of_the_system_are_not_folders_or_workspaces() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        for (name, text) in [("a.txt", true), ("a", true), ("a.code-workspace", false)] {
            let path = dir.path().join(name);
            assert!(!is_text(&path));
            std::fs::write(&path, "")?;
            assert_eq!(is_text(&path), text, "{name}");
            let url = url::Url::from_file_path(&path).unwrap();
            assert_eq!(document(url.as_str()), Some(path));
        }
        assert!(!is_text(dir.path()));
        Ok(())
    }

    #[test]
    fn a_folder_has_what_is_below_it() {
        let (folder, file) = if cfg!(windows) {
            (r"c:\My work", r"C:\my Work\a.txt")
        } else {
            ("/My work", "/My work/a.txt")
        };
        assert!(is_inside(file, Path::new(folder)));
        assert!(!is_inside(
            &file.replacen("ork", "ork 2", 1),
            Path::new(folder)
        ));
    }

    #[test]
    fn the_line_is_read_when_the_path_is_known() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "")?;
        let text = file.to_str().unwrap();
        assert_eq!(target(text), (file.clone(), None));
        let position = Pos {
            line: 6,
            character: 0,
        };
        assert_eq!(target(&format!("{text}:7")), (file.clone(), Some(position)));
        assert_eq!(target(&format!("{text}:x")).1, None);
        let odd = format!("{text}:7");
        #[cfg(unix)]
        {
            std::fs::write(&odd, "")?;
            assert_eq!(target(&odd), (odd.into(), None));
        }
        #[cfg(windows)]
        assert!(!Path::new(&odd).exists());
        Ok(())
    }
}
