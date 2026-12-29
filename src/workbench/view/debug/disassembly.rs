//! The Disassembly view.
use super::*;
use crate::workbench::{
    debug::{disassembly::Line, list, memory_range::number},
    developer::tool::{Kind, Tool},
};
use gpui::{AnyElement, ClickEvent, Font, MouseDownEvent, uniform_list};
use std::ops::Range;

static HINT: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea71}').unwrap());
static CURRENT: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb8b}').unwrap());

/// What the rows on the screen have in common.
struct Look {
    font: Font,
    size: f32,
    height: f32,
    /// The first frame, and the one that the user chose.
    frames: [Option<u64>; 2],
    /// Addresses with breakpoints, and whether they are on and work.
    points: Vec<(u64, bool, bool)>,
}

/// Columns in one text, as wide as in VS Code.
fn columns(address: &str, bytes: Option<&str>, text: &str) -> String {
    let mut line = format!("{address:<25}");
    if address.len() >= 25 {
        line.push_str("          ");
    }
    if let Some(bytes) = bytes {
        line.push_str(&format!("{bytes:<30}"));
        if bytes.len() >= 30 {
            line.push_str("          ");
        }
    }
    line + text
}

impl Workbench {
    pub(in crate::workbench::view) fn disassembly_view(
        &self,
        page: &Tool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let state = &self.debug.disassembly;
        let count = state.lines(self.shows_source()).len();
        let view = col()
            .flex_1()
            .min_h_0()
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.editor_text));
        if count == 0 {
            let text = match &state.message {
                Some(message) => format!("Disassembly not available. {message}"),
                None => say("Disassembly not available.").into(),
            };
            return view.child(
                div()
                    .p(px(14.))
                    .text_size(px(13.))
                    .text_color(rgb(colors.dim))
                    .child(text),
            );
        }
        view.child(
            uniform_list(
                "disassembly",
                count,
                cx.processor(|app, range: Range<usize>, _, cx| app.disassembly_rows(range, cx)),
            )
            .track_scroll(&page.scroll)
            .with_decoration(self.bars(&page.scroll))
            .flex_1()
            .min_h_0(),
        )
        .key_context("Disassembly")
    }

    fn disassembly_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let metrics = self.metrics(None, "");
        let is_inactive = self.debug.is_inactive;
        let points = self.debug.instructions.iter();
        let look = Look {
            font: self.settings.editor_font(None, "", cx),
            size: metrics.font,
            height: metrics.height,
            frames: self.debug.frame_addresses(),
            points: points
                .filter_map(|point| {
                    let works = point.verified != Some(false) && !is_inactive;
                    Some((number(&point.address)?, point.enabled, works))
                })
                .collect(),
        };
        let lines = self.debug.disassembly.lines(self.shows_source());
        let count = lines.len();
        let shown = lines.get(range.clone()).unwrap_or_default();
        let rows = shown
            .iter()
            .enumerate()
            .map(|(offset, line)| match *line {
                Line::Source { entry, line } => {
                    self.source_line(range.start + offset, entry, line, &look, cx)
                }
                Line::Code(entry) => self.instruction_line_view(entry, &look, cx),
            })
            .collect();
        // One row is drawn first to learn its height.
        if range.len() > 1 {
            self.saw_instructions(&range, count);
        }
        rows
    }

    fn source_line(
        &self,
        index: usize,
        entry: usize,
        line: usize,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = theme::palette(cx);
        let item = &self.debug.disassembly.entries[entry].item;
        let text = match (&item.path, &item.uri) {
            (Some(path), _) => self.line_text(path, line.saturating_sub(1), cx).ok(),
            (None, Some(uri)) => self.virtual_editor(uri).and_then(|doc| {
                let text = doc.text.lines().nth(line.saturating_sub(1))?;
                Some(text.to_owned())
            }),
            (None, None) => None,
        };
        let text = text.unwrap_or_default().replace('\t', "    ");
        let path = item.path.clone();
        let text = format!("{line}: {text}");
        div()
            .id(("disassembly-source", index))
            .role(Role::ListItem)
            .says(text.clone())
            .h(px(look.height))
            .w_full()
            .flex()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .pl(px(26.))
            .font(look.font.clone())
            .text_size(px(look.size))
            .text_color(rgb(colors.dim))
            .child(format!("  {text}"))
            .when_some(path, |s, path| {
                s.on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                    if event.click_count() > 1 {
                        app.open_instruction_source(&path, line, w, cx);
                    }
                }))
            })
            .into_any_element()
    }

    fn instruction_line_view(
        &self,
        entry: usize,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = theme::palette(cx);
        let entry = &self.debug.disassembly.entries[entry];
        let (address, item) = (entry.address, &entry.item);
        let key = address.to_string();
        let is_selected = self
            .tool_page(Kind::Disassembly)
            .is_some_and(|page| page.selected == key);
        let point = look.points.iter().find(|point| point.0 == address);
        let is_top = look.frames[0] == Some(address);
        let is_frame = look.frames[1] == Some(address);
        let back = if is_top {
            let key = "editor.stackFrameHighlightBackground";
            Some(theme::ink(cx, key, 0xffff0033, 0xffff6673))
        } else if is_frame {
            let key = "editor.focusedStackFrameHighlightBackground";
            Some(theme::ink(cx, key, 0x7abd7a4d, 0xcee7ce73))
        } else {
            None
        };
        let red = theme::tint(cx, "debugIcon.breakpointForeground", 0xe51400, 0xe51400);
        let mark = match point {
            Some((_, true, true)) => Some((icons::CIRCLE_FILLED, red)),
            Some(_) => Some((icons::CIRCLE_FILLED, 0x858585)),
            None => None,
        };
        let arrow = if is_top {
            let key = "debugIcon.breakpointCurrentStackframeForeground";
            Some(theme::tint(cx, key, 0xffcc00, 0xbe8700))
        } else if is_frame {
            let key = "debugIcon.breakpointStackframeForeground";
            Some(theme::tint(cx, key, 0x89d185, 0x89d185))
        } else {
            None
        };
        let glyph = |glyph: &'static [u8], color: u32| {
            let sign = icon(glyph, look.size + 1., color);
            div().absolute().left(px(7.)).child(sign)
        };
        let title = match point {
            Some(_) => "Remove Breakpoint",
            None => "Add Breakpoint",
        };
        let (menu, select) = (key.clone(), key);
        let bytes = item.bytes.as_deref().map(|bytes| format!("Bytes: {bytes}"));
        let spoken = roles::words([
            &*format!("Address: {}", item.address),
            &*bytes.unwrap_or_default(),
            &*format!("Instruction: {}", item.text),
            if is_top { "current instruction" } else { "" },
            if point.is_some() { "breakpoint" } else { "" },
        ]);
        row()
            .id(("disassembly-row", address))
            .role(Role::ListItem)
            .says(spoken)
            .aria_selected(is_selected)
            .follows(is_selected, self)
            .group("disassembly-row")
            .h(px(look.height))
            .w_full()
            .overflow_hidden()
            .whitespace_nowrap()
            .when(is_selected, |s| s.chosen(colors))
            .when(!is_selected, |s| s.hover(|s| s.hovered(colors)))
            .child(
                row()
                    .id("disassembly-breakpoint")
                    .named(Role::Button, title)
                    .relative()
                    .w(px(26.))
                    .h_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
                    .when_some(mark, |s, (sign, color)| s.child(glyph(sign, color)))
                    .when(mark.is_none() && arrow.is_none(), |s| {
                        s.child(
                            glyph(&HINT, red)
                                .opacity(0.4)
                                .invisible()
                                .group_hover("disassembly-row", |s| s.visible()),
                        )
                    })
                    .when_some(arrow, |s, color| s.child(glyph(&CURRENT, color)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.toggle_instruction(address, cx);
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .when_some(back, |s, color| s.bg(gpui::rgba(color)))
                    .font(look.font.clone())
                    .text_size(px(look.size))
                    .child(columns(&item.address, item.bytes.as_deref(), &item.text)),
            )
            .on_click(cx.listener(move |app, _, w, cx| {
                app.select_tool_row(Kind::Disassembly, &select, w, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    app.tool_menu(Kind::Disassembly, &menu, event.position, w, cx);
                }),
            )
            .into_any_element()
    }

    pub(super) fn instruction_point(
        &self,
        point: &host::debug::InstructionBreakpoint,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.source_row(
            &list::Row::Instruction(point.id.clone()),
            (
                icons::CIRCLE_FILLED,
                Tone::of(point.enabled && !self.debug.is_inactive, point.verified),
                point.enabled,
            ),
            (point.address.clone(), String::new()),
            (self.debug.mode_label(point.mode.as_deref()))
                .unwrap_or_default()
                .to_owned(),
            [
                point.message.clone().unwrap_or_default(),
                point.words().tip(self.debug.is_inactive, ""),
            ],
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_line_up_and_long_ones_keep_a_gap() {
        let line = columns("0x10", Some("90"), "nop");
        assert_eq!((line.find("90"), line.find("nop")), (Some(25), Some(55)));
        let long = "0x10000000000000000000000000";
        let line = columns(long, None, "nop");
        assert_eq!(line.find("nop"), Some(long.len() + 10));
    }
}
