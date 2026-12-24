//! Sound and videos. A web page plays them, which gets nothing but the file.
use super::{
    codecs::{self, Info},
    has_extension,
    viewer::message_page,
};
use crate::{
    document::Stamp,
    theme,
    webview::{Panel, file_address},
};
use gpui::{
    App, AppContext as _, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Task, Window, div, rgb,
};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Copy)]
pub enum Event {
    OpenAsText,
    /// Open the file with the program that the system has for it.
    OpenOutside,
    /// Show the video large, or in its tab again.
    Large,
    /// Someone clicked or typed in the page.
    Active,
    /// The page got the focus.
    Used,
}

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub video: bool,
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

pub fn opens_outside(path: &Path) -> bool {
    has_extension(path, &KNOWN)
}

/// What is known of a file before a page plays it.
struct Found {
    stamp: Option<Stamp>,
    bytes: Option<u64>,
    /// A list of other addresses is no sound or video.
    list: bool,
}

impl Found {
    fn read(path: &Path) -> Self {
        let mut start = [0; 7];
        let list = File::open(path).and_then(|mut file| file.read_exact(&mut start));
        Self {
            stamp: Stamp::read(path),
            bytes: std::fs::metadata(path).ok().map(|meta| meta.len()),
            list: list.is_ok() && start == *b"#EXTM3U",
        }
    }
}

pub struct Player {
    path: PathBuf,
    /// The files that the page may read.
    files: Vec<PathBuf>,
    options: Options,
    panel: Option<Panel>,
    /// Why there is no page.
    trouble: Option<SharedString>,
    /// Nothing plays or is read before someone looks at the tab.
    asked: bool,
    bytes: Option<u64>,
    stamp: Option<Stamp>,
    version: u64,
    /// The page has the focus as soon as it is there.
    focus: FocusHandle,
    load: Option<Task<()>>,
    watch: Option<Task<()>>,
    _follow: Vec<Subscription>,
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
            trouble: None,
            asked: false,
            bytes: None,
            stamp: None,
            version: 0,
            focus: cx.focus_handle(),
            load: None,
            watch: None,
            _follow: vec![],
        }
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
    pub fn panel(&self) -> Option<&Panel> {
        self.panel.as_ref()
    }

    /// Let the same page play all of these, one after the other.
    pub fn with_files(mut self, files: Vec<PathBuf>) -> Self {
        self.files = files;
        self
    }

    pub fn go_to(&mut self, path: PathBuf, video: bool, cx: &mut Context<Self>) {
        if self.trouble.is_some() || !self.files.contains(&path) {
            self.files = vec![path.clone()];
            self.panel = None;
        }
        (self.path, self.options.video) = (path, video);
        (self.trouble, self.asked) = (None, false);
        (self.load, self.watch) = (None, None);
        cx.notify();
    }

    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let look = cx.background_spawn(async move { Found::read(&path) });
        self.load = Some(cx.spawn_in(w, async move |this, cx| {
            let found = look.await;
            let _ = this.update_in(cx, |player, w, cx| {
                player.load = None;
                player.show(found, w, cx);
                cx.notify();
            });
        }));
        if self.watch.is_none() {
            self.watch = Some(self.watch(w, cx));
        }
    }

    /// Read the file again after another program changed it.
    fn watch(&self, w: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let path = self.path.clone();
        cx.spawn_in(w, async move |this, cx| {
            let mut before = None;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let path = path.clone();
                let now = cx.background_spawn(async move { Stamp::read(&path) }).await;
                // A program that is still writing would stop the page again
                // and again.
                let still = now.is_some() && now == before;
                before = now;
                let update = this.update_in(cx, |player, w, cx| {
                    if still && now != player.stamp && player.load.is_none() {
                        player.load(w, cx);
                    }
                });
                if update.is_err() {
                    break;
                }
            }
        })
    }

    fn show(&mut self, found: Found, w: &mut Window, cx: &mut Context<Self>) {
        (self.stamp, self.bytes) = (found.stamp, found.bytes);
        self.version += 1;
        let page = page(&self.path, self.options, self.version, found.list);
        let shown = match (page, &mut self.panel) {
            (Some(html), Some(panel)) => panel.set_html(&html),
            (Some(html), None) => self.open(&html, w, cx),
            (None, _) => Err(anyhow::anyhow!(FAILED[usize::from(self.options.video)])),
        };
        if let Err(error) = shown {
            self.trouble = Some(error.to_string().into());
            self.panel = None;
        }
    }

    fn open(&mut self, html: &str, w: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let (send, messages) = async_channel::unbounded();
        let files = self.files.clone();
        let panel = Panel::new(w, cx, html, true, files, move |message| {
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
        let waits = self.focus.is_focused(w);
        self.panel = Some(panel);
        let focus = self.focus_handle(cx);
        // A click in the page does not reach the window.
        self._follow = vec![cx.on_focus(&focus, w, |_, _, cx| cx.emit(Event::Used))];
        if waits {
            w.focus(&focus, cx);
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
                let look = async move { codecs::read(File::open(path).ok()?) };
                let look = cx.background_spawn(look);
                cx.spawn(async move |this, cx| {
                    let Some(info) = look.await else {
                        return;
                    };
                    let _ = this.update(cx, |player, _| {
                        let outside = opens_outside(&player.path);
                        let message = message_about(&info, player.options.video, outside);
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

const FAILED: [&str; 2] = [
    "An error occurred while loading the audio file.",
    "An error occurred while loading the video file.",
];

/// Tell the page about the codecs, with a warning for each kind of them.
fn message_about(info: &Info, video: bool, outside: bool) -> Value {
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

fn page(path: &Path, options: Options, version: u64, list: bool) -> Option<String> {
    let (origin, address) = file_address(path)?;
    // The address of a file has no quotes or angle brackets.
    let source = match list {
        true => "data:,".to_owned(),
        false => format!("{address}?version={version}").replace('&', "&amp;"),
    };
    let when = |on: bool, text: &'static str| if on { text } else { "" };
    let media = if options.video {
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
    let html = include_str!("player.html")
        .replace("NONCE", &nonce)
        .replace("ORIGIN", origin)
        .replace("FAILURE", FAILED[usize::from(options.video)])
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
            cx.defer_in(w, Self::load);
        }
        let root = div()
            .size_full()
            .bg(rgb(theme::palette(cx).editor))
            .track_focus(&self.focus);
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
    fn pages_only_get_their_file() {
        let path = if cfg!(windows) {
            r##"C:\a & b\my "clip"#1<x>.mp4"##
        } else {
            r##"/a & b/my "clip"#1<x>.mp4"##
        };
        let options = Options {
            video: true,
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
        let sound = page(Path::new(path), Options::default(), 1, true).unwrap();
        assert!(sound.contains(r#"<audio src="data:," controls"#));
        assert!(page(Path::new("a.mp3"), options, 1, false).is_none());
    }

    #[test]
    fn lists_of_addresses_are_known() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.mp4");
        std::fs::write(&path, "#EXTM3U\nhttps://example.com/a.ts\n").unwrap();
        let found = Found::read(&path);
        assert!(found.list && found.bytes == Some(33) && found.stamp.is_some());
        std::fs::write(&path, "#EXT").unwrap();
        assert!(!Found::read(&path).list);
        assert!(Found::read(&folder.path().join("gone")).bytes.is_none());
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
            message_about(&info, true, true),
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
        let sound = message_about(&info, false, false);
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
