//! Sound, videos and PDF files. A web page shows them, which gets nothing but
//! the file.
use super::{
    Kind,
    codecs::{self, Info},
    decode, has_extension,
    viewer::message_page,
};
#[cfg(any(target_os = "macos", windows))]
use crate::webview::Finder;
use crate::{
    disk,
    document::Stamp,
    remote, theme,
    webview::{Far, Offline, Panel, far_address, file_address},
    workbench::bound::{Here as _, UpdateHere as _},
};
use gpui::{
    App, AppContext as _, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, WindowId, div, prelude::FluentBuilder as _, rgb,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use std::{
    io::{self, Read as _, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tempfile::TempDir;

#[derive(Clone)]
pub enum Event {
    OpenAsText,
    /// Open the file with the program that the system has for it.
    OpenOutside,
    /// Show the video large, or in its tab again.
    Large,
    /// Someone followed a link of a PDF file.
    Link(String),
    /// Someone clicked or typed in the page.
    Active,
    /// The page got the focus.
    Used,
}

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub kind: Kind,
    pub starts: bool,
    pub repeats: bool,
    /// The video takes all of the room.
    pub whole: bool,
    /// The video has a button that shows it large.
    pub grows: bool,
}

/// What the system may open. It chooses the program by the ending of a file,
/// and the page can show any file.
const KNOWN: [&str; 35] = [
    "aac", "avi", "flv", "m1v", "m2a", "m2v", "m3a", "mid", "midi", "mk3d", "mks", "mkv", "mov",
    "movie", "mp2", "mp2a", "mp3", "mp4", "mp4a", "mp4v", "mpe", "mpeg", "mpg", "mpg4", "mpga",
    "oga", "ogg", "ogv", "opus", "qt", "spx", "wav", "webm", "wma", "wmv",
];

/// How often a changed file elsewhere is looked at until it stays the same.
const ROUNDS: u32 = 20;

/// Other programs can't get at a file elsewhere.
pub fn opens_outside(path: &Path) -> bool {
    has_extension(path, &KNOWN) && !remote::is(path)
}

fn stamp(path: &Path) -> Option<Stamp> {
    match remote::is(path) {
        true => Stamp::there(&disk::metadata(path).ok()?),
        false => Stamp::read(path),
    }
}

/// The name of a file elsewhere in the address that a page has for it.
fn name_there(path: &Path) -> Option<String> {
    const PLAIN: AsciiSet = NON_ALPHANUMERIC.remove(b'.').remove(b'-').remove(b'_');
    Some(utf8_percent_encode(&remote::uri(path)?, &PLAIN).to_string())
}

/// Reads those of the files that aren't on this computer, and no others.
fn far(files: &[PathBuf]) -> Option<Far> {
    let files = files.iter().filter(|path| remote::is(path));
    let files: Vec<_> = files
        .filter_map(|path| Some((name_there(path)?, path.clone())))
        .collect();
    if files.is_empty() {
        return None;
    }
    Some(Arc::new(move |name, at, count| {
        let (_, path) = files.iter().find(|(own, _)| own == name)?;
        let (meta, bytes) = disk::part(path, at, count).ok()?;
        Some((bytes, meta.len))
    }))
}

/// What is known of a file before a page plays it.
struct Found {
    stamp: Option<Stamp>,
    bytes: Option<u64>,
    /// A list of other addresses is no sound or video.
    list: bool,
    /// Whether it begins like a PDF file, and whether it also ends like one.
    pdf: (bool, bool),
}

/// Look for a mark in so many bytes at the start or at the end of a file.
fn has(file: &mut dyn disk::Bytes, end: bool, length: u64, mark: &[u8]) -> io::Result<bool> {
    let size = file.seek(SeekFrom::End(0))?;
    let start = if end { size.saturating_sub(length) } else { 0 };
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![];
    file.take(length).read_to_end(&mut bytes)?;
    Ok(bytes.windows(mark.len()).any(|part| part == mark))
}

impl Found {
    fn read(path: &Path, kind: Kind) -> Self {
        let mut file = disk::open(path).ok();
        let mut has = |end, length, mark: &[u8]| {
            let file = file.as_mut().map(|(_, file)| file);
            file.is_some_and(|file| has(file, end, length, mark).unwrap_or(false))
        };
        // The end can be far away.
        let ends = kind == Kind::Pdf && has(true, 1024, b"%%EOF");
        let (list, pdf) = (has(false, 7, b"#EXTM3U"), has(false, 1029, b"%PDF-"));
        let meta = file.map(|(meta, _)| meta);
        Self {
            list,
            pdf: (pdf, ends),
            stamp: match remote::is(path) {
                true => meta.as_ref().and_then(Stamp::there),
                false => Stamp::read(path),
            },
            bytes: meta.map(|meta| meta.len),
        }
    }
}

pub struct Player {
    path: PathBuf,
    /// The files that the page may read.
    files: Vec<PathBuf>,
    options: Options,
    panel: Option<Panel>,
    /// The window that has the page.
    window: Option<WindowId>,
    #[cfg(any(target_os = "macos", windows))]
    finder: Option<Finder>,
    /// The number of the current match, and how many there are.
    found: Option<(i32, i32)>,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    finds: bool,
    /// Why there is no page.
    trouble: Option<SharedString>,
    /// Nothing plays or is read before someone looks at the tab.
    asked: bool,
    bytes: Option<u64>,
    stamp: Option<Stamp>,
    /// Another computer has told that the file changed.
    changed: bool,
    version: u64,
    /// The page has the focus as soon as it is there.
    focus: FocusHandle,
    load: Option<Task<()>>,
    watch: Option<Task<()>>,
    _follow: Vec<Subscription>,
    /// The file is a copy of another version. It goes with the page.
    _copy: Option<TempDir>,
}

impl EventEmitter<Event> for Player {}

impl Focusable for Player {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        #[cfg(any(target_os = "macos", windows))]
        if let Some(panel) = &self.panel {
            return panel.focus_handle(cx);
        }
        let _ = cx;
        self.focus.clone()
    }
}

impl Player {
    pub fn new(path: PathBuf, options: Options, cx: &mut Context<Self>) -> Self {
        Self {
            files: vec![path.clone()],
            path,
            options,
            panel: None,
            window: None,
            #[cfg(any(target_os = "macos", windows))]
            finder: None,
            found: None,
            finds: false,
            trouble: None,
            asked: false,
            bytes: None,
            stamp: None,
            changed: false,
            version: 0,
            focus: cx.focus_handle(),
            load: None,
            watch: None,
            _follow: vec![],
            _copy: None,
        }
    }

    /// Play another version of a file. The page needs a file of its own for it.
    pub fn of_version(
        name: &Path,
        contents: Arc<[u8]>,
        options: Options,
        cx: &mut Context<Self>,
    ) -> Self {
        let copy = tempfile::Builder::new().prefix("code-gpui-").tempdir().ok();
        let folder = copy.as_ref().map(TempDir::path).unwrap_or(Path::new(""));
        let path = folder.join(plain_name(name));
        let mut player = Self::new(path.clone(), options, cx);
        player._copy = copy;
        // The page is read as soon as the file is there.
        player.asked = true;
        let write = cx.background_spawn(async move { std::fs::write(path, &contents) });
        player.load = Some(cx.spawn(async move |this, cx| {
            let _ = write.await;
            let _ = this.update(cx, |player, cx| {
                (player.asked, player.load) = (false, None);
                cx.notify();
            });
        }));
        player
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn bytes(&self) -> Option<u64> {
        self.bytes
    }

    #[cfg(windows)]
    pub fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
        if let Some(panel) = &self.panel {
            panel.exclude_overlay(bounds);
        }
    }

    /// Tell the page whether it is above the editors, where Escape leaves it.
    #[cfg(any(target_os = "macos", windows))]
    pub fn tell_size(&self, large: bool) {
        if let Some(panel) = self.panel.as_ref().filter(|_| self.options.grows) {
            let _ = panel.post_message(&json!({"large": large}));
        }
    }

    #[cfg(feature = "smoke")]
    pub fn window(&self) -> Option<WindowId> {
        self.window
    }

    #[cfg(feature = "smoke")]
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    #[cfg(feature = "smoke")]
    pub fn panel(&self) -> Option<&Panel> {
        self.panel.as_ref()
    }

    /// Let the same page play all of these, one after the other.
    pub fn with_files(mut self, files: Vec<PathBuf>) -> Self {
        self.files = files;
        self
    }

    /// The file is elsewhere and can be another one by now.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.changed = true;
        cx.notify();
    }

    pub fn go_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.trouble.is_some() || !self.files.contains(&path) {
            self.files = vec![path.clone()];
            self.close();
        }
        self.path = path;
        (self.trouble, self.asked) = (None, false);
        (self.load, self.watch) = (None, None);
        cx.notify();
    }

    /// The tab is in this window now. The page goes on there.
    pub fn enter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let here = w.window_handle().window_id();
        if self.window.is_none_or(|shown| shown == here) {
            return;
        }
        let entered = self.panel.as_mut().map(|panel| panel.enter(w, cx));
        self.window = Some(here);
        // It was large only in the other window.
        #[cfg(any(target_os = "macos", windows))]
        self.tell_size(false);
        if let Some(Err(error)) = entered {
            self.trouble = Some(error.to_string().into());
            self.close();
        }
        self.follow(w, cx);
        cx.notify();
    }

    /// Hear when the page gets the keyboard. A click in it does not reach the
    /// window.
    fn follow(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let focus = self.focus_handle(cx);
        self._follow = vec![cx.on_focus(&focus, w, |_, _, cx| cx.emit(Event::Used))];
    }

    pub fn found(&self) -> Option<(i32, i32)> {
        self.found
    }

    /// Look for text in a PDF file, or go to its next match, or back.
    #[cfg(any(target_os = "macos", windows))]
    pub fn find(
        &mut self,
        text: &str,
        back: Option<bool>,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let Some(panel) = &self.panel else {
            self.found = Some((0, 0));
            return Ok(());
        };
        if self.finder.is_none() {
            let (tell, found) = async_channel::unbounded();
            self.finder = Some(panel.pdf_finder(tell)?);
            cx.spawn(async move |this, cx| {
                while let Ok(found) = found.recv().await {
                    let set = |player: &mut Self, cx: &mut Context<Self>| {
                        // The page can answer after the end of a search.
                        if player.found != Some(found) && player.finds {
                            player.found = Some(found);
                            cx.notify();
                        }
                    };
                    if this.update(cx, set).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        self.finds = !text.is_empty();
        if back.is_none() {
            self.found = None;
        }
        self.finder.as_ref().unwrap().find(text, back)
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    pub fn find(&mut self, _: &str, _: Option<bool>, _: &mut Context<Self>) -> anyhow::Result<()> {
        Ok(())
    }

    pub fn stop_find(&mut self, cx: &mut Context<Self>) {
        self.end_find();
        cx.notify();
    }

    fn end_find(&mut self) {
        #[cfg(any(target_os = "macos", windows))]
        if let Some(finder) = &self.finder {
            let _ = finder.stop();
        }
        (self.found, self.finds) = (None, false);
    }

    fn close(&mut self) {
        self.panel = None;
        #[cfg(any(target_os = "macos", windows))]
        self.finder.take();
        (self.found, self.finds) = (None, false);
    }

    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (path, kind) = (self.path.clone(), self.options.kind);
        let look = cx.background_spawn(async move { Found::read(&path, kind) });
        self.load = Some(cx.spawn_in(w, async move |this, cx| {
            let found = look.await;
            let _ = this.update_here(cx, |player, w, cx| {
                player.load = None;
                player.show(found, w, cx);
                cx.notify();
            });
        }));
        // Another computer tells when it changes.
        if self.watch.is_none() && !remote::is(&self.path) {
            self.watch = Some(self.watch(w, cx));
        }
    }

    /// Read the file again after another program changed it.
    fn watch(&self, w: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let path = self.path.clone();
        let there = remote::is(&path);
        cx.spawn_in(w, async move |this, cx| {
            let (mut before, mut rounds) = (None, 0);
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let path = path.clone();
                let now = cx.background_spawn(async move { stamp(&path) }).await;
                // A program that is still writing would stop the page again
                // and again.
                let still = now.is_some() && now == before;
                before = now;
                let update = this.update_here(cx, |player, w, cx| {
                    let busy = player.load.is_some();
                    if still && now != player.stamp && !busy {
                        player.load(w, cx);
                    }
                    busy
                });
                let Ok(busy) = update else {
                    break;
                };
                rounds += 1;
                // The next change begins again.
                if there && (still && !busy || now.is_none() || rounds == ROUNDS) {
                    break;
                }
            }
        })
    }

    fn show(&mut self, found: Found, w: &mut Window, cx: &mut Context<Self>) {
        self.stamp = found.stamp;
        let pdf = self.options.kind == Kind::Pdf;
        if pdf && self.panel.is_some() && found.pdf != (true, true) {
            // Another program is still writing it.
            return;
        }
        (self.bytes, self.trouble) = (found.bytes, None);
        let most = decode::MAX_FILE;
        if pdf && (!found.pdf.0 || found.bytes.is_some_and(|bytes| bytes > most)) {
            let large = format!("The PDF file is larger than {} MB.", most / 1024 / 1024);
            let text = if found.pdf.0 {
                large
            } else {
                failure(Kind::Pdf).into()
            };
            self.trouble = Some(text.into());
            self.close();
            return;
        }
        self.version += 1;
        self.end_find();
        let page = page(&self.path, self.options, self.version, found.list);
        let shown = match (page, &mut self.panel) {
            (Some(html), Some(panel)) => panel.set_html(&html),
            (Some(html), None) => self.open(&html, w, cx),
            (None, _) => Err(anyhow::anyhow!(failure(self.options.kind))),
        };
        #[cfg(target_os = "macos")]
        let shown = shown.and_then(|()| match &self.panel {
            Some(panel) if pdf => {
                let address = address(&self.path, self.version);
                panel.show_file(&address.map(|(_, address)| address).unwrap_or_default())
            }
            _ => Ok(()),
        });
        if let Err(error) = shown {
            self.trouble = Some(error.to_string().into());
            self.close();
        }
    }

    fn open(&mut self, html: &str, w: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let (send, messages) = async_channel::unbounded();
        let (follow, links) = async_channel::unbounded();
        let allowed = Offline {
            // The viewer for PDF files needs none.
            scripts: self.options.kind != Kind::Pdf,
            roots: self.files.clone(),
            far: far(&self.files),
            // Other files begin like a PDF file too, and would be a page.
            mime: (self.options.kind == Kind::Pdf).then_some("application/pdf"),
        };
        let panel = Panel::offline(w, cx, html, allowed, follow, move |message| {
            let _ = send.try_send(message);
        })?;
        let (used, active) = async_channel::bounded(1);
        panel.set_activity_sender(used);
        cx.spawn(async move |this, cx| {
            while let Ok(message) = messages.recv().await {
                if this
                    .update(cx, |player, cx| player.hear(&message, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while active.recv().await.is_ok() {
                if this.update(cx, |_, cx| cx.emit(Event::Active)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(link) = links.recv().await {
                let emit = |_: &mut Self, cx: &mut Context<Self>| cx.emit(Event::Link(link));
                if this.update(cx, emit).is_err() {
                    break;
                }
            }
        })
        .detach();
        #[cfg(windows)]
        if self.options.kind == Kind::Pdf {
            panel.reserve_pdf_find();
        }
        #[cfg(target_os = "macos")]
        if self.options.kind == Kind::Pdf {
            panel.reserve::<crate::workbench::Cmd>();
        }
        let waits = self.focus.is_focused(w);
        self.panel = Some(panel);
        self.window = Some(w.window_handle().window_id());
        self.follow(w, cx);
        if waits {
            w.focus(&self.focus_handle(cx), cx);
        }
        Ok(())
    }

    fn hear(&mut self, message: &Value, cx: &mut Context<Self>) {
        match message.as_str() {
            Some("text") => cx.emit(Event::OpenAsText),
            Some("outside") => cx.emit(Event::OpenOutside),
            Some("large") => cx.emit(Event::Large),
            Some("codecs") => {
                let (path, version) = (self.path.clone(), self.version);
                let look = async move { codecs::read(disk::open(&path).ok()?.1) };
                let look = cx.background_spawn(look);
                cx.spawn(async move |this, cx| {
                    let Some(info) = look.await else {
                        return;
                    };
                    let _ = this.update(cx, |player, _| {
                        let outside = opens_outside(&player.path);
                        let message = message_about(&info, player.options.kind, outside);
                        if let Some(panel) = &player.panel
                            && player.version == version
                        {
                            let _ = panel.post_message(&message);
                        }
                    });
                })
                .detach();
            }
            _ => {}
        }
    }
}

/// A name that every system allows for a file.
fn plain_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let plain = |c: char| match c {
        '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
        c if c.is_control() => '_',
        c => c,
    };
    name.chars().map(plain).collect()
}

fn failure(kind: Kind) -> &'static str {
    match kind {
        Kind::Pdf => "The file is not a valid PDF document.",
        Kind::Video => "An error occurred while loading the video file.",
        _ => "An error occurred while loading the audio file.",
    }
}

/// Tell the page about the codecs, with a warning for each kind of them.
fn message_about(info: &Info, kind: Kind, outside: bool) -> Value {
    let video = kind == Kind::Video;
    let about = |pictures: bool| {
        let tracks = || info.tracks.iter().filter(|track| track.video == pictures);
        let first = tracks().next()?;
        let kind = if pictures { "video" } else { "audio" };
        let types: Vec<_> = tracks()
            .map(|track| format!("{kind}/{}; codecs=\"{}\"", info.container, track.codec))
            .collect();
        let (what, place) = match (video, pictures) {
            (true, true) => ("This video", "video"),
            (true, false) => ("This video's audio", "video"),
            (false, _) => ("This audio file", "audio"),
        };
        let codec = match first.name {
            Some(name) => format!("the {name} codec, which can't be"),
            None => "a codec that can't be".into(),
        };
        let warning = format!("{what} uses {codec} played in the {place} preview.");
        let mut actions = vec![];
        if outside {
            actions.push(["Open File", "outside"]);
        }
        // A video without its sound still plays.
        if pictures == video {
            actions.push(["Open in Text Editor", "text"]);
        }
        Some(json!({"types":types,"warning":warning,"actions":actions}))
    };
    let pictures = video.then(|| about(true)).flatten();
    json!({"pictures":pictures,"sound":about(false)})
}

/// The address of a file, and where it belongs to.
fn address(path: &Path, version: u64) -> Option<(&'static str, String)> {
    let (origin, address) = match remote::is(path) {
        true => far_address(&name_there(path)?)?,
        false => file_address(path)?,
    };
    Some((origin, format!("{address}?version={version}")))
}

fn page(path: &Path, options: Options, version: u64, list: bool) -> Option<String> {
    let (origin, address) = address(path, version)?;
    // WebKit can look for text only in a file that is a page of its own. This
    // page is there until the file comes.
    if cfg!(target_os = "macos") && options.kind == Kind::Pdf {
        return Some("<!DOCTYPE html>".into());
    }
    // The address of a file has no quotes or angle brackets.
    let source = match list && options.kind != Kind::Pdf {
        true => "data:,".to_owned(),
        false => address.replace('&', "&amp;"),
    };
    let when = |on: bool, text: &'static str| if on { text } else { "" };
    let media = if options.kind == Kind::Video {
        // Save As makes copies.
        format!(
            r#"<video src="{source}" controls controlslist="{}nodownload" playsinline{}{}></video>"#,
            when(!options.grows, "nofullscreen "),
            when(options.starts, " autoplay muted"),
            when(options.repeats, " loop"),
        )
    } else {
        format!(r#"<audio src="{source}" controls controlslist="nodownload"></audio>"#)
    };
    let nonce = ring::rand::generate::<[u8; 16]>(&ring::rand::SystemRandom::new()).ok()?;
    let nonce = format!("{:032x}", u128::from_be_bytes(nonce.expose()));
    if options.kind == Kind::Pdf {
        let html = include_str!("pdf.html")
            .replace("NONCE", &nonce)
            .replace("ORIGIN", origin)
            .replace("SOURCE", &source);
        return Some(html);
    }
    let html = include_str!("player.html")
        .replace("NONCE", &nonce)
        .replace("ORIGIN", origin)
        .replace("FAILURE", failure(options.kind))
        .replace("<body>", when_whole(options.whole))
        .replace("MEDIA", &media);
    Some(html)
}

fn when_whole(whole: bool) -> &'static str {
    if whole {
        r#"<body class="whole">"#
    } else {
        "<body>"
    }
}

impl Render for Player {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !std::mem::replace(&mut self.asked, true) {
            // A browser can't start while the window is drawn.
            cx.defer_here(w, Self::load);
        } else if std::mem::take(&mut self.changed) {
            cx.defer_here(w, |player, w, cx| player.watch = Some(player.watch(w, cx)));
        }
        let name = self.path.file_name().unwrap_or_default();
        let root = div()
            .id("player")
            .role(Role::Group)
            .aria_label(name.to_string_lossy().into_owned())
            .size_full()
            .bg(rgb(theme::palette(cx).editor))
            .track_focus(&self.focus)
            .when(self.options.kind == Kind::Pdf, |s| {
                s.key_context("PdfPreview")
            });
        if let Some(text) = &self.trouble {
            let open = cx.listener(|_, _, _, cx| cx.emit(Event::OpenAsText));
            return root.child(message_page(text.clone(), open, cx));
        }
        root.children(self.panel.as_ref().map(Panel::element))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::codecs::Track, *};

    #[test]
    fn copies_have_names_for_every_system() {
        assert_eq!(plain_name(Path::new("a/b c.mp4")), "b c.mp4");
        assert_eq!(plain_name(Path::new("a/1:2?.wav")), "1_2_.wav");
        assert_eq!(plain_name(Path::new("")), "");
    }

    #[test]
    fn a_pdf_file_has_a_mark_at_both_ends() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.pdf");
        for (text, marks) in [
            ("%PDF-1.4\n1 0 obj\n%%EOF\n".to_owned(), (true, true)),
            ("%PDF-1.4\n1 0 obj".to_owned(), (true, false)),
            (format!("{}%PDF-1.4 %%EOF", " ".repeat(1024)), (true, true)),
            (format!("{}%PDF-1.4 %%EOF", " ".repeat(1025)), (false, true)),
            (format!("%PDF-1.4 %%EOF{}", " ".repeat(1020)), (true, false)),
            (String::new(), (false, false)),
        ] {
            std::fs::write(&path, &text).unwrap();
            assert_eq!(Found::read(&path, Kind::Pdf).pdf, marks, "{text}");
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(Found::read(&path, Kind::Pdf).pdf, (false, false));
    }

    #[cfg(any(target_os = "macos", windows))]
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_pdf_page_has_no_scripts() {
        let path = if cfg!(windows) {
            "C:/a/b.pdf"
        } else {
            "/a/b.pdf"
        };
        let options = Options {
            kind: Kind::Pdf,
            ..Default::default()
        };
        let html = page(Path::new(path), options, 3, true).unwrap();
        assert!(html.contains("/a/b.pdf?version=3\"></iframe>"), "{html}");
        assert!(!html.contains("script"));
        for left in ["NONCE", "ORIGIN", "SOURCE"] {
            assert!(!html.contains(left), "{left}");
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn pages_only_get_their_file() {
        let path = if cfg!(windows) {
            r##"C:\a & b\my "clip"#1<x>.mp4"##
        } else {
            r##"/a & b/my "clip"#1<x>.mp4"##
        };
        let options = Options {
            kind: Kind::Video,
            starts: true,
            ..Default::default()
        };
        let html = page(Path::new(path), options, 3, false).unwrap();
        let (origin, _) = file_address(Path::new(path)).unwrap();
        assert!(html.contains(&format!(
            "default-src 'none'; media-src {origin}; script-src 'nonce-"
        )));
        assert!(
            html.contains("/a%20&amp;%20b/my%20%22clip%22%231%3Cx%3E.mp4?version=3\" controls")
        );
        assert!(html.contains(" autoplay muted></video>") && !html.contains(" loop"));
        assert!(html.contains("loading the video file.") && html.contains("<body>"));
        assert!(html.contains(r#"controlslist="nofullscreen nodownload""#));
        let grows = Options {
            grows: true,
            ..options
        };
        let html = page(Path::new(path), grows, 3, false).unwrap();
        assert!(html.contains(r#"controlslist="nodownload""#));
        for left in ["NONCE", "ORIGIN", "MEDIA", "FAILURE"] {
            assert!(!html.contains(left), "{left}");
        }
        let sound = Options {
            kind: Kind::Audio,
            ..Default::default()
        };
        let sound = page(Path::new(path), sound, 1, true).unwrap();
        assert!(sound.contains(r#"<audio src="data:," controls"#));
        assert!(page(Path::new("a.mp3"), options, 1, false).is_none());
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn pages_only_get_their_files_of_another_computer() {
        let path = remote::path("test+box", "/a & b/my \"clip\"#1.mp4").unwrap();
        let options = Options {
            kind: Kind::Video,
            ..Default::default()
        };
        let html = page(&path, options, 3, false).unwrap();
        let name = "vscode-remote%3A%2F%2Ftest%252Bbox%2Fa%2520%2526%2520b%2Fmy%2520%2522clip%2522%25231.mp4";
        assert!(
            html.contains(&format!("{name}?version=3\" controls")),
            "{html}"
        );
        assert!(!opens_outside(&path));
        assert!(far(&["/a.mp4".into()]).is_none());
        let read = far(&[path]).unwrap();
        assert!(read("vscode-remote%3A%2F%2Ftest%252Bbox%2Fb.mp4", 0, 1).is_none());
    }

    #[test]
    fn lists_of_addresses_are_known() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.mp4");
        std::fs::write(&path, "#EXTM3U\nhttps://example.com/a.ts\n").unwrap();
        let found = Found::read(&path, Kind::Video);
        assert!(found.list && found.bytes == Some(33) && found.stamp.is_some());
        std::fs::write(&path, "#EXT").unwrap();
        assert!(!Found::read(&path, Kind::Video).list);
        let gone = Found::read(&folder.path().join("gone"), Kind::Video);
        assert!(gone.bytes.is_none());
    }

    #[test]
    fn warnings_name_the_codec() {
        let track = |video, codec: &str, name| Track {
            video,
            codec: codec.into(),
            name,
        };
        let info = Info {
            container: "webm",
            tracks: vec![track(true, "vp9", Some("VP9")), track(false, "x", None)],
        };
        assert_eq!(
            message_about(&info, Kind::Video, true),
            json!({
                "pictures":{
                    "types":["video/webm; codecs=\"vp9\""],
                    "warning":"This video uses the VP9 codec, which can't be played in the video preview.",
                    "actions":[["Open File","outside"],["Open in Text Editor","text"]],
                },
                "sound":{
                    "types":["audio/webm; codecs=\"x\""],
                    "warning":"This video's audio uses a codec that can't be played in the video preview.",
                    "actions":[["Open File","outside"]],
                },
            })
        );
        let sound = message_about(&info, Kind::Audio, false);
        assert!(sound["pictures"].is_null());
        assert_eq!(
            sound["sound"]["actions"],
            json!([["Open in Text Editor", "text"]])
        );
        assert_eq!(
            sound["sound"]["warning"],
            "This audio file uses a codec that can't be played in the audio preview."
        );
        assert!(opens_outside(Path::new("a.MKV")) && !opens_outside(Path::new("a.exe")));
    }
}
