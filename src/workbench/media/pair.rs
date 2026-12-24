//! Two pictures side by side, such as one before and after a change.
use super::viewer::{Event, Source, Viewer};
use crate::theme;
use gpui::{
    Bounds, Context, Entity, EventEmitter, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, Styled,
    Subscription, Window, canvas, div, prelude::*, px, relative, rgb,
};
use std::{cell::Cell, path::PathBuf, rc::Rc};

/// No side gets smaller than an editor.
const LEAST: f32 = 220.;
/// Where the mouse finds the line between the sides.
const GRIP: f32 = 7.;

/// Where a comparison comes from.
#[derive(Default)]
pub struct Origin {
    /// The changed file, and whether this shows what is staged.
    pub git: Option<(PathBuf, bool)>,
    pub timeline: Option<PathBuf>,
    /// An extension made it.
    pub provided: bool,
}

/// A tab that compares pictures.
pub struct Pair {
    pub id: u64,
    pub title: String,
    /// The addresses of the sides.
    pub original: String,
    pub modified: String,
    pub origin: Origin,
    pub sides: Entity<Sides>,
    pub(super) _follow: [Subscription; 2],
}

impl Pair {
    /// The file on the right side.
    pub fn file(&self) -> Option<PathBuf> {
        let uri = url::Url::parse(&self.modified).ok()?;
        (uri.scheme() == "file").then(|| uri.to_file_path().ok())?
    }
}

/// Show the text of a side.
pub struct AsText(pub usize);

pub struct Sides {
    /// A side is missing if the picture is new or was deleted.
    viewers: [Option<Entity<Viewer>>; 2],
    /// The side that was used last. Commands and the status bar are about it.
    used: usize,
    /// How much of the width the left side has.
    share: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The mouse moves the line between the sides.
    dragged: bool,
    _follow: Vec<Subscription>,
}

impl EventEmitter<AsText> for Sides {}

impl Sides {
    pub fn new(sources: [Option<Source>; 2], cx: &mut Context<Self>) -> Self {
        let mut follow = vec![];
        let mut open = |side: usize, source: Source| {
            let viewer = cx.new(|cx| Viewer::open(source, Default::default(), cx));
            follow.push(cx.observe(&viewer, |_, _, cx| cx.notify()));
            follow.push(
                cx.subscribe(&viewer, move |sides, _, event, cx| match event {
                    Event::OpenAsText => cx.emit(AsText(side)),
                    Event::Used if sides.used != side => {
                        sides.used = side;
                        cx.notify();
                    }
                    Event::Used => {}
                }),
            );
            viewer
        };
        let [before, after] = sources;
        let viewers = [
            before.map(|source| open(0, source)),
            after.map(|source| open(1, source)),
        ];
        Self {
            used: usize::from(viewers[1].is_some()),
            viewers,
            share: 0.5,
            bounds: Default::default(),
            dragged: false,
            _follow: follow,
        }
    }

    pub fn shown(&self) -> impl Iterator<Item = &Entity<Viewer>> {
        self.viewers.iter().flatten()
    }

    /// The side that was used last.
    pub fn viewer(&self) -> Option<&Entity<Viewer>> {
        self.viewers[self.used].as_ref()
    }

    pub fn source(&self, side: usize, cx: &gpui::App) -> Option<Source> {
        let viewer = self.viewers[side].as_ref()?;
        Some(viewer.read(cx).source().clone())
    }

    /// Show other versions of the same pictures at the same place.
    pub fn replace(&mut self, sources: [Option<Source>; 2], cx: &mut Context<Self>) {
        let same = (sources.iter().zip(&self.viewers))
            .all(|(source, viewer)| source.is_some() == viewer.is_some());
        if !same {
            *self = Self::new(sources, cx);
            return cx.notify();
        }
        for (source, viewer) in sources.into_iter().zip(&self.viewers) {
            if let (Some(source), Some(viewer)) = (source, viewer) {
                viewer.update(cx, |viewer, cx| viewer.replace(source, cx));
            }
        }
    }

    #[cfg(feature = "smoke")]
    pub fn viewers(&self) -> &[Option<Entity<Viewer>>; 2] {
        &self.viewers
    }

    #[cfg(feature = "smoke")]
    pub fn share(&self) -> f32 {
        self.share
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
        let colors = theme::palette(cx);
        let root = div().relative().flex().flex_row().size_full();
        let [Some(before), Some(after)] = &self.viewers else {
            let alone = self.viewers.iter().flatten().next().cloned();
            return root.children(alone);
        };
        let side = || div().h_full().min_w_0().overflow_hidden();
        root.child(self.drag(cx))
            .child(side().w(relative(self.share)).child(before.clone()))
            .child(
                side()
                    .flex_1()
                    .border_l_1()
                    .border_color(rgb(colors.border))
                    .child(after.clone()),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_keep_their_least_width() {
        assert_eq!(share(500., 1000.), 0.5);
        assert_eq!(share(10., 1000.), 0.22);
        assert_eq!(share(990., 1000.), 0.78);
        assert_eq!(share(10., 300.), 0.5);
    }
}
