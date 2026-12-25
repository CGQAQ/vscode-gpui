//! Two pictures, sounds or videos side by side, such as one before and after a
//! change.
use super::{
    Kind, decode,
    player::{self, Player},
    viewer::{self, Source, Viewer},
};
use crate::{
    theme,
    workbench::{custom::compared::Pages, diff::kept::Kept},
};
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Render, Styled, Subscription, Window, canvas, div, prelude::*, px,
    relative, rgb,
};
use std::{cell::Cell, path::PathBuf, rc::Rc};

/// No side gets smaller than an editor.
const LEAST: f32 = 220.;
/// Where the mouse finds the line between the sides.
pub const GRIP: f32 = 7.;

/// Where a comparison comes from.
#[derive(Default)]
pub struct Origin {
    /// The changed file, and whether this shows what is staged.
    pub git: Option<(PathBuf, bool)>,
    pub timeline: Option<PathBuf>,
    /// An extension made it.
    pub provided: bool,
}

/// A tab that compares pictures, sounds or videos, or pages of an extension.
pub struct Pair {
    pub id: u64,
    pub title: String,
    /// The addresses of the sides.
    pub original: String,
    pub modified: String,
    pub origin: Origin,
    pub sides: Entity<Sides>,
    /// The pages that are there instead of the sides.
    pub pages: Option<Pages>,
    pub(super) _follow: [Subscription; 2],
}

impl Pair {
    /// Where the versions are.
    pub fn place(&self, cx: &App) -> Kept {
        let present = match &self.pages {
            Some(pages) => pages.present(),
            None => [0, 1].map(|side| self.sides.read(cx).source(side).is_some()),
        };
        let addresses = [&self.original, &self.modified].map(String::clone);
        let origin = (self.origin.git.clone(), self.origin.timeline.clone());
        Kept::new(self.title.clone(), addresses, present, origin)
    }

    /// The file on the right side.
    pub fn file(&self) -> Option<PathBuf> {
        let uri = url::Url::parse(&self.modified).ok()?;
        (uri.scheme() == "file").then(|| uri.to_file_path().ok())?
    }
}

#[derive(Clone)]
pub enum Event {
    /// Show the text of a side.
    AsText(usize),
    /// What the side that was used last has to say.
    Player(player::Event),
}

#[derive(Clone)]
enum Shown {
    Picture(Entity<Viewer>),
    Player(Entity<Player>),
}

impl Shown {
    fn element(&self) -> AnyElement {
        match self {
            Self::Picture(viewer) => viewer.clone().into_any_element(),
            Self::Player(player) => player.clone().into_any_element(),
        }
    }
}

struct Side {
    source: Source,
    shown: Shown,
}

pub struct Sides {
    options: player::Options,
    /// A side is missing if the file is new or was deleted.
    sides: [Option<Side>; 2],
    /// The side that was used last. Commands and the status bar are about it.
    used: usize,
    /// How much of the width the left side has.
    share: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The mouse moves the line between the sides.
    dragged: bool,
    _follow: Vec<Subscription>,
}

impl EventEmitter<Event> for Sides {}

/// Whether two versions have the same contents. A file is followed.
fn same(a: &Source, b: &Source) -> bool {
    match (a, b) {
        (Source::File(a), Source::File(b)) => a == b,
        (Source::Kept(_, a), Source::Kept(_, b)) => a == b,
        _ => false,
    }
}

impl Sides {
    pub fn new(
        sources: [Option<Source>; 2],
        options: player::Options,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut follow = vec![];
        let mut picture = |side: usize, source: Source, cx: &mut Context<Self>| {
            let viewer = cx.new(|cx| Viewer::open(source, Default::default(), cx));
            follow.push(cx.observe(&viewer, |_, _, cx| cx.notify()));
            follow.push(
                cx.subscribe(&viewer, move |sides, _, event, cx| match event {
                    viewer::Event::OpenAsText => cx.emit(Event::AsText(side)),
                    viewer::Event::Used => sides.use_side(side, cx),
                }),
            );
            Shown::Picture(viewer)
        };
        let mut heard = vec![];
        let mut play = |side: usize, source: Source, cx: &mut Context<Self>| {
            let player = cx.new(|cx| match source {
                Source::File(path) => Player::new(path, options, cx),
                Source::Kept(name, bytes) => Player::of_version(&name, bytes, options, cx),
            });
            heard.push(cx.observe(&player, |_, _, cx| cx.notify()));
            heard.push(cx.subscribe(&player, move |sides, _, event, cx| {
                sides.use_side(side, cx);
                cx.emit(match event {
                    player::Event::OpenAsText => Event::AsText(side),
                    event => Event::Player(event.clone()),
                });
            }));
            Shown::Player(player)
        };
        let mut open = |side: usize, source: Source| {
            // A viewer tells where Git LFS has the file.
            let stored = matches!(&source, Source::Kept(_, bytes) if decode::is_pointer(bytes));
            let shown = match options.kind == Kind::Picture || stored {
                true => picture(side, source.clone(), cx),
                false => play(side, source.clone(), cx),
            };
            Side { source, shown }
        };
        let [before, after] = sources;
        let sides = [
            before.map(|source| open(0, source)),
            after.map(|source| open(1, source)),
        ];
        follow.extend(heard);
        Self {
            options,
            used: usize::from(sides[1].is_some()),
            sides,
            share: 0.5,
            bounds: Default::default(),
            dragged: false,
            _follow: follow,
        }
    }

    fn use_side(&mut self, side: usize, cx: &mut Context<Self>) {
        if self.used != side {
            self.used = side;
            cx.notify();
        }
    }

    pub fn viewers(&self) -> [Option<&Entity<Viewer>>; 2] {
        self.sides
            .each_ref()
            .map(|side| match &side.as_ref()?.shown {
                Shown::Picture(viewer) => Some(viewer),
                Shown::Player(_) => None,
            })
    }

    pub fn players(&self) -> [Option<&Entity<Player>>; 2] {
        self.sides
            .each_ref()
            .map(|side| match &side.as_ref()?.shown {
                Shown::Player(player) => Some(player),
                Shown::Picture(_) => None,
            })
    }

    /// The side that was used last, if it is a picture.
    pub fn viewer(&self) -> Option<&Entity<Viewer>> {
        self.viewers()[self.used]
    }

    /// The side that was used last, if it is a sound or a video.
    pub fn player(&self) -> Option<&Entity<Player>> {
        self.players()[self.used]
    }

    #[cfg(windows)]
    pub fn exclude_overlay(&self, bounds: Bounds<Pixels>, cx: &App) {
        for player in self.players().into_iter().flatten() {
            player.read(cx).exclude_overlay(bounds);
        }
    }

    pub fn focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(match &self.sides[self.used].as_ref()?.shown {
            Shown::Picture(viewer) => viewer.focus_handle(cx),
            Shown::Player(player) => player.focus_handle(cx),
        })
    }

    pub fn source(&self, side: usize) -> Option<Source> {
        Some(self.sides[side].as_ref()?.source.clone())
    }

    /// Show other versions of the same files at the same place.
    pub fn replace(
        &mut self,
        sources: [Option<Source>; 2],
        options: player::Options,
        cx: &mut Context<Self>,
    ) {
        let pictures = options.kind == Kind::Picture && self.options.kind == Kind::Picture;
        let mut both = sources.iter().zip(&self.sides);
        let stays = both.all(|(source, side)| match (source, side) {
            (Some(source), Some(side)) => pictures || same(source, &side.source),
            (None, None) => true,
            _ => false,
        });
        if !stays || options.kind != self.options.kind {
            *self = Self {
                share: self.share,
                ..Self::new(sources, options, cx)
            };
            return cx.notify();
        }
        for (source, side) in sources.into_iter().zip(&mut self.sides) {
            if let (Some(source), Some(side)) = (source, side)
                && let Shown::Picture(viewer) = &side.shown
            {
                side.source = source.clone();
                viewer.update(cx, |viewer, cx| viewer.replace(source, cx));
            }
        }
    }

    #[cfg(feature = "smoke")]
    pub fn share(&self) -> f32 {
        self.share
    }

    #[cfg(feature = "smoke")]
    pub fn room(&self) -> Bounds<Pixels> {
        self.bounds.get()
    }

    fn grab(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.click_count == 2 {
            self.share = 0.5;
        }
        self.dragged = event.click_count == 1;
        cx.stop_propagation();
        cx.notify();
    }

    /// Follow the mouse everywhere in the window while it moves the line.
    fn drag(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (bounds, dragged) = (self.bounds.clone(), self.dragged);
        let this = cx.weak_entity();
        canvas(
            move |now, _, _| bounds.set(now),
            move |_, (), w, _| {
                if !dragged {
                    return;
                }
                let end = this.clone();
                w.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    let _ = this.update(cx, |sides, cx| {
                        let bounds = sides.bounds.get();
                        let [at, width] =
                            [event.position.x - bounds.left(), bounds.size.width].map(f32::from);
                        // The button can go up outside of the window.
                        sides.dragged = event.pressed_button == Some(MouseButton::Left);
                        if sides.dragged {
                            sides.share = share(at, width);
                        }
                        cx.notify();
                    });
                });
                w.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    let _ = end.update(cx, |sides, cx| {
                        sides.dragged = false;
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// Both sides with the line between them. One without the other has all the room.
    pub fn frame(
        &self,
        sides: [Option<AnyElement>; 2],
        beside: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let root = div().relative().flex().flex_row().size_full();
        let (before, after) = match sides {
            [Some(before), Some(after)] => (before, after),
            sides => return root.children(sides.into_iter().flatten().next()),
        };
        let side = || div().h_full().min_w_0().overflow_hidden();
        root.child(self.drag(cx))
            .child(side().w(relative(self.share)).pr(beside).child(before))
            .child(
                side()
                    .flex_1()
                    .border_l_1()
                    .border_color(rgb(colors.border))
                    .pl(beside)
                    .child(after),
            )
            .child(
                div()
                    .id("sides")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(self.share))
                    .ml(px(-GRIP / 2.))
                    .w(px(GRIP))
                    .cursor_col_resize()
                    .occlude()
                    .hover(|s| s.bg(rgb(colors.accent)))
                    .when(self.dragged, |s| s.bg(rgb(colors.accent)))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::grab)),
            )
    }
}

/// The share of the left side when the line is at a place.
fn share(at: f32, width: f32) -> f32 {
    if width <= 2. * LEAST {
        return 0.5;
    }
    at.clamp(LEAST, width - LEAST) / width
}

impl Render for Sides {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A page would cover the line, so the mouse could not find it.
        let plays = |side: &Option<Side>| {
            let shown = side.as_ref().map(|side| &side.shown);
            matches!(shown, Some(Shown::Player(_)))
        };
        let beside = match self.sides.iter().any(plays) {
            true => px(GRIP / 2.),
            false => px(0.),
        };
        let sides = self.sides.each_ref();
        let sides = sides.map(|side| side.as_ref().map(|side| side.shown.element()));
        self.frame(sides, beside, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_the_same_by_its_contents() {
        let kept = |name: &str, bytes: &[u8]| Source::Kept(name.into(), bytes.into());
        assert!(same(&kept("a.mp4", b"1"), &kept("b.mp4", b"1")));
        assert!(!same(&kept("a.mp4", b"1"), &kept("a.mp4", b"2")));
        let file = |path: &str| Source::File(path.into());
        assert!(same(&file("a.mp4"), &file("a.mp4")) && !same(&file("a.mp4"), &file("b.mp4")));
        assert!(!same(&file("a.mp4"), &kept("a.mp4", b"1")));
    }

    #[test]
    fn sides_keep_their_least_width() {
        assert_eq!(share(500., 1000.), 0.5);
        assert_eq!(share(10., 1000.), 0.22);
        assert_eq!(share(990., 1000.), 0.78);
        assert_eq!(share(10., 300.), 0.5);
    }
}
