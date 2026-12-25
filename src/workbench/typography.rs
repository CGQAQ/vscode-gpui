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
            // The text has numbers of its own.
            None if language == search_editor::LANGUAGE => LineNumbers::Off,
            _ => LineNumbers::On,
        }
    }

    pub(super) fn metrics(&self, path: Option<&Path>, language: &str, zoom: i8) -> Metrics {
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

/// What a turn of the wheel means while Ctrl or Cmd is held. A trackpad sends
/// many small steps, so collect them.
fn steps(event: &gpui::ScrollEvent, rest: &std::cell::Cell<f32>) -> i32 {
    match event.delta {
        gpui::ScrollDelta::Lines(delta) => {
            rest.set(0.);
            if delta.y == 0. {
                0
            } else {
                delta.y.signum() as i32
            }
        }
        gpui::ScrollDelta::Pixels(delta) => {
            let total = rest.get() + f32::from(delta.y) / 20.;
            rest.set(total.fract());
            total.trunc() as i32
        }
    }
}

/// Takes the wheel before the text below scrolls.
pub(super) fn wheel_zoom(
    rest: std::rc::Rc<std::cell::Cell<f32>>,
    zoom: impl Fn(i32, &mut App) + 'static,
) -> impl gpui::IntoElement {
    use gpui::Styled;
    gpui::canvas(
        |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |_, area, window, _| {
            window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, window, cx| {
                let keys = event.modifiers;
                if !phase.capture()
                    || keys != gpui::Modifiers::secondary_key(cx)
                    || !area.should_handle_scroll(window)
                {
                    return;
                }
                cx.stop_propagation();
                let steps = steps(event, &rest);
                if steps != 0 {
                    zoom(steps, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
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
        if let (Some(host), Some(path)) = (host, self.key()) {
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
        if let (Some(host), Some(path)) = (host, self.key()) {
            host.send(json!({"type":"editorOptions", "path":path, "version":self.version, "lineNumbers":numbers as u8}));
        }
        cx.notify();
    }
}

impl Workbench {
    pub(super) fn metrics(&self, path: Option<&Path>, language: &str) -> Metrics {
        self.settings.metrics(path, language, self.editor_zoom)
    }

    pub(super) fn letters(&self, path: Option<&Path>, language: &str, cx: &App) -> fonts::Letters {
        fonts::Letters {
            font: self.settings.editor_font(path, language, cx),
            size: gpui::px(self.metrics(path, language).font),
        }
    }

    /// How the text in an editor looks. Inside of a comparison it is like the
    /// text beside it.
    pub(super) fn look_of(
        &self,
        editor: &Entity<EditorState>,
        path: Option<&Path>,
        language: &str,
        cx: &App,
    ) -> (Metrics, fonts::Letters) {
        let Some(fit) = self.fit_of(editor) else {
            return (
                self.metrics(path, language),
                self.letters(path, language, cx),
            );
        };
        let metrics = Metrics {
            font: fit.size,
            height: fit.line,
        };
        let letters = fonts::Letters {
            font: fit.font,
            size: gpui::px(fit.size),
        };
        (metrics, letters)
    }

    /// The cursor an extension chose for an untitled or provider editor.
    pub(super) fn virtual_cursor(&self, editor: &Entity<EditorState>) -> Option<CursorStyle> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Virtual(doc) if doc.editor == *editor => Some(doc.cursor_style),
            _ => None,
        })
    }

    /// GPUI has one blink setting for every cursor in the application. If a
    /// language has its own, the cursors of the editors are drawn accordingly.
    pub(super) fn refresh_blinking(&self, cx: &mut App) {
        use gpui_kit::{base::input::CursorBlink, component::Theme};
        use view::cursor_layer::BLINKING;
        let settings = &self.settings;
        let folders = settings.folders.iter().map(|(_, own)| own);
        let all = [&settings.user, &settings.workspace].into_iter();
        let blocks = all.chain(folders).filter_map(Value::as_object).flatten();
        let mut blocks = blocks.filter(|(key, _)| key.starts_with('['));
        let varies = blocks.any(|(_, own)| own.get(BLINKING).is_some_and(|way| way != "solid"));
        let blink = if settings.get(BLINKING, "") == "solid" && !varies {
            CursorBlink::steady()
        } else {
            CursorBlink::default()
        };
        if Theme::global(cx).cursor_blink != blink {
            Theme::global_mut(cx).cursor_blink = blink;
        }
    }

    pub(super) fn zoom_editor(&mut self, command: &str, cx: &mut Context<Self>) {
        match command {
            "editor.action.fontZoomIn" => self.zoom_editors(1, cx),
            "editor.action.fontZoomOut" => self.zoom_editors(-1, cx),
            _ => self.zoom_editors(-i32::from(self.editor_zoom), cx),
        }
    }

    pub(super) fn zoom_editors(&mut self, steps: i32, cx: &mut Context<Self>) {
        self.editor_zoom = (i32::from(self.editor_zoom) + steps).clamp(-5, 20) as i8;
        cx.notify();
    }

    /// Terminals have no zoom of their own. Their font size changes instead,
    /// where it is set.
    pub(super) fn zoom_terminals(&mut self, steps: Option<i32>, cx: &mut Context<Self>) {
        const KEY: &str = "terminal.integrated.fontSize";
        let size = match steps {
            None => 13,
            Some(steps) => {
                let size = self.settings.get(KEY, "").as_f64().unwrap_or(13.);
                (size.round() as i32 + steps).clamp(6, 100)
            }
        };
        let workspace = self.settings.workspace.get(KEY).is_some();
        self.set_preference(workspace, KEY, json!(size), cx);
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
