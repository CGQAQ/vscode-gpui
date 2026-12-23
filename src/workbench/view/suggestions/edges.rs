//! Edges of the list and the panel that can be moved.
use super::*;
use crate::workbench::completions::layout::{self, Drag, Panel, Placed};
use gpui::{CursorStyle, DispatchPhase, MouseUpEvent};

/// How far an edge can be missed on either side.
pub(crate) const OUTER: f32 = 3.;
const INNER: f32 = 2.;
const CORNER: f32 = 10.;

pub(crate) fn cursor((x, y): (f32, f32)) -> CursorStyle {
    if y == 0. {
        CursorStyle::ResizeLeftRight
    } else if x == 0. {
        CursorStyle::ResizeUpDown
    } else if x == y {
        CursorStyle::ResizeUpLeftDownRight
    } else {
        CursorStyle::ResizeUpRightDownLeft
    }
}

/// Hears the pointer everywhere, because it can leave the window.
fn follow_pointer(cx: &mut Context<Workbench>) -> impl IntoElement + use<> {
    let owner = cx.entity();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let app = owner.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                app.update(cx, |this, cx| {
                    if !event.dragging() {
                        this.finish_edge(cx);
                    } else if let Some(drag) = &mut this.completion.drag {
                        drag.follow((f32::from(event.position.x), f32::from(event.position.y)));
                        cx.notify();
                    }
                });
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    owner.update(cx, |this, cx| this.finish_edge(cx));
                }
            });
        },
    )
}

/// The strips along the edges that move, and the corner between them.
pub(crate) fn strips(frame: Frame, (x, y): (f32, f32)) -> [((f32, f32), Frame); 3] {
    let both = OUTER + INNER;
    let left = if x > 0. {
        frame.right() - INNER
    } else {
        frame.x - OUTER
    };
    let top = if y > 0. {
        frame.bottom() - INNER
    } else {
        frame.y - OUTER
    };
    let corner = Frame {
        x: if x > 0. {
            frame.right() + OUTER - CORNER
        } else {
            frame.x - OUTER
        },
        y: if y > 0. {
            frame.bottom() + OUTER - CORNER
        } else {
            frame.y - OUTER
        },
        w: CORNER,
        h: CORNER,
    };
    [
        (
            (x, 0.),
            Frame {
                x: left,
                w: both,
                ..frame
            },
        ),
        (
            (0., y),
            Frame {
                y: top,
                h: both,
                ..frame
            },
        ),
        ((x, y), corner),
    ]
}

impl Workbench {
    fn edges(&self, frame: Frame, start: Drag, cx: &mut Context<Self>) -> Vec<(AnyElement, Frame)> {
        let edge = |(way, strip): ((f32, f32), Frame)| {
            let name = format!("suggestion-edge-{}-{}-{}", start.panel, way.0, way.1);
            let element = div()
                .id(SharedString::from(name))
                .size_full()
                .occlude()
                .cursor(cursor(way))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        if event.click_count == 2 {
                            this.reset_edge(start.panel, way, cx);
                            return;
                        }
                        let from = (f32::from(event.position.x), f32::from(event.position.y));
                        this.completion.drag = Some(Drag { way, from, ..start });
                        cx.notify();
                    }),
                );
            (element.into_any_element(), strip)
        };
        strips(frame, start.way).into_iter().map(edge).collect()
    }

    pub(super) fn list_edges(
        &self,
        list: Placed,
        cx: &mut Context<Self>,
    ) -> Vec<(AnyElement, Frame)> {
        let size = (list.frame.w, list.frame.h);
        let start = Drag {
            panel: false,
            way: (1., if list.above { -1. } else { 1. }),
            from: (0., 0.),
            start: size,
            least: list.least,
            most: list.most,
            size,
            above: list.above,
        };
        self.edges(list.frame, start, cx)
    }

    pub(super) fn panel_edges(
        &self,
        panel: Panel,
        cx: &mut Context<Self>,
    ) -> Vec<(AnyElement, Frame)> {
        let size = (panel.frame.w, panel.frame.h);
        let start = Drag {
            panel: true,
            way: (
                if panel.east { 1. } else { -1. },
                if panel.top { 1. } else { -1. },
            ),
            from: (0., 0.),
            start: size,
            least: panel.least,
            most: panel.most,
            size,
            above: !panel.top,
        };
        self.edges(panel.frame, start, cx)
    }

    /// Covers the window while an edge follows the pointer.
    pub(super) fn edge_drag(
        &self,
        (w, h): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Frame)> {
        let drag = self.completion.drag?;
        let element = div()
            .id("suggestion-edge-drag")
            .size_full()
            .occlude()
            .cursor(cursor(drag.way))
            .child(follow_pointer(cx));
        Some((element.into_any_element(), Frame { x: 0., y: 0., w, h }))
    }

    fn finish_edge(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.completion.drag.take() else {
            return;
        };
        cx.notify();
        if drag.panel {
            self.completion.panel.size = Some(drag.size);
            return;
        }
        let kept = self.completion.stored.size;
        let normal = self.normal_list();
        let size = drag.end(kept, normal, self.suggestion_metrics().height);
        if size != kept.unwrap_or(normal) {
            self.resize_suggestions(Some(size), cx);
        }
    }

    fn normal_list(&self) -> (f32, f32) {
        let status = self.active_suggest_flag("editor.suggest.showStatusBar", false);
        layout::List::normal(self.suggestion_metrics().height, status)
    }

    /// A double click brings the normal size of a side back.
    fn reset_edge(&mut self, panel: bool, way: (f32, f32), cx: &mut Context<Self>) {
        self.completion.drag = None;
        cx.notify();
        if panel {
            self.completion.panel.size = None;
        } else if let Some((mut width, mut height)) = self.completion.stored.size {
            let normal = self.normal_list();
            if way.0 != 0. {
                width = normal.0;
            }
            if way.1 != 0. {
                height = normal.1;
            }
            let size = Some((width, height)).filter(|size| *size != normal);
            self.resize_suggestions(size, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_lie_on_the_edges_that_move() {
        let frame = Frame {
            x: 100.,
            y: 50.,
            w: 200.,
            h: 80.,
        };
        let [right, bottom, corner] = strips(frame, (1., 1.));
        assert_eq!(
            right,
            (
                (1., 0.),
                Frame {
                    x: 298.,
                    y: 50.,
                    w: 5.,
                    h: 80.
                }
            )
        );
        assert_eq!(
            bottom,
            (
                (0., 1.),
                Frame {
                    x: 100.,
                    y: 128.,
                    w: 200.,
                    h: 5.
                }
            )
        );
        assert_eq!(
            corner.1,
            Frame {
                x: 293.,
                y: 123.,
                w: 10.,
                h: 10.
            }
        );
        let [left, top, corner] = strips(frame, (-1., -1.));
        assert_eq!(
            (left.1.x, top.1.y, corner.1.x, corner.1.y),
            (97., 47., 97., 47.)
        );
        assert_eq!(cursor((-1., -1.)), cursor((1., 1.)));
        assert_ne!(cursor((-1., 1.)), cursor((1., 1.)));
    }
}
