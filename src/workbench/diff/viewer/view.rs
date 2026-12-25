//! How the viewer looks. In a tab it scrolls by itself, and in a list of files
//! the list scrolls it.
use super::*;
use crate::{
    theme::Marks as _,
    workbench::{
        parts::{ByKey, holds_presses},
        view::roles::Spoken,
    },
};
use gpui::{AnyElement, MouseButton, Role, ScrollEvent, Stateful, WeakEntity, rgba};

const CLOSE: char = '\u{ea76}';

/// What the lines have in common in one frame.
#[derive(Clone)]
struct Lines {
    page: Rc<Page>,
    chosen: usize,
    colors: Palette,
    inks: Inks,
    removed: u32,
    /// The line around the chosen one.
    ring: u32,
    x: Pixels,
    size: f32,
    tall: f32,
    version: u64,
    owner: WeakEntity<Workbench>,
}

impl Lines {
    fn element(&self, index: usize) -> AnyElement {
        let (page, colors) = (&self.page, self.colors);
        let line = page.lines[index];
        let gutter = page.model.gutter(self.size);
        let (ink, sign, tint) = match line {
            Line::Removed { .. } => (self.inks.removed, "−", self.removed),
            Line::Added { .. } => (self.inks.added, "+", colors.added),
            _ => (Ink::default(), "", colors.dim),
        };
        let number = |number: Option<usize>, width: Pixels| {
            div()
                .w(width)
                .h_full()
                .flex_shrink_0()
                .pr(px(10.))
                .text_right()
                .text_size(px(12. * self.size / options::USUAL))
                .text_color(rgb(colors.line_number))
                .bg(rgba(ink.text))
                .children(number.map(|line| (line + 1).to_string()))
        };
        let [old, new] = Page::numbers(line);
        let text = div()
            .relative()
            .left(-self.x)
            .flex_shrink_0()
            .child(page.text(line));
        let body = div().flex_1().min_w_0().overflow_hidden();
        let (version, owner) = (self.version, self.owner.clone());
        let chosen = index == self.chosen;
        row()
            .id(("diff-viewer-line", index))
            .named(Role::ListItem, page.words(line))
            .aria_position_in_set(index + 1)
            .aria_size_of_set(page.lines.len())
            .when(chosen, |s| s.aria_active_descendant().lined(self.ring))
            .w_full()
            .h(px(self.tall))
            .whitespace_nowrap()
            .bg(rgba(ink.line))
            .map(|s| match line {
                Line::Header => s.child(body.pl(px(10.)).child(text)),
                _ => s
                    .child(number(old, gutter + px(6.)))
                    .child(number(new, gutter + px(6.)))
                    .child(
                        div()
                            .w(px(line::SIGN))
                            .flex_shrink_0()
                            .text_center()
                            .text_color(rgb(tint))
                            .child(sign),
                    )
                    .child(body.child(text)),
            })
            .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                cx.stop_propagation();
                let _ = owner.update(cx, |app, cx| {
                    app.viewer_pressed(version, Some(index), w, cx);
                });
            })
            .into_any_element()
    }
}

impl DiffEditor {
    /// Nothing while the viewer is closed. `here` is whether it can have the
    /// keyboard.
    fn viewer_lines(&self, here: bool, cx: &Context<Workbench>) -> Option<Lines> {
        let page = self.state.page()?;
        let options = self.state.options.get();
        let ring = theme::ink(cx, "focusBorder", 0x007f_d4ff, 0x0090_f1ff);
        Some(Lines {
            chosen: self.state.viewer.line.get(),
            colors: theme::palette(cx),
            inks: Inks::new(cx),
            removed: if cx.theme().is_dark() {
                0xf48771
            } else {
                0xb42318
            },
            ring: if here { ring } else { 0 },
            x: self.state.viewer.x.get(),
            size: options.size,
            tall: options.tall,
            version: self.version,
            owner: cx.weak_entity(),
            page,
        })
    }

    /// What is around the lines: the keyboard, a name and the button. It is on
    /// top of the first line in sight.
    fn viewer_frame(
        &self,
        key: usize,
        (lines, page): (impl IntoElement, &Page),
        (top, app): (f32, &Workbench),
        cx: &mut Context<Workbench>,
    ) -> Option<Stateful<Div>> {
        let focus = self.state.viewer.focus()?;
        let state = self.state.clone();
        let (options, letters) = (state.options.get(), state.letters());
        let sides = 2. * (page.model.gutter(options.size) + px(6.)) + px(line::SIGN);
        let longest = px(8. * options.size / options::USUAL * page.columns as f32 + 40.);
        let colors = theme::palette(cx);
        let version = self.version;
        let name = "Accessible Diff Viewer. Use arrow up and down to navigate.";
        let back = theme::color(
            cx,
            "editorActionList.background",
            colors.editor,
            colors.editor,
        );
        let close = toolbar::button(("diff-viewer-close", key), "Close", CLOSE, 20., colors)
            .bg(rgb(back))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.close_diff_viewer(version, false, w, cx);
            }))
            .by_key(app, cx);
        let close = div()
            .absolute()
            .top(px(top + 2.))
            .right(px(16.))
            .child(close);
        let frame = div()
            .id(("diff-viewer", key))
            .relative()
            .track_focus(&focus)
            .key_context("AccessibleDiffViewer")
            .named(Role::List, phrase(name).into_owned())
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.editor_text))
            .font(letters.font)
            .text_size(letters.size)
            .line_height(px(options.tall))
            .on_key_down(cx.listener(move |app, event, w, cx| {
                app.viewer_key(version, event, w, cx);
            }))
            // To the side for long lines. Down is up to what is around.
            .on_scroll(cx.listener(move |_, event: &ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(px(options.tall));
                if delta.x.abs() > delta.y.abs() {
                    let most = (longest - (state.width.get() - sides)).max(px(0.));
                    let x = &state.viewer.x;
                    x.set((x.get() - delta.x).clamp(px(0.), most));
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(lines)
            .child(holds_presses(close));
        Some(frame)
    }

    /// The viewer of a comparison that has a tab for itself.
    pub(in crate::workbench::diff) fn viewer_in_tab(
        &self,
        key: usize,
        here: bool,
        app: &Workbench,
        cx: &mut Context<Workbench>,
    ) -> Option<Stateful<Div>> {
        let lines = self.viewer_lines(here, cx)?;
        let page = lines.page.clone();
        let count = page.lines.len();
        let version = self.version;
        let list = uniform_list(("diff-viewer-lines", key), count, move |range, _, _| {
            range.map(|index| lines.element(index)).collect()
        });
        let mut list = list.track_scroll(&self.state.viewer.scroll).size_full();
        list.style().restrict_scroll_to_axis = Some(true);
        let frame = self.viewer_frame(key, (list, &page), (0., app), cx)?;
        let body = div()
            .id(("diff-viewer-body", key))
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .on_any_mouse_down(cx.listener(move |app, _, w, cx| {
                app.viewer_pressed(version, None, w, cx);
            }))
            .child(frame.size_full())
            .vertical_scrollbar(&self.state.viewer.scroll);
        Some(body)
    }

    /// The viewer of a file in a list, with the lines in sight. `view` is the
    /// visible part in pixels.
    pub(in crate::workbench::diff) fn viewer_in_list(
        &self,
        key: usize,
        here: bool,
        view: Range<f32>,
        app: &Workbench,
        cx: &mut Context<Workbench>,
    ) -> Option<Stateful<Div>> {
        let lines = self.viewer_lines(here, cx)?;
        let page = lines.page.clone();
        let count = page.lines.len();
        let tall = lines.tall;
        let first = ((view.start / tall) as usize).min(count - 1);
        let shown = first..((view.end / tall).ceil() as usize).clamp(first, count);
        let rows = div()
            .absolute()
            .left_0()
            .w_full()
            .top(px(first as f32 * tall))
            .children(shown.map(|index| lines.element(index)));
        let last = (count - 1) as f32 * tall;
        let top = view.start.min(last);
        let frame = self.viewer_frame(key, (rows, &page), (top, app), cx)?;
        Some(frame.w_full().h(px(count as f32 * tall)))
    }
}

impl State {
    /// How far a file in a list goes below its header while the viewer
    /// covers it.
    pub(in crate::workbench::diff) fn viewer_height(&self) -> Option<f32> {
        Some(self.viewer_place()?.1 as f32 * self.tall())
    }
}
