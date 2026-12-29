//! A view of one picture. It zooms, scrolls, follows the file and copies.
//! Editors of pictures use it, and so does everything that shows two or more.
use super::{
    decode::{self, Content, Drawing, Levels, MAX_FILE, Picture, Trouble},
    is_image,
    tiles::Tiles,
    zoom::{Room, Scale, View},
};
use crate::{
    disk,
    document::Stamp,
    theme,
    workbench::{
        clipboard,
        locale::{NativeMenu, say},
        view::roles::{Spoken as _, said, words},
    },
};
use gpui::{
    App, Bounds, ClickEvent, ClipboardItem, ContentMask, Context, Div, EventEmitter, FocusHandle,
    Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, Role, ScrollEvent, SharedString, Size,
    Styled, Task, Window, canvas, div, point, prelude::*, px, rgb, rgba, size,
};
use gpui_kit::{
    base::{Scrollbar, ScrollbarHandle},
    component::input::Copy,
};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// The time for one picture while others are asked for.
const PAUSE: Duration = Duration::from_millis(300);
/// The space around a whole picture.
const MARGIN: f32 = 10.;
/// How far an arrow key scrolls.
const LINE: f32 = 40.;
const BAR: f32 = 10.;
/// From here on, pixels have sharp edges.
const SHARP: f32 = 3.;

pub enum Event {
    OpenAsText,
    /// It got the focus.
    Used,
}

/// Where a picture comes from.
#[derive(Clone)]
pub enum Source {
    /// A file, which can change.
    File(PathBuf),
    /// The contents of another version of a file, with its name.
    Kept(PathBuf, Arc<[u8]>),
}

impl Source {
    fn path(&self) -> &Path {
        match self {
            Self::File(path) | Self::Kept(path, _) => path,
        }
    }

    /// This fails only if there is nothing to read.
    pub(super) fn read(&self) -> Result<Found, Trouble> {
        let missing = |_| Trouble::Broken;
        let contents = match self {
            Self::File(path) => {
                let bytes = disk::metadata(path).map_err(missing)?.len;
                if bytes > MAX_FILE {
                    let picture = Err(Trouble::Large(None));
                    let bytes = Some(bytes);
                    return Ok(Found { picture, bytes });
                }
                disk::read(path, MAX_FILE).map_err(missing)?.into()
            }
            Self::Kept(_, contents) if decode::is_pointer(contents) => {
                let picture = Err(Trouble::Stored);
                return Ok(Found {
                    picture,
                    bytes: None,
                });
            }
            Self::Kept(_, contents) => contents.clone(),
        };
        Ok(Found {
            bytes: Some(contents.len() as u64),
            picture: Picture::read(&self.path().to_string_lossy(), contents),
        })
    }
}

/// What the element, the scroll bars and the view all need.
#[derive(Clone, Copy, Default)]
struct Held {
    view: View,
    room: Option<Room>,
    bounds: Bounds<Pixels>,
}

#[derive(Clone, Default)]
pub struct Hold(Rc<Cell<Held>>);

impl Hold {
    pub fn view(&self) -> View {
        self.0.get().view
    }

    fn change(&self, change: impl FnOnce(&mut Held)) {
        let mut held = self.0.get();
        change(&mut held);
        self.0.set(held);
    }
}

impl ScrollbarHandle for Hold {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.get().bounds
    }

    fn offset(&self) -> Point<Pixels> {
        let View { x, y, .. } = self.0.get().view;
        point(px(-x), px(-y))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.change(|held| {
            held.view.x = -f32::from(offset.x);
            held.view.y = -f32::from(offset.y);
            if let Some(room) = &held.room {
                held.view = room.within(held.view);
            }
        });
    }

    fn content_size(&self) -> Size<Pixels> {
        let held = self.0.get();
        let reach = (held.room).map_or([0.; 2], |room| room.reach(held.view.scale));
        held.bounds.size + size(px(reach[0]), px(reach[1]))
    }
}

pub struct Viewer {
    pub focus: FocusHandle,
    source: Source,
    /// The source is another one than that of the picture.
    fresh: bool,
    pub hold: Hold,
    picture: Option<Arc<Picture>>,
    /// What is on the screen: the picture, a frame of it, or a drawing.
    levels: Option<Arc<Levels>>,
    trouble: Option<Trouble>,
    /// The size of the file.
    bytes: Option<u64>,
    stamp: Option<Stamp>,
    tiles: Rc<RefCell<Tiles>>,
    /// The focus was here in the last frame.
    active: bool,
    /// A press that zooms when it ends.
    pressed: bool,
    /// Tells a moving picture that its frame was seen.
    seen: Option<async_channel::Sender<()>>,
    load: Option<Task<()>>,
    started: Instant,
    /// Reads the source after the picture that is being read.
    next: Option<Task<()>>,
    play: Option<Task<()>>,
    draw: Option<Task<()>>,
    /// How finely the drawing that is being made is.
    drawing: f32,
    _watch: Task<()>,
}

impl EventEmitter<Event> for Viewer {}

impl Focusable for Viewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The picture, or why there is none, and the size of its file.
pub(super) struct Found {
    pub picture: Result<Picture, Trouble>,
    bytes: Option<u64>,
}

impl Viewer {
    pub fn open(source: Source, view: View, cx: &mut Context<Self>) -> Self {
        let mut viewer = Self::new(source, view, cx);
        viewer.load(cx);
        viewer
    }

    /// Without a picture until it goes to one.
    pub fn empty(cx: &mut Context<Self>) -> Self {
        Self::new(Source::File(PathBuf::new()), View::default(), cx)
    }

    fn new(source: Source, view: View, cx: &mut Context<Self>) -> Self {
        cx.on_release(|viewer, cx| {
            for image in viewer.tiles.borrow_mut().take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        let hold = Hold::default();
        hold.change(|held| held.view = view);
        let watch = match source {
            Source::File(_) => watch(cx),
            Source::Kept(..) => Task::ready(()),
        };
        Self {
            focus: cx.focus_handle(),
            source,
            fresh: false,
            hold,
            picture: None,
            levels: None,
            trouble: None,
            bytes: None,
            stamp: None,
            tiles: Default::default(),
            active: false,
            pressed: false,
            seen: None,
            load: None,
            started: Instant::now(),
            next: None,
            play: None,
            draw: None,
            drawing: 0.,
            _watch: watch,
        }
    }

    pub fn clear(&mut self) {
        self.source = Source::File(PathBuf::new());
        (self.load, self.next, self.fresh) = (None, None, false);
        self.fail(Trouble::Broken);
        (self.trouble, self.stamp) = (None, None);
    }

    pub fn moved(&mut self, path: PathBuf) {
        self.source = Source::File(path);
    }

    /// Show another version of the picture at the same place.
    pub fn replace(&mut self, source: Source, cx: &mut Context<Self>) {
        self.source = source;
        self.load(cx);
    }

    /// Show another picture, whole. The one before stays until it is read.
    pub fn go_to(&mut self, source: Source, cx: &mut Context<Self>) {
        self.fresh = true;
        self.source = source;
        // While a key is held, only few of the pictures are read.
        let left = PAUSE.saturating_sub(self.started.elapsed());
        if self.load.is_none() || left.is_zero() {
            return self.load(cx);
        }
        self.next = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |viewer, cx| viewer.load(cx));
        }));
    }

    /// Whether the picture that was asked for last is not there yet.
    #[cfg(feature = "smoke")]
    pub fn waits(&self) -> bool {
        self.fresh
    }

    pub fn scale(&self) -> Scale {
        self.hold.view().scale
    }

    /// The width and height at 100%.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.picture.as_ref().map(|picture| picture.size)
    }

    pub fn bytes(&self) -> Option<u64> {
        self.bytes
    }

    #[cfg(feature = "smoke")]
    pub fn trouble(&self) -> Option<Trouble> {
        self.trouble
    }

    /// Where the picture is on the screen.
    #[cfg(feature = "smoke")]
    pub fn place(&self) -> Option<Bounds<Pixels>> {
        let held = self.hold.0.get();
        Some(place(&held.room?, held.view, held.bounds))
    }

    /// The part of the screen that it has.
    #[cfg(feature = "smoke")]
    pub fn room(&self) -> Bounds<Pixels> {
        self.hold.0.get().bounds
    }

    #[cfg(feature = "smoke")]
    pub fn shown(&self) -> Option<&Arc<Levels>> {
        self.levels.as_ref()
    }

    /// Somebody has heard that the file changed.
    /// The file that it follows. Other versions stay as they are.
    pub fn file(&self) -> Option<&Path> {
        match &self.source {
            Source::File(path) => Some(path),
            Source::Kept(..) => None,
        }
    }

    pub fn read_again(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    /// Read the file. What was seen stays until that is done, or if the file is
    /// gone.
    fn load(&mut self, cx: &mut Context<Self>) {
        (self.next, self.started) = (None, Instant::now());
        self.stamp = match &self.source {
            Source::File(path) => Stamp::read(path),
            Source::Kept(..) => None,
        };
        let source = self.source.clone();
        let read = decode::aside(cx.background_executor(), move || source.read());
        self.load = Some(cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |viewer, cx| viewer.loaded(result, cx));
        }));
    }

    fn loaded(&mut self, result: Result<Found, Trouble>, cx: &mut Context<Self>) {
        self.load = None;
        cx.notify();
        let fresh = self.fresh;
        self.fresh = self.next.is_some();
        if fresh {
            self.hold.change(|held| held.view = View::default());
        }
        let found = match result {
            // Reading a drawing that takes too long says so, too.
            Err(trouble) if fresh || self.picture.is_none() || trouble == Trouble::Slow => {
                return self.fail(trouble);
            }
            Err(_) => return,
            Ok(found) => found,
        };
        self.bytes = found.bytes;
        let picture = match found.picture {
            Ok(picture) => Arc::new(picture),
            Err(trouble) => return self.fail(trouble),
        };
        (self.play, self.draw, self.seen) = (None, None, None);
        self.drawing = 0.;
        self.trouble = None;
        self.picture = Some(picture.clone());
        match &picture.content {
            Content::Pixels(levels) => self.levels = Some(levels.clone()),
            Content::Moving(levels) => {
                self.levels = Some(levels.clone());
                self.play(&picture, cx);
            }
            Content::Drawing(_) => {
                let times = match self.scale() {
                    Scale::Times(times) => times,
                    Scale::Fit => 1.,
                };
                self.levels = None;
                self.sharpen(Drawing::density(picture.size, times), cx);
            }
        }
    }

    /// Say why there is no picture.
    fn fail(&mut self, trouble: Trouble) {
        self.trouble = Some(trouble);
        (self.play, self.draw, self.seen) = (None, None, None);
        (self.picture, self.levels) = (None, None);
        self.hold.change(|held| held.view = View::default());
    }

    /// Show one frame after the other. It waits while nobody looks.
    fn play(&mut self, picture: &Picture, cx: &mut Context<Self>) {
        let Some(format) = picture.format else {
            return;
        };
        let frames = decode::play(picture.bytes.clone(), format);
        let (seen, look) = async_channel::bounded(1);
        self.seen = Some(seen);
        self.play = Some(cx.spawn(async move |this, cx| {
            while let Ok((levels, pause)) = frames.recv().await {
                let start = Instant::now();
                let show = this.update(cx, |viewer, cx| {
                    viewer.levels = Some(levels);
                    cx.notify();
                });
                if show.is_err() || look.recv().await.is_err() {
                    break;
                }
                let rest = pause.saturating_sub(start.elapsed());
                cx.background_executor().timer(rest).await;
                let _ = look.try_recv();
            }
        }));
    }

    /// Draw a drawing again, so that it is sharp when it is larger.
    fn sharpen(&mut self, density: f32, cx: &mut Context<Self>) {
        let Some(picture) = &self.picture else { return };
        let Content::Drawing(drawing) = &picture.content else {
            return;
        };
        if density <= self.drawing * 1.01 {
            return;
        }
        self.drawing = density;
        let (drawing, size) = (drawing.clone(), picture.size);
        let draw = decode::aside(cx.background_executor(), move || {
            drawing.draw(size, density)
        });
        self.draw = Some(cx.spawn(async move |this, cx| {
            let result = draw.await;
            let _ = this.update(cx, |viewer, cx| {
                match result {
                    Ok(levels) => viewer.levels = Some(Arc::new(levels)),
                    Err(trouble) if viewer.levels.is_none() => viewer.fail(trouble),
                    Err(_) => {}
                }
                cx.notify();
            });
        }));
    }

    fn change(&mut self, change: impl FnOnce(&Room, View) -> View, cx: &mut Context<Self>) {
        self.hold.change(|held| {
            if let Some(room) = &held.room {
                held.view = change(room, held.view);
            }
        });
        cx.notify();
    }

    /// Go to the next larger or smaller size.
    pub fn step(&mut self, larger: bool, cx: &mut Context<Self>) {
        self.change(|room, view| room.step(view, larger), cx);
    }

    pub fn choose(&mut self, scale: Scale, cx: &mut Context<Self>) {
        self.change(|room, view| room.zoom(view, scale), cx);
    }

    /// Copy the picture as a PNG file, the way it looks now.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(picture) = self.picture.clone() else {
            return;
        };
        let levels = self.levels.clone();
        let png = decode::aside(cx.background_executor(), move || {
            picture.png(levels.as_deref())
        });
        cx.spawn(async move |_, cx| {
            if let Ok(png) = png.await {
                let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, png);
                cx.update(|cx| clipboard::put(ClipboardItem::new_image(&image), cx));
            }
        })
        .detach();
    }

    fn scroll(&mut self, by: [f32; 2], cx: &mut Context<Self>) -> bool {
        let before = self.hold.view();
        self.change(
            |room, view| {
                room.within(View {
                    x: view.x + by[0],
                    y: view.y + by[1],
                    ..view
                })
            },
            cx,
        );
        self.hold.view() != before
    }

    fn wheel(&mut self, event: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(w.line_height());
        let zooms = event.modifiers.control || (cfg!(target_os = "macos") && event.modifiers.alt);
        if zooms {
            if delta.y != px(0.) {
                self.change(|room, view| room.wheel(view, delta.y > px(0.)), cx);
            }
            cx.stop_propagation();
        } else if self.scroll([-f32::from(delta.x), -f32::from(delta.y)], cx) {
            cx.stop_propagation();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let menu = key == "menu" || (key == "f10" && held.shift);
        if menu && !held.control && !held.alt && !held.platform {
            self.menu(self.hold.0.get().bounds.center(), w, cx);
            return cx.stop_propagation();
        }
        if held.control || held.alt || held.platform || (held.shift && key != "space") {
            return;
        }
        let page = f32::from(self.hold.0.get().bounds.size.height) * 0.875;
        let by = match key {
            "left" => [-LINE, 0.],
            "right" => [LINE, 0.],
            "up" => [0., -LINE],
            "down" => [0., LINE],
            "space" if held.shift => [0., -page],
            "pagedown" | "space" => [0., page],
            "pageup" => [0., -page],
            "home" => [0., f32::MIN],
            "end" => [0., f32::MAX],
            _ => return,
        };
        if self.scroll(by, cx) {
            cx.stop_propagation();
        }
    }

    fn menu(&self, at: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        if self.picture.is_some() {
            let menu = NativeMenu::new().menu("Copy", Box::new(Copy));
            menu.show(at, w, cx);
        }
    }

    fn press(&mut self, event: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        // The first click only takes the focus.
        self.pressed = self.active && event.button == MouseButton::Left;
        w.focus(&self.focus, cx);
        if event.button == MouseButton::Right {
            self.menu(event.position, w, cx);
        }
    }

    fn release(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.pressed) {
            let held = event.modifiers;
            let smaller = if cfg!(target_os = "macos") {
                held.alt
            } else {
                held.control
            };
            self.step(!smaller, cx);
        }
    }

    /// "a.png, 40x30, 100%"
    fn spoken(&self) -> String {
        let path = self.source.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let size = self.size().map(|(w, h)| format!("{w}x{h}"));
        let scale = size.is_some().then(|| self.scale().label());
        words([
            &*name,
            size.as_deref().unwrap_or_default(),
            scale.as_deref().unwrap_or_default(),
        ])
    }

    fn page(&self, trouble: Trouble, cx: &mut Context<Self>) -> Div {
        let open = cx.listener(|_, _, _, cx| {
            cx.stop_propagation();
            cx.emit(Event::OpenAsText);
        });
        // A side of two sounds or videos can be here, too.
        let text = match trouble {
            Trouble::Stored if !is_image(self.source.path()) => {
                "The file is stored with Git LFS and is not available for preview.".into()
            }
            trouble => trouble.text(),
        };
        message_page(text.into(), open, cx)
    }

    fn surface(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let hold = self.hold.clone();
        let this = cx.weak_entity();
        let picture = self.picture.clone();
        let place_in = move |bounds: Bounds<Pixels>, w: &mut Window, cx: &mut App| {
            let picture = picture.as_ref()?;
            let room = Room {
                view: [bounds.size.width, bounds.size.height].map(f32::from),
                picture: [picture.size.0 as f32, picture.size.1 as f32],
                margin: MARGIN,
                grows: picture.grows,
            };
            let before = hold.content_size();
            hold.change(|held| {
                held.bounds = bounds;
                held.room = Some(room);
                held.view = room.within(held.view);
            });
            if hold.content_size() != before {
                // The scroll bars were made for another size.
                let this = this.clone();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |_, cx| cx.notify());
                });
            }
            let view = hold.view();
            let times = room.times(view.scale);
            if matches!(picture.content, Content::Drawing(_)) {
                let density = Drawing::density(picture.size, times * w.scale_factor());
                let this = this.clone();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |viewer, cx| viewer.sharpen(density, cx));
                });
            }
            Some((place(&room, view, bounds), view.scale, times))
        };
        let (levels, tiles, seen) = (self.levels.clone(), self.tiles.clone(), self.seen.clone());
        let drawn = matches!(
            self.picture.as_ref().map(|picture| &picture.content),
            Some(Content::Drawing(_))
        );
        let paint = move |view: Bounds<Pixels>, placed, w: &mut Window, cx: &mut App| {
            let (Some((place, scale, times)), Some(levels)) = (placed, &levels) else {
                return;
            };
            if !levels.opaque {
                let cell = match scale {
                    Scale::Fit => 8.,
                    Scale::Times(times) => 8. * times,
                };
                let color = rgb(theme::tint(cx, "", 0x141414, 0xe6e6e6));
                let squares = gpui::checkerboard(color, cell * w.scale_factor());
                w.with_content_mask(Some(ContentMask { bounds: view }), |w| {
                    w.paint_quad(gpui::fill(place, squares));
                });
            }
            let sharp = times >= SHARP && !drawn;
            (tiles.borrow_mut()).paint(levels, sharp, place, view, w);
            if let Some(seen) = &seen {
                let _ = seen.try_send(());
            }
        };
        canvas(place_in, paint).size_full()
    }

    fn bars(&self, cx: &App) -> Vec<Scrollbar> {
        let held = self.hold.0.get();
        let reach = (held.room).map_or([0.; 2], |room| room.reach(held.view.scale));
        let color = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
        let rest = color("scrollbarSlider.background", 0x79797966, 0x64646466);
        let hover = color("scrollbarSlider.hoverBackground", 0x646464b3, 0x646464b3);
        let active = color("scrollbarSlider.activeBackground", 0xbfbfbf66, 0x00000099);
        let look = |bar: Scrollbar| {
            bar.styles(|styles| {
                let clear = gpui::transparent_black();
                styles
                    .track(|track| track.width(px(BAR)).bg(clear))
                    .track_hover(|track| track.bg(clear))
                    .track_active(|track| track.bg(clear).border_color(clear))
                    .thumb(|thumb| {
                        let thumb = thumb.bg(rest).width(px(BAR)).inset(px(0.));
                        thumb.radius(px(0.)).min_length(px(20.))
                    })
                    .thumb_hover(|thumb| thumb.bg(hover).width(px(BAR)).inset(px(0.)))
                    .thumb_active(|thumb| thumb.bg(active).width(px(BAR)).inset(px(0.)))
            })
        };
        let mut bars = vec![];
        if reach[0] > 0. {
            bars.push(look(Scrollbar::horizontal(&self.hold).id("picture-x")));
        }
        if reach[1] > 0. {
            bars.push(look(Scrollbar::vertical(&self.hold).id("picture-y")));
        }
        bars
    }
}

fn place(room: &Room, view: View, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let [x, y] = room.origin(view);
    let [w, h] = room.size(view.scale);
    Bounds::new(bounds.origin + point(px(x), px(y)), size(px(w), px(h)))
}

/// Read the file again after another program changed it.
fn watch(cx: &mut Context<Viewer>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let Ok(path) = this.read_with(cx, |viewer, _| viewer.source.path().to_owned()) else {
                break;
            };
            let look = move || Stamp::read(&path);
            let now = cx.background_spawn(async move { look() }).await;
            let changed = this.read_with(cx, |viewer, _| {
                now.is_some() && now != viewer.stamp && viewer.load.is_none()
            });
            if !matches!(changed, Ok(true)) {
                continue;
            }
            // The program may still be writing.
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let _ = this.update(cx, |viewer, cx| viewer.load(cx));
        }
    })
}

impl Render for Viewer {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let before = std::mem::replace(&mut self.active, self.focus.is_focused(w));
        if self.active && !before {
            cx.emit(Event::Used);
        }
        let colors = theme::palette(cx);
        let root = div()
            .id("picture")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(colors.editor))
            .role(match self.trouble {
                Some(_) => Role::Group,
                None => Role::Image,
            })
            .aria_label(self.spoken())
            .key_context("ImagePreview")
            .track_focus(&self.focus)
            .on_action(cx.listener(|viewer, _: &Copy, _, cx| viewer.copy(cx)));
        if let Some(trouble) = self.trouble {
            return root.child(self.page(trouble, cx));
        }
        root.on_any_mouse_down(cx.listener(Self::press))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_scroll(cx.listener(Self::wheel))
            .on_pinch(cx.listener(|viewer, event: &gpui::PinchEvent, _, cx| {
                if event.delta != 0. {
                    viewer.change(|room, view| room.wheel(view, event.delta > 0.), cx);
                }
            }))
            .on_key_down(cx.listener(Self::key))
            .child(self.surface(cx))
            .children(self.bars(cx))
    }
}

/// Why a file is not shown, with a way to its text.
pub fn message_page(
    text: SharedString,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let colors = theme::palette(cx);
    div()
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .p(px(16.))
        .text_size(px(14.))
        .text_color(rgb(colors.text))
        .child(said(text).max_w(px(450.)).text_center())
        .child(
            div()
                .id("open-as-text")
                .text_color(rgb(colors.link))
                .cursor_pointer()
                .link("Open in Text Editor", cx)
                .child(say("Open in Text Editor"))
                .on_click(open),
        )
}
