//! `editorScroll` and its fixed variants.
use super::super::*;
use gpui::px;
use gpui_kit::component::input::RopeExt;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Line,
    Wrapped,
    Page,
    HalfPage,
    Editor,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scroll {
    back: bool,
    unit: Unit,
    value: f64,
    reveal: bool,
    select: bool,
}

impl Scroll {
    pub(super) fn parse(id: &str, args: &Value) -> Option<Self> {
        let fixed = |back, unit, value| Self {
            back,
            unit,
            value,
            reveal: false,
            select: false,
        };
        Some(match id {
            "scrollLineUp" => fixed(true, Unit::Wrapped, 1.),
            "scrollLineDown" => fixed(false, Unit::Wrapped, 1.),
            "scrollPageUp" => fixed(true, Unit::Page, 1.),
            "scrollPageDown" => fixed(false, Unit::Page, 1.),
            "scrollEditorTop" => fixed(true, Unit::Editor, 1.),
            "scrollEditorBottom" => fixed(false, Unit::Editor, 1.),
            "scrollLeft" => fixed(true, Unit::Column, 2.),
            "scrollRight" => fixed(false, Unit::Column, 2.),
            "editorScroll" => {
                let to = args["to"].as_str()?;
                let back = matches!(to, "up" | "left");
                let sideways = matches!(to, "left" | "right");
                if !sideways && !matches!(to, "up" | "down") {
                    return None;
                }
                let unit = match &args["by"] {
                    Value::Null if sideways => Unit::Column,
                    Value::Null => Unit::Wrapped,
                    by => match by.as_str()? {
                        "line" => Unit::Line,
                        "wrappedLine" => Unit::Wrapped,
                        "page" => Unit::Page,
                        "halfPage" => Unit::HalfPage,
                        "editor" => Unit::Editor,
                        "column" => Unit::Column,
                        // Code OSS scrolls by wrapped lines on an unknown unit.
                        _ => Unit::Wrapped,
                    },
                };
                if sideways != (unit == Unit::Column) {
                    return None;
                }
                let value = match &args["value"] {
                    Value::Null => 1.,
                    value => value.as_f64()?.floor(),
                };
                Self {
                    back,
                    unit,
                    value: if value == 0. { 1. } else { value },
                    reveal: args["revealCursor"] == true,
                    select: args["select"] == true,
                }
            }
            _ => return None,
        })
    }

    /// The new distance from the top, in lines. `first` is the first line
    /// shown completely and `start` the display row of a text line.
    fn target(self, top: f64, page: usize, view: &View, start: impl Fn(usize) -> usize) -> f64 {
        let by = if self.back { -self.value } else { self.value };
        match self.unit {
            Unit::Line => {
                let line = (view.first as f64 + by).clamp(0., view.lines as f64 - 1.);
                start(line as usize) as f64
            }
            Unit::Editor if self.back => 0.,
            Unit::Editor => view.rows.saturating_sub(page + 1) as f64,
            Unit::Page => top + by * page as f64,
            Unit::HalfPage => top + by * page.div_ceil(2) as f64,
            Unit::Wrapped | Unit::Column => top + by,
        }
    }
}

struct View {
    first: usize,
    lines: usize,
    rows: usize,
}

/// Display rows that fit completely when scrolled down by `top` lines.
fn shown(top: f64, height: f64, rows: usize) -> Range<usize> {
    let first = (top - 0.001).ceil().max(0.) as usize;
    let end = (top + height + 0.001).floor().max(0.) as usize;
    let first = first.min(rows.saturating_sub(1));
    first..end.clamp(first + 1, rows.max(first + 1))
}

impl Workbench {
    pub(super) fn scroll_editor(
        &mut self,
        scroll: Scroll,
        from_host: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let Some(editor) = tab.editor().cloned() else {
            return false;
        };
        let state = editor.read(cx);
        let Some(line) = state.line_height().filter(|h| *h > px(0.)) else {
            return false;
        };
        let (path, language) = match tab {
            Tab::Virtual(doc) => (None, doc.language.clone()),
            tab => (
                tab.path().map(Path::to_owned),
                tab.own_text().map_or("", |doc| doc.language()).to_owned(),
            ),
        };
        if scroll.unit == Unit::Column {
            let letters = self.letters(path.as_deref(), &language, cx);
            let step = letters.width('n', window) * scroll.value as f32;
            let mut offset = state.scroll_offset();
            offset.x = (offset.x + if scroll.back { step } else { -step }).min(px(0.));
            editor.update(cx, |state, cx| state.set_scroll_offset(offset, cx));
            return true;
        }
        let line = f64::from(f32::from(line));
        let height = f64::from(f32::from(state.input_bounds().size.height)) / line;
        let page = (height as usize).saturating_sub(2).max(1);
        let map = state.display_map();
        let mapped = map.wrap_row_count() > 0;
        let lines = state.text().lines_len();
        let rows = if mapped {
            map.display_row_count()
        } else {
            lines
        };
        let now = state.scroll_y_f64();
        // A second key continues from where the first one leads.
        let top = -self.motion.target(&editor, now).unwrap_or(now) / line;
        let first = shown(top, height, rows).start;
        let view = View {
            first: if mapped {
                map.display_row_to_buffer_line(first)
            } else {
                first
            },
            lines,
            rows,
        };
        let start = |line| {
            if mapped {
                map.offset_to_display_row(state.text().line_start_offset(line), false)
            } else {
                line
            }
        };
        // Without padding after the last line there is nothing to scroll to.
        let most = (state.content_height_f64() / line - height).max(0.);
        let target = scroll.target(top, page, &view, start).clamp(0., most);
        if scroll.reveal {
            let rows = shown(target, height, rows);
            self.clamp_cursor(rows, scroll.select, from_host, window, cx);
        }
        self.motion.stop_turn();
        let wheel = self.settings.editor_wheel(path.as_deref(), &language);
        let smooth = wheel.is_smooth(cx);
        editor.update(cx, |state, cx| {
            // A cursor that moved would show itself at once.
            let offset = if smooth { now } else { -target * line };
            state.set_scroll_y_f64(offset, cx);
        });
        if smooth {
            self.motion.reach(&editor, -target * line, window, cx);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_choose_a_direction_unit_and_amount() {
        let parse = |args| Scroll::parse("editorScroll", &args);
        let scroll = parse(json!({"to":"down","by":"halfPage","value":2.9,"revealCursor":true}));
        assert_eq!(
            scroll,
            Some(Scroll {
                back: false,
                unit: Unit::HalfPage,
                value: 2.,
                reveal: true,
                select: false
            })
        );
        assert_eq!(parse(json!({"to":"up","value":0})).unwrap().value, 1.);
        assert_eq!(parse(json!({"to":"left"})).unwrap().unit, Unit::Column);
        assert_eq!(parse(json!({"to":"right","by":"line"})), None);
        assert_eq!(parse(json!({"to":"up","by":"column"})), None);
        assert_eq!(parse(json!({"to":"up","value":"3"})), None);
        assert_eq!(parse(json!({"to":"away"})), None);
        assert_eq!(parse(Value::Null), None);
        assert!(Scroll::parse("scrollLineUp", &Value::Null).unwrap().back);
        assert_eq!(Scroll::parse("cursorUp", &Value::Null), None);
    }

    #[test]
    fn targets_follow_pages_text_lines_and_the_end() {
        let view = View {
            first: 4,
            lines: 100,
            rows: 120,
        };
        let to = |id: &str, args| {
            Scroll::parse(id, &args)
                .unwrap()
                .target(4.5, 18, &view, |line| line * 2)
        };
        assert_eq!(to("scrollLineDown", Value::Null), 5.5);
        assert_eq!(to("scrollPageUp", Value::Null), -13.5);
        assert_eq!(to("scrollEditorTop", Value::Null), 0.);
        assert_eq!(to("scrollEditorBottom", Value::Null), 101.);
        let by = |by: &str, value| json!({"to":"down","by":by,"value":value});
        assert_eq!(to("editorScroll", by("line", 3)), 14.);
        assert_eq!(to("editorScroll", by("line", 1000)), 198.);
        assert_eq!(to("editorScroll", by("halfPage", 2)), 22.5);
        assert_eq!(shown(4.5, 20., 120), 5..24);
        assert_eq!(shown(4., 20., 10), 4..10);
        assert_eq!(shown(0.4, 0.5, 3), 1..2);
    }
}
