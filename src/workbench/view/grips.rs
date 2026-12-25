//! Three dots on the edges between the large parts of the window show where the
//! mouse can drag. They fade away while it rests.
use super::*;
use gpui::{Animation, AnimationExt, MouseMoveEvent, Pixels, Point, canvas};
use std::time::Instant;

const HIDE: &str = "workbench.sash.autoHideGrippers";
const DELAY: &str = "workbench.sash.autoHideGrippersDelay";
const USUAL: u64 = 2000;
/// The longest time that VS Code can wait.
const LONGEST: u64 = i32::MAX as u64;

#[derive(Default)]
pub(in crate::workbench) struct Grips {
    hidden: bool,
    at: Point<Pixels>,
    moved: Option<Instant>,
    /// Waits until the mouse has rested for this long.
    rest: Option<(Duration, Task<()>)>,
}

#[cfg(feature = "smoke")]
impl Grips {
    pub fn hidden(&self) -> bool {
        self.hidden
    }
}

pub(super) fn preferences() -> impl Iterator<Item = crate::host::Preference> {
    let delay = crate::workbench::fonts::typed(vec![(
        DELAY,
        "Workbench · Sash: Auto Hide Grippers Delay",
        "How long the mouse rests, in milliseconds, before the dots on the edges fade away.",
        json!(USUAL),
        Some((0., LONGEST as f64)),
    )]);
    let hide = crate::host::Preference {
        key: HIDE.into(),
        title: "Workbench · Sash: Auto Hide Grippers".into(),
        help: "Hide the dots on the edges between the parts of the window while the mouse rests. They come back when it moves.".into(),
        kind: "boolean".into(),
        scope: "window".into(),
        default: json!(true),
        ..Default::default()
    };
    std::iter::once(hide).chain(delay)
}

impl Workbench {
    fn grips_hide(&self) -> bool {
        self.settings.get(HIDE, "") != false
    }

    /// The dots for an edge. A line takes their place where the mouse is. A
    /// closed part has none.
    pub(super) fn grip(
        &self,
        edge: &'static str,
        upright: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let open = match edge {
            "sidebar-edge" => self.sidebar_visible,
            "secondary-edge" => self.secondary.visible,
            _ => self.bottom_visible,
        };
        if !open || self.sash_is_lit(&edge.into()) {
            return None;
        }
        let color = theme::line(cx, "modernSash.gripForeground");
        let hidden = self.grips.hidden && self.grips_hide();
        let dots = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(3.))
            .when(upright, |s| s.flex_col())
            .children((0..3).map(|_| div().flex_shrink_0().size(px(2.)).rounded_full().bg(color)));
        if cx.reduce_motion() {
            return Some(dots.when(hidden, |s| s.invisible()).into_any_element());
        }
        let time = Duration::from_millis(if hidden { 300 } else { 150 });
        let id = (edge, usize::from(hidden));
        let fade = dots.with_animation(id, Animation::new(time), move |dots, part| {
            dots.opacity(if hidden { 1. - part } else { part })
        });
        Some(fade.into_any_element())
    }

    /// Sees each move of the mouse, wherever it is in the window.
    pub(super) fn grips_watch(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let delay = self.settings.get(DELAY, "").as_u64().unwrap_or(USUAL);
        let delay = Duration::from_millis(delay.min(LONGEST));
        let waits = self.grips.rest.as_ref().map(|(delay, _)| *delay);
        if self.grips_hide() && !self.grips.hidden && waits != Some(delay) {
            self.grips.moved.get_or_insert_with(Instant::now);
            self.wait_for_rest(delay, cx);
        }
        let app = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                w.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = app.update(cx, |app, cx| app.mouse_moved(event.position, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn mouse_moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        // Windows tells about the place again after other changes.
        if std::mem::replace(&mut self.grips.at, at) == at {
            return;
        }
        self.grips.moved = Some(Instant::now());
        if std::mem::take(&mut self.grips.hidden) {
            cx.notify();
        }
    }

    fn wait_for_rest(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |app, cx| {
            loop {
                let Ok(left) = app.read_with(cx, |app, _| {
                    let still = app.grips.moved.map(|moved| moved.elapsed());
                    delay.saturating_sub(still.unwrap_or_default())
                }) else {
                    return;
                };
                if left.is_zero() {
                    break;
                }
                cx.background_executor().timer(left).await;
            }
            let _ = app.update(cx, |app, cx| {
                app.grips.hidden = true;
                app.grips.rest = None;
                cx.notify();
            });
        });
        self.grips.rest = Some((delay, task));
    }
}
