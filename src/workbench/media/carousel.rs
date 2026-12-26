//! The pictures of a folder, one at a time, with small ones in a row below.
use super::{
    Kind, decode,
    player::{self, Options, Player},
    viewer::{self, Source, Viewer},
};
use crate::{
    disk, remote, theme,
    workbench::{
        icons,
        view::{icon, roles::Spoken as _, tool_button},
    },
    workspace::tree::plain_key,
};
use gpui::{
    Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Render, RenderImage, Role, ScrollEvent,
    Stateful, StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, img,
    prelude::*, px, relative, rgb, rgba,
};
use image::Frame;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    io,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

pub const OPEN: &str = "workbench.action.openImagesInCarousel";
pub const TITLE: &str = "Images Preview";
const PICTURES: [&str; 9] = [
    "png", "jpg", "jpeg", "jpe", "gif", "webp", "svg", "bmp", "ico",
];
const VIDEOS: [&str; 3] = ["mp4", "webm", "mov"];
/// The side of a small picture, and from one to the next.
const SMALL: f32 = 48.;
const STEP: f32 = SMALL + 6.;
/// Only so many small pictures out of sight stay ready on each side.
const SPARE: usize = 200;
/// How many small pictures are read at once.
const AT_ONCE: usize = 2;

pub fn takes(path: &Path) -> bool {
    super::has_extension(path, &PICTURES) || is_video(path)
}

fn is_video(path: &Path) -> bool {
    super::has_extension(path, &VIDEOS)
}

fn is_folder(path: &Path) -> bool {
    disk::metadata(path).is_ok_and(|meta| meta.folder)
}

fn in_folder(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = vec![];
    for item in disk::items_now(folder)? {
        // The rows of another computer tell what links lead to.
        let is_file = || match remote::is(folder) {
            true => !item.folder,
            false => item.path.is_file(),
        };
        if takes(&item.path) && is_file() {
            found.push(item.path);
        }
    }
    let key = |path: &PathBuf| plain_key(&path.file_name().unwrap_or_default().to_string_lossy());
    found.sort_by_cached_key(key);
    Ok(found)
}

/// The pictures to show for the chosen files and folders, and the first of
/// them. One picture brings all others of its folder along.
pub fn gather(chosen: &[PathBuf]) -> io::Result<(Vec<PathBuf>, usize)> {
    if let [path] = chosen
        && takes(path)
        && !is_folder(path)
        && let Some(folder) = path.parent()
    {
        let files = in_folder(folder)?;
        let start = files.iter().position(|file| file == path);
        return Ok((files, start.unwrap_or(0)));
    }
    let mut seen = HashSet::new();
    let (mut files, mut first) = (vec![], None);
    for path in chosen {
        let folder = is_folder(path);
        let more = if folder {
            in_folder(path)?
        } else if takes(path) {
            vec![path.clone()]
        } else {
            vec![]
        };
        for path in more {
            if seen.insert(path.clone()) {
                if !folder && first.is_none() {
                    first = Some(files.len());
                }
                files.push(path);
            }
        }
    }
    Ok((files, first.unwrap_or(0)))
}

pub enum Event {
    /// Save a copy of the picture.
    Save(PathBuf),
    /// Open it in the text editor.
    AsText(PathBuf),
    /// Something else that the page of a video tells.
    Played(player::Event),
}

enum Small {
    Loading,
    Ready(Arc<RenderImage>),
    Broken,
}

pub struct Carousel {
    files: Vec<PathBuf>,
    current: usize,
    viewer: Entity<Viewer>,
    /// There while a video is shown. The keys stay with the pictures until
    /// someone clicks the video.
    player: Option<(Entity<Player>, Subscription)>,
    small: HashMap<usize, Small>,
    /// How many small pictures are being read.
    loading: usize,
    /// How far the row is scrolled.
    offset: f32,
    row: Rc<Cell<Bounds<Pixels>>>,
    /// Bring the small picture of the current one into sight.
    follow: bool,
    _follow: Subscription,
}

impl EventEmitter<Event> for Carousel {}

impl Focusable for Carousel {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.viewer.focus_handle(cx)
    }
}

impl Carousel {
    pub fn new(files: Vec<PathBuf>, current: usize, cx: &mut Context<Self>) -> Self {
        cx.on_release(|carousel, cx| {
            for small in carousel.small.drain() {
                if let (_, Small::Ready(image)) = small {
                    cx.drop_image(image, None);
                }
            }
        })
        .detach();
        let viewer = cx.new(Viewer::empty);
        let follow = cx.subscribe(&viewer, |carousel, _, event, cx| {
            if matches!(event, viewer::Event::OpenAsText) {
                cx.emit(Event::AsText(carousel.file().to_owned()));
            }
        });
        let mut carousel = Self {
            files,
            current,
            viewer,
            player: None,
            small: HashMap::new(),
            loading: 0,
            offset: 0.,
            row: Default::default(),
            follow: true,
            _follow: follow,
        };
        carousel.load(cx);
        carousel
    }

    /// Show the current file.
    fn load(&mut self, cx: &mut Context<Self>) {
        let path = self.file().to_owned();
        if !is_video(&path) {
            self.player = None;
            let source = Source::File(path);
            (self.viewer).update(cx, |viewer, cx| viewer.go_to(source, cx));
            return;
        }
        if let Some((player, _)) = &self.player {
            return player.update(cx, |player, cx| player.go_to(path, cx));
        }
        self.viewer.update(cx, |viewer, _| viewer.clear());
        let near = self.current.saturating_sub(SPARE)..self.files.len();
        let near = self.files[near].iter().take(2 * SPARE);
        let videos = near.filter(|path| is_video(path)).cloned().collect();
        let options = Options {
            kind: Kind::Video,
            whole: true,
            ..Default::default()
        };
        let player = cx.new(|cx| Player::new(path, options, cx).with_files(videos));
        let follow = cx.subscribe(&player, |carousel, _, event, cx| {
            cx.emit(match event {
                player::Event::OpenAsText => Event::AsText(carousel.file().to_owned()),
                event => Event::Played(event.clone()),
            });
        });
        self.player = Some((player, follow));
    }

    /// The view of the picture, unless there is a video.
    pub fn viewer(&self) -> Option<&Entity<Viewer>> {
        self.player.is_none().then_some(&self.viewer)
    }

    /// The part that shows a picture. It stays when another one is shown.
    pub fn stage(&self) -> &Entity<Viewer> {
        &self.viewer
    }

    pub fn player(&self) -> Option<&Entity<Player>> {
        self.player.as_ref().map(|(player, _)| player)
    }

    pub fn has_focus(&self, w: &Window, cx: &gpui::App) -> bool {
        let video = self.player().map(|player| player.focus_handle(cx));
        self.focus_handle(cx).is_focused(w) || video.is_some_and(|focus| focus.is_focused(w))
    }

    pub fn file(&self) -> &Path {
        &self.files[self.current]
    }

    #[cfg(feature = "smoke")]
    pub fn place(&self) -> (usize, usize) {
        (self.current, self.files.len())
    }

    /// How many small pictures are ready, and how many can't be shown.
    #[cfg(feature = "smoke")]
    pub fn small(&self) -> [usize; 2] {
        let count = |wanted: fn(&Small) -> bool| self.small.values().filter(|s| wanted(s)).count();
        [
            count(|small| matches!(small, Small::Ready(_))),
            count(|small| matches!(small, Small::Broken)),
        ]
    }

    #[cfg(feature = "smoke")]
    pub fn has_small(&self, index: usize) -> bool {
        matches!(self.small.get(&index), Some(Small::Ready(_)))
    }

    /// Where a small picture is on the screen.
    #[cfg(feature = "smoke")]
    pub fn small_at(&self, index: usize) -> gpui::Point<Pixels> {
        let row = self.row.get();
        let left = index as f32 * STEP - self.offset + SMALL / 2.;
        gpui::point(row.left() + px(left), row.center().y)
    }

    fn show(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus_handle(cx), cx);
        if index >= self.files.len() || index == self.current {
            return;
        }
        self.current = index;
        self.follow = true;
        self.load(cx);
        cx.notify();
    }

    fn step(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        let index = if forward {
            self.current + 1
        } else {
            self.current.saturating_sub(1)
        };
        self.show(index, w, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        let forward = match event.keystroke.key.as_str() {
            "left" => false,
            "right" => true,
            _ => return,
        };
        if held.control || held.alt || held.platform {
            return;
        }
        self.step(forward, w, cx);
        cx.stop_propagation();
    }

    fn width(&self) -> f32 {
        self.files.len() as f32 * STEP - (STEP - SMALL)
    }

    fn scroll(&mut self, event: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        let by = f32::from(event.delta.pixel_delta(w.line_height()).x);
        let last = (self.width() - f32::from(self.row.get().size.width)).max(0.);
        let offset = (self.offset - by).clamp(0., last);
        if offset != self.offset {
            self.offset = offset;
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// The small pictures in sight, after the row went where it should be.
    fn in_sight(&mut self) -> Range<usize> {
        let room = f32::from(self.row.get().size.width);
        if room <= 0. {
            return 0..0;
        }
        if std::mem::take(&mut self.follow) {
            self.offset = nearest(self.offset, self.current, room);
        }
        self.offset = self.offset.min(self.width() - room).max(0.);
        let first = (self.offset / STEP) as usize;
        let last = ((self.offset + room) / STEP).ceil() as usize;
        first..last.min(self.files.len())
    }

    /// Read small pictures that came into sight, and forget those far away.
    fn fill(&mut self, seen: &Range<usize>, cx: &mut Context<Self>) {
        let near = seen.start.saturating_sub(SPARE)..seen.end + SPARE;
        self.small.retain(|index, small| {
            let keep = near.contains(index);
            if !keep && let Small::Ready(image) = small {
                cx.drop_image(image.clone(), None);
            }
            keep
        });
        for index in seen.clone() {
            if self.loading >= AT_ONCE {
                break;
            }
            if self.small.contains_key(&index) || is_video(&self.files[index]) {
                continue;
            }
            self.small.insert(index, Small::Loading);
            self.loading += 1;
            let source = Source::File(self.files[index].clone());
            let read = decode::aside(cx.background_executor(), move || {
                source.read()?.picture?.square(SMALL as u32 * 2)
            });
            cx.spawn(async move |this, cx| {
                let result = read.await;
                let _ = this.update(cx, |carousel, cx| {
                    carousel.loading -= 1;
                    if let Some(small) = carousel.small.get_mut(&index) {
                        *small = match result {
                            Ok(image) => {
                                Small::Ready(Arc::new(RenderImage::new([Frame::new(image)])))
                            }
                            Err(_) => Small::Broken,
                        };
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

/// Scroll as little as needed to see the whole small picture.
fn nearest(offset: f32, index: usize, room: f32) -> f32 {
    let left = index as f32 * STEP;
    offset.min(left).max(left + SMALL - room)
}

impl Carousel {
    /// A round button above the picture that only shows while the mouse is near.
    fn arrow(&self, forward: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let color = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
        let back = color("toolbar.hoverBackground", 0x5a5d5e50, 0xb8b8b850);
        let press = color("toolbar.activeBackground", 0x63666750, 0xa6a6a650);
        let (id, title, glyph) = if forward {
            ("next-picture", "Next Image", '\u{eab6}')
        } else {
            ("previous-picture", "Previous Image", '\u{eab5}')
        };
        let ends = if forward {
            self.current + 1 == self.files.len()
        } else {
            self.current == 0
        };
        let button = div()
            .id(id)
            .named(Role::Button, title)
            .absolute()
            .top(relative(0.5))
            .mt(px(-16.))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(back)
            .opacity(0.)
            .occlude()
            .child(icon(icons::drawn(glyph), 16., theme::palette(cx).text));
        let button = if forward {
            button.right(px(8.))
        } else {
            button.left(px(8.))
        };
        // Nothing tells that the mouse is above a video.
        let always = self.player.is_some();
        if ends {
            return button
                .when(always, |s| s.opacity(0.3))
                .group_hover("carousel", |s| s.opacity(0.3));
        }
        button
            .cursor_pointer()
            .when(always, |s| s.opacity(0.8))
            .group_hover("carousel", |s| s.opacity(0.8))
            .hover(|s| s.opacity(1.).bg(press))
            .on_click(cx.listener(move |carousel, _, w, cx| carousel.step(forward, w, cx)))
    }

    fn small_picture(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let ring = rgb(colors.accent);
        let active = index == self.current;
        let name = self.files[index].file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let frame = div()
            .id(("small-picture", index))
            .named(Role::ListBoxOption, name)
            .aria_position_in_set(index)
            .aria_selected(active)
            .absolute()
            .left(px(index as f32 * STEP - self.offset))
            .size(px(SMALL))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_2()
            .border_color(gpui::transparent_black())
            .overflow_hidden()
            .cursor_pointer()
            .opacity(0.6)
            .hover(|s| s.opacity(1.).border_color(ring))
            .when(active, |s| s.opacity(1.).border_color(ring))
            .on_click(cx.listener(move |carousel, _, w, cx| carousel.show(index, w, cx)));
        match self.small.get(&index) {
            Some(Small::Ready(image)) => {
                frame.child(img(image.clone()).size_full().rounded(px(2.)))
            }
            Some(Small::Broken) => frame.child(icon(icons::WARNING, 20., colors.dim)),
            None if is_video(&self.files[index]) => {
                frame.child(icon(icons::drawn('\u{eb2c}'), 20., colors.dim))
            }
            _ => frame,
        }
    }

    fn row(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let seen = self.in_sight();
        self.fill(&seen, cx);
        let (row, this) = (self.row.clone(), cx.weak_entity());
        let measure = canvas(
            move |bounds, _, cx| {
                if row.replace(bounds).size.width != bounds.size.width {
                    // The pictures in sight were chosen for another width.
                    cx.defer(move |cx| {
                        let _ = this.update(cx, |carousel, cx| {
                            carousel.follow = true;
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| {},
        );
        div()
            .id("small-pictures")
            .named(Role::ListBox, "Images")
            .aria_size_of_set(self.files.len())
            .relative()
            .mt(px(4.))
            .w(px(self.width()))
            .max_w_full()
            .h(px(SMALL))
            .overflow_hidden()
            .on_scroll(cx.listener(Self::scroll))
            .child(measure.absolute().size_full())
            .children(seen.map(|index| self.small_picture(index, cx)))
    }
}

impl Render for Carousel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        let count = format!("{} / {}", self.current + 1, self.files.len());
        let save = tool_button("save-picture", "Download", cx)
            .child(icon(icons::drawn('\u{eac2}'), 16., colors.text))
            .on_click(cx.listener(|carousel, _, _, cx| {
                cx.emit(Event::Save(carousel.file().to_owned()));
            }));
        let counter = div().text_size(px(12.)).text_color(rgb(colors.dim));
        let row = self.row(cx);
        div()
            .group("carousel")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .overflow_hidden()
            .bg(rgb(colors.editor))
            .capture_key_down(cx.listener(Self::key))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(match self.player() {
                        // The arrows are beside a video, as they can't be
                        // above it.
                        Some(player) => (div().size_full().px(px(48.)))
                            .track_focus(&self.focus_handle(cx))
                            .child(player.clone())
                            .into_any_element(),
                        None => self.viewer.clone().into_any_element(),
                    })
                    .child(self.arrow(false, cx))
                    .child(self.arrow(true, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(2.))
                    .pt(px(4.))
                    .pb(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(counter.opacity(0.7).child(gpui::text!(count)))
                            .child(save),
                    )
                    .child(row),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn videos_are_among_the_pictures() {
        for name in ["a.mp4", "a.WebM", "a.mov"] {
            assert!(
                takes(Path::new(name)) && is_video(Path::new(name)),
                "{name}"
            );
        }
        assert!(!is_video(Path::new("a.png")) && !takes(Path::new("a.mp3")));
    }

    #[test]
    fn a_picture_brings_its_folder_along() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        fs::create_dir(path("more")).unwrap();
        fs::create_dir(path("folder.png")).unwrap();
        for name in ["b.png", "a10.JPG", "a2.svg", "notes.txt", "more/c.gif"] {
            fs::write(path(name), "").unwrap();
        }
        let here = ["a10.JPG", "a2.svg", "b.png"].map(path).to_vec();
        assert_eq!(gather(&[path("a2.svg")]).unwrap(), (here.clone(), 1));
        assert_eq!(gather(&[folder.path().into()]).unwrap(), (here.clone(), 0));

        // Each picture is there once, and a chosen file comes first.
        let chosen = [path("more"), path("b.png"), path("notes.txt")];
        let files = vec![path("more/c.gif"), path("b.png")];
        assert_eq!(gather(&chosen).unwrap(), (files, 1));
        let chosen = [folder.path().to_owned(), path("b.png")];
        assert_eq!(gather(&chosen).unwrap(), (here, 0));
        assert_eq!(gather(&[path("notes.txt")]).unwrap(), (vec![], 0));
        assert!(
            gather(&[path("gone.png")])
                .unwrap()
                .0
                .contains(&path("b.png"))
        );
        assert!(in_folder(&path("gone")).is_err());
    }

    #[test]
    fn the_row_scrolls_as_little_as_needed() {
        assert_eq!(nearest(0., 1, 300.), 0.);
        assert_eq!(nearest(0., 9, 300.), 9. * STEP + SMALL - 300.);
        assert_eq!(nearest(500., 2, 300.), 2. * STEP);
    }
}
