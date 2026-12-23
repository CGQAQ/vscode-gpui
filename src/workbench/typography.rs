//! Zoom is a window preference over scoped editor settings. It never rewrites
//! settings.json, changes document contents, or requires rebuilding an editor.
use super::*;
use document::{CursorStyle, LineNumbers};
use gpui::App;

#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) struct Metrics {
    pub font: f32,
    pub height: f32,
}

impl settings::Settings {
    pub(super) fn line_numbers(&self, path: Option<&Path>, language: &str) -> LineNumbers {
        match self.at(path, "editor.lineNumbers", language).as_str() {
            Some("off") => LineNumbers::Off,
            Some("relative") => LineNumbers::Relative,
            Some("interval") => LineNumbers::Interval,
            _ => LineNumbers::On,
        }
    }

    fn metrics(&self, path: Option<&Path>, language: &str, zoom: i8) -> Metrics {
        let font = self
            .at(path, "editor.fontSize", language)
            .as_f64()
            .filter(|size| *size != 0.)
            .unwrap_or(13.)
            .clamp(6., 100.) as f32;
        let height = self
            .at(path, "editor.lineHeight", language)
            .as_f64()
            .unwrap_or(0.)
            .clamp(0., 150.) as f32;
        let height = if height == 0. {
            // Retain the native editor's 13 px / 20 px defaults.
            font * 1.5
        } else if height < 8. {
            font * height
        } else {
            height
        };
        let scale = (10. + f32::from(zoom)) / 10.;
        Metrics {
            font: font * scale,
            height: (height.round().max(8.) * scale).floor(),
        }
    }
}

pub(super) fn line_number_option(option: &Value) -> Option<LineNumbers> {
    match option.as_u64()? {
        0 => Some(LineNumbers::Off),
        1 => Some(LineNumbers::On),
        2 => Some(LineNumbers::Relative),
        3 => Some(LineNumbers::Interval),
        _ => None,
    }
}

impl settings::Settings {
    pub(super) fn cursor_style(&self, path: Option<&Path>, language: &str) -> CursorStyle {
        CursorStyle::parse(self.at(path, "editor.cursorStyle", language)).unwrap_or_default()
    }
}

impl Document {
    pub(super) fn apply_cursor_style(
        &mut self,
        style: CursorStyle,
        host: Option<&Host>,
        cx: &mut Context<Workbench>,
    ) {
        if self.cursor_style == style {
            return;
        }
        self.cursor_style = style;
        if let (Some(host), Some(path)) = (host, &self.path) {
            host.send(json!({"type":"editorOptions", "path":path, "version":self.version, "cursorStyle":style as u8}));
        }
        cx.notify();
    }

    pub(super) fn apply_line_numbers(
        &mut self,
        numbers: LineNumbers,
        host: Option<&Host>,
        cx: &mut Context<Workbench>,
    ) {
        if self.line_numbers == numbers {
            return;
        }
        self.line_numbers = numbers;
        if let (Some(host), Some(path)) = (host, &self.path) {
            host.send(json!({"type":"editorOptions", "path":path, "version":self.version, "lineNumbers":numbers as u8}));
        }
        cx.notify();
    }
}

impl Workbench {
    pub(super) fn metrics(&self, path: Option<&Path>, language: &str) -> Metrics {
        self.settings.metrics(path, language, self.editor_zoom)
    }

    /// The cursor an extension chose for an untitled or provider editor.
    pub(super) fn virtual_cursor(&self, editor: &Entity<EditorState>) -> Option<CursorStyle> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Virtual(doc) if doc.editor == *editor => doc.cursor_style,
            _ => None,
        })
    }

    /// GPUI has one blink setting for every cursor in the application.
    pub(super) fn refresh_blinking(&self, cx: &mut App) {
        use gpui_kit::{base::input::CursorBlink, component::Theme};
        let blink = if self.settings.get("editor.cursorBlinking", "") == "solid" {
            CursorBlink::steady()
        } else {
            CursorBlink::default()
        };
        if Theme::global(cx).cursor_blink != blink {
            Theme::global_mut(cx).cursor_blink = blink;
        }
    }

    pub(super) fn zoom_editor(&mut self, command: &str, cx: &mut Context<Self>) {
        self.editor_zoom = match command {
            "editor.action.fontZoomIn" => (self.editor_zoom + 1).min(20),
            "editor.action.fontZoomOut" => (self.editor_zoom - 1).max(-5),
            "editor.action.fontZoomReset" => 0,
            _ => return,
        };
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_metrics_apply_zoom_after_resolving_line_height() {
        let mut settings = settings::Settings::default();
        assert_eq!(
            settings.metrics(None, "", 0),
            Metrics {
                font: 13.,
                height: 20.
            }
        );
        settings.user = json!({"editor.fontSize":16, "editor.lineHeight":1.25, "editor.lineNumbers":"interval"});
        settings.workspace = json!({"[rust]":{"editor.fontSize":20, "editor.lineHeight":24, "editor.lineNumbers":"relative"}});
        assert_eq!(
            settings.metrics(None, "go", 0),
            Metrics {
                font: 16.,
                height: 20.
            }
        );
        assert_eq!(
            settings.metrics(None, "rust", 5),
            Metrics {
                font: 30.,
                height: 36.
            }
        );
        assert_eq!(
            settings.metrics(None, "rust", -5),
            Metrics {
                font: 10.,
                height: 12.
            }
        );
        assert_eq!(settings.line_numbers(None, "rust"), LineNumbers::Relative);
        assert_eq!(settings.line_numbers(None, "go"), LineNumbers::Interval);
        settings.user = json!({"editor.fontSize":200, "editor.lineHeight":500});
        assert_eq!(
            settings.metrics(None, "", 0),
            Metrics {
                font: 100.,
                height: 150.
            }
        );
        settings.user = json!({"editor.fontSize":0,"editor.lineHeight":"bad"});
        assert_eq!(
            settings.metrics(None, "", 0),
            Metrics {
                font: 13.,
                height: 20.
            }
        );
    }

    #[test]
    fn editor_number_modes_match_the_extension_wire_values() {
        for mode in [
            LineNumbers::Off,
            LineNumbers::On,
            LineNumbers::Relative,
            LineNumbers::Interval,
        ] {
            assert_eq!(line_number_option(&json!(mode as u8)), Some(mode));
        }
        for invalid in [json!(4), json!(-1), json!("relative"), json!(null)] {
            assert_eq!(line_number_option(&invalid), None);
        }
    }
}
