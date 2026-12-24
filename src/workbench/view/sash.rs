//! The edges between parts, which the mouse drags to size them.
use super::*;
use gpui::ElementId;

const SIZE: &str = "workbench.sash.size";
const DELAY: &str = "workbench.sash.hoverDelay";

#[derive(Default)]
pub(in crate::workbench) struct Sashes {
    /// The edge below the pointer.
    over: Option<ElementId>,
    /// Whether the pointer has been there long enough.
    lit: bool,
    /// The edge that was pressed last.
    held: Option<ElementId>,
    wait: Option<Task<()>>,
}

#[cfg(feature = "smoke")]
impl Sashes {
    pub fn lit(&self) -> bool {
        self.lit && self.over.is_some()
    }
}

/// How wide the area is that the mouse can grab, and the line in it.
fn widths(size: &Value) -> [f32; 2] {
    let size = size.as_f64().unwrap_or(4.) as f32;
    [size.clamp(4., 20.), size.clamp(1., 8.)]
}

pub(super) fn preferences() -> impl Iterator<Item = crate::host::Preference> {
    crate::workbench::fonts::typed(vec![
        (
            SIZE,
            "Workbench · Sash Size",
            "How wide the area is, in pixels, in which the mouse can grab the edge between two parts of the window. It has at least 4.",
            json!(4),
            Some((1., 20.)),
        ),
        (
            DELAY,
            "Workbench · Sash Hover Delay",
            "How long the pointer rests on an edge, in milliseconds, before it lights up.",
            json!(300),
            Some((0., 2000.)),
        ),
    ])
}

impl Workbench {
    pub(in crate::workbench) fn sash_size(&self) -> f32 {
        widths(self.settings.get(SIZE, ""))[0]
    }

    fn sash_is_held(&self, id: &ElementId) -> bool {
        self.resizing.is_some() && self.sashes.held.as_ref() == Some(id)
    }

    pub(super) fn sash_is_lit(&self, id: &ElementId) -> bool {
        let state = &self.sashes;
        self.sash_is_held(id) || state.lit && state.over.as_ref() == Some(id)
    }

    /// An edge to drag, which still needs its place. An `upright` one has
    /// something at its left and right.
    pub(in crate::workbench) fn sash(
        &self,
        id: impl Into<ElementId>,
        upright: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();
        let [size, line] = widths(self.settings.get(SIZE, "")).map(px);
        let held = self.sash_is_held(&id);
        let lit = self.sash_is_lit(&id);
        let group = SharedString::from(id.to_string());
        let accent = rgb(theme::palette(cx).sash);
        let (over, pressed) = (id.clone(), id.clone());
        div()
            .id(id)
            .group(group.clone())
            .relative()
            .map(|s| match upright {
                true => s.w(size).cursor_col_resize(),
                false => s.h(size).cursor_row_resize(),
            })
            // An edge that went away below the pointer didn't tell.
            .when(lit, |s| {
                s.child(
                    div()
                        .absolute()
                        .map(|s| match upright {
                            true => s.top_0().bottom_0().left((size - line) / 2.).w(line),
                            false => s.left_0().right_0().top((size - line) / 2.).h(line),
                        })
                        .bg(accent)
                        .when(!held, |s| s.invisible().group_hover(group, |s| s.visible())),
                )
            })
            .on_hover(cx.listener(move |app, inside, _, cx| {
                app.point_at_sash(&over, *inside, cx);
            }))
            .capture_any_mouse_down(cx.listener(move |app, _, _, cx| {
                app.sashes.held = Some(pressed.clone());
                cx.notify();
            }))
    }

    fn point_at_sash(&mut self, id: &ElementId, inside: bool, cx: &mut Context<Self>) {
        if !inside {
            if self.sashes.over.as_ref() == Some(id) {
                self.sashes.over = None;
                self.sashes.lit = false;
                self.sashes.wait = None;
                cx.notify();
            }
            return;
        }
        let delay = self.settings.get(DELAY, "").as_u64().unwrap_or(300);
        self.sashes.over = Some(id.clone());
        self.sashes.lit = delay == 0;
        self.sashes.wait = (delay > 0).then(|| {
            let timer = cx
                .background_executor()
                .timer(Duration::from_millis(delay.min(2000)));
            cx.spawn(async move |app, cx| {
                timer.await;
                let _ = app.update(cx, |app, cx| {
                    app.sashes.lit = app.sashes.over.is_some();
                    cx.notify();
                });
            })
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_is_never_wider_than_the_area_around_it() {
        for (size, area, line) in [
            (Value::Null, 4., 4.),
            (json!(1), 4., 1.),
            (json!(8), 8., 8.),
            (json!(20), 20., 8.),
            (json!(90), 20., 8.),
        ] {
            assert_eq!(widths(&size), [area, line]);
        }
    }
}
