//! A per-editor overview. The live editor display map owns wrapping, folds
//! and spacer rows, and scrolling never moves the caret or edits the model.
use super::*;
use geometry::{Size, View};
use gpui::{
    App, Bounds, ContentMask, Div, EntityId, MouseButton, Pixels, ScrollEvent, WeakEntity, canvas,
    div, fill, point, px, rgb, rgba, size,
};
use gpui_kit::component::input::RopeExt;
use std::{cell::Cell, ops::Range, rc::Rc};

mod geometry;
pub(super) mod headers;
mod hiding;
mod tiles;

pub(super) const TOGGLE: &str = "editor.action.toggleMinimap";
const KEY: &str = "editor.minimap.enabled";
const EDGE: f32 = 6.;
/// The largest part of an editor that it takes.
const MOST_WIDTH: f32 = 0.23;

struct Options {
    size: Size,
    left: bool,
    always: bool,
    scale: usize,
    columns: usize,
    characters: bool,
    tabs: usize,
    hiding: hiding::Hiding,
    look: headers::Look,
}

impl Options {
    fn read(
        settings: &settings::Settings,
        path: Option<&Path>,
        language: &str,
        local: Option<&Document>,
    ) -> Option<Self> {
        let get = |key| settings.at(path, key, language);
        if get(KEY) == false {
            return None;
        }
        Some(Self {
            size: match get("editor.minimap.size").as_str() {
                Some("fill") => Size::Fill,
                Some("fit") => Size::Fit,
                _ => Size::Proportional,
            },
            left: get("editor.minimap.side") == "left",
            always: get("editor.minimap.showSlider") == "always",
            scale: get("editor.minimap.scale")
                .as_u64()
                .unwrap_or(1)
                .clamp(1, 3) as usize,
            columns: get("editor.minimap.maxColumn")
                .as_u64()
                .unwrap_or(120)
                .clamp(1, 240) as usize,
            characters: get("editor.minimap.renderCharacters") != false,
            hiding: hiding::Hiding::read(get("editor.minimap.autohide")),
            look: {
                let number = |key, usual, least, most| {
                    let value = get(key).as_f64().unwrap_or(usual);
                    value.clamp(least, most) as f32
                };
                headers::Look {
                    size: number(headers::SIZE, 9., 4., 32.),
                    spacing: number(headers::SPACING, 1., 0., 5.),
                }
            },
            tabs: local
                .map(|d| d.indent.tab_size)
                .unwrap_or_else(|| get("editor.tabSize").as_u64().unwrap_or(4) as usize)
                .clamp(1, 32),
        })
    }

    fn width(&self) -> f32 {
        EDGE + (self.columns * self.scale) as f32
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    editor: EntityId,
    view: View,
    y: f64,
    origin: f64,
}

pub(super) fn drag(app: &Workbench, drag: Drag, y: Pixels, cx: &mut Context<Workbench>) {
    // Resolve by view identity, not the active model. A split may contain
    // multiple independent editors backed by the same file.
    let Some(editor) = app
        .tabs
        .iter()
        .filter_map(Tab::editor)
        .find(|e| e.entity_id() == drag.editor)
    else {
        return;
    };
    let offset = drag
        .view
        .moved(drag.origin, f64::from(f32::from(y)) - drag.y);
    // Apply before mouse-up, when a linked view can exchange editor
    // entities with the writable model and capture its current scroll.
    editor.update(cx, |e, cx| {
        e.scroll_by_y_f64(-offset - e.scroll_y_f64(), cx)
    });
}

#[derive(IntoElement)]
struct Pane {
    owner: WeakEntity<Workbench>,
    editor: Entity<EditorState>,
    options: Options,
    language: String,
    version: u64,
    dragging: bool,
    changes: Vec<(Range<usize>, u32)>,
    issues: Vec<(Range<usize>, u32)>,
    found: Vec<(Range<usize>, u32)>,
    headers: Option<headers::Rules>,
}

impl Workbench {
    /// The width that the minimap takes on the right of an editor.
    pub(super) fn minimap_room(
        &self,
        path: Option<&Path>,
        language: &str,
        local: Option<&Document>,
        width: f32,
    ) -> f32 {
        let options = Options::read(&self.settings, path, language, local);
        let options = options.filter(|options| !options.left);
        options.map_or(0., |options| options.width().min(width * MOST_WIDTH))
    }

    pub(super) fn toggle_minimap(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        if matches!(self.resizing, Some(Resize::Minimap(_))) {
            self.resizing = None;
        }
        let enable = self.settings.get(KEY, "") == false;
        self.write_preference(
            self.settings.workspace.get(KEY).is_some(),
            KEY,
            json!(enable),
            cx,
        )
    }

    pub(super) fn with_minimap(
        &self,
        editor: &Entity<EditorState>,
        path: Option<&Path>,
        language: &str,
        local: Option<&Document>,
        content: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(options) = Options::read(&self.settings, path, language, local) else {
            return content;
        };
        let left = options.left;
        let version = local
            .map(|d| d.version)
            .or_else(|| {
                self.tabs.iter().find_map(|tab| match tab {
                    Tab::Virtual(doc) if &doc.editor == editor => Some(doc.version),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let changes = local
            .map(|doc| {
                let mut rows = self.coverage_minimap(&doc.editor, cx);
                rows.extend(self.gutters.minimap(doc, cx));
                rows
            })
            .unwrap_or_default();
        let mut issues = Vec::new();
        if let Some(path) = path {
            let error = theme::ink(cx, "minimap.errorHighlight", 0xff1212c0, 0xff1212c0);
            let warn = theme::ink(cx, "minimap.warningHighlight", 0xcca700cc, 0xbf8803cc);
            let info = theme::ink(cx, "minimap.infoHighlight", 0x3794ffcc, 0x1a85ffcc);
            for p in self
                .problems
                .iter()
                .take(8192)
                .filter(|p| p.path == path && p.applies_to_version(version))
                .take(1024)
            {
                let color = match p.severity.as_str() {
                    "error" => error,
                    "warn" => warn,
                    "hint" => continue,
                    _ => info,
                };
                issues.push((p.line..p.end_line.max(p.line).saturating_add(1), color));
            }
        }
        let color = theme::ink(cx, "minimap.findMatchHighlight", 0xd1861665, 0xd1861665);
        let found = self.found.marks.lines(editor.entity_id()).to_vec();
        let finder = finder::of(editor.entity_id(), cx);
        let more = finder.map_or_else(Vec::new, |finder| finder.read(cx).lines(cx));
        let found = found.into_iter().chain(more);
        let found = found.map(|lines| (lines, color)).collect();
        let pane = Pane {
            owner: cx.weak_entity(),
            editor: editor.clone(),
            options,
            language: language.to_owned(),
            version,
            changes,
            issues,
            found,
            headers: self.header_rules(path, language),
            dragging: matches!(self.resizing,Some(Resize::Minimap(d)) if d.editor==editor.entity_id()),
        };
        // The editor always lays out before the map, even on the left.
        div()
            .flex()
            .size_full()
            .overflow_hidden()
            .when(left, |row| row.flex_row_reverse())
            .child(content.flex_1().min_w_0())
            .child(pane)
    }
}

impl RenderOnce for Pane {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let editor = self.editor.clone();
        let id = editor.entity_id();
        let cache = window.use_keyed_state(("minimap-cache", id.as_u64()), cx, |_, cx| {
            tiles::Cache::new(&editor, cx)
        });
        cache.update(cx, |cache, cx| {
            cache.source(&editor, self.version, &self.language, cx)
        });
        let headers = window.use_keyed_state(("minimap-headers", id.as_u64()), cx, |_, _| {
            headers::Cache::default()
        });
        headers.update(cx, |headers, cx| {
            headers.follow(&editor, self.version, self.headers.clone(), cx)
        });
        let motion = window.use_keyed_state(("minimap-motion", id.as_u64()), cx, |_, _| {
            hiding::Motion::default()
        });
        let hit = Rc::new(Cell::new(None::<(Pixels, View)>));
        let location = hit.clone();
        let owner = self.owner.clone();
        let width = self.options.width();
        div()
            .id(("minimap", id.as_u64()))
            .w(px(width))
            .max_w(gpui::relative(MOST_WIDTH))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .cursor_default()
            .on_hover(|_, window, _| window.refresh())
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let Some((top, view)) = hit.get() else {
                    return;
                };
                let y = event.position.y;
                let drag = Drag {
                    editor: id,
                    view,
                    y: f64::from(f32::from(y)),
                    origin: view.press(f64::from(f32::from(y - top))),
                };
                let _ = owner.update(cx, |app, cx| {
                    app.resizing = Some(Resize::Minimap(drag));
                    self::drag(app, drag, y, cx);
                    cx.notify();
                });
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_scroll(move |e: &ScrollEvent, _, cx| {
                editor.update(cx, |state, cx| {
                    let line = state.line_height().unwrap_or(px(18.));
                    let amount = f64::from(f32::from(e.delta.pixel_delta(line).y));
                    state.scroll_by_y_f64(amount, cx);
                });
                cx.stop_propagation();
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let editor = self.editor.read(cx);
                        let height = f64::from(f32::from(editor.input_bounds().size.height));
                        let line = f64::from(f32::from(editor.line_height().unwrap_or_default()));
                        let Some(view) = View::new(
                            height,
                            line,
                            editor.content_height_f64(),
                            editor.scroll_y_f64(),
                            self.options.size,
                            self.options.scale,
                        ) else {
                            return;
                        };
                        let place = (editor.scroll_y_f64(), editor.content_height_f64());
                        let is_used = self.dragging || bounds.contains(&window.mouse_position());
                        let is_shown = motion.update(cx, |motion, cx| {
                            motion.shows(self.options.hiding, place, is_used, cx)
                        });
                        location.set(is_shown.then_some((bounds.top(), view)));
                        if !is_shown {
                            return;
                        }
                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            let editor = self.editor.read(cx);
                            let inks = self.paint(editor, cache.read(cx), bounds, view, window, cx);
                            let map = editor.display_map();
                            let last = editor.text().len();
                            let look = self.options.look;
                            let height = f32::from(bounds.size.height);
                            let places = headers.read(cx).places(look, height, |at| {
                                view.y(map.offset_to_display_row(at.min(last), false)) as f32
                            });
                            look.paint(places, bounds, inks, window, cx);
                            self.slider(bounds, view, window, cx);
                        });
                    },
                )
                .size_full(),
            )
    }
}

impl Pane {
    fn paint(
        &self,
        editor: &EditorState,
        cache: &tiles::Cache,
        bounds: Bounds<Pixels>,
        view: View,
        window: &mut Window,
        cx: &App,
    ) -> [u32; 2] {
        let palette = theme::palette(cx);
        let background =
            theme::named_color(cx, "minimap.background", palette.editor).unwrap_or(palette.editor);
        window.paint_quad(fill(bounds, rgb(background)));
        let map = editor.display_map();
        let text = editor.text();
        let row_at = |offset: usize| map.offset_to_display_row(offset.min(text.len()), false);
        let mark = |start: usize, end: usize, min: f32| {
            let y = view.y(start) as f32;
            let height = ((end.saturating_sub(start)) as f64 * view.row) as f32;
            Bounds::new(
                point(bounds.left(), bounds.top() + px(y)),
                size(bounds.size.width, px(height.max(min))),
            )
        };
        let selection = editor.selected_range();
        if !selection.is_empty() {
            // Selections are half-open. A range ending at column zero
            // should not highlight the first row after the selection.
            let mut last = selection.end.min(text.len()).saturating_sub(1);
            while last > 0 && !text.is_char_boundary(last) {
                last -= 1;
            }
            let selected = mark(row_at(selection.start), row_at(last) + 1, 2.);
            window.paint_quad(fill(
                selected,
                rgba(theme::ink(
                    cx,
                    "minimap.selectionHighlight",
                    0x264f78b0,
                    0xadd6ffb0,
                )),
            ));
        }
        cache.paint(editor, &self.options, bounds, view, window, cx);
        let caret = row_at(editor.cursor());
        window.paint_quad(fill(
            mark(caret, caret + 1, 1.),
            rgba((palette.editor_text << 8) | 0x65),
        ));
        let line = |n| {
            if n < text.lines_len() {
                row_at(text.line_start_offset(n))
            } else {
                map.display_row_count()
            }
        };
        let all = [
            (&self.changes, true),
            (&self.found, false),
            (&self.issues, false),
        ];
        for (ranges, git) in all {
            for (range, color) in ranges {
                if range.start >= text.lines_len() {
                    continue;
                }
                let start = line(range.start);
                let mut rect = mark(start, line(range.end), 3.);
                if rect.bottom() < bounds.top() || rect.top() > bounds.bottom() {
                    continue;
                }
                if !git {
                    window.paint_quad(fill(rect, rgba((color & 0xffffff00) | ((color & 255) / 4))));
                }
                rect.size.width = px(3.);
                rect.origin.x = if git {
                    bounds.left() + px(1.)
                } else {
                    bounds.right() - px(3.)
                };
                window.paint_quad(fill(rect, rgba(*color)));
            }
        }
        [palette.editor_text, background]
    }

    fn slider(&self, bounds: Bounds<Pixels>, view: View, window: &mut Window, cx: &App) {
        let hover = bounds.contains(&window.mouse_position());
        if view.maximum > 0. && (self.dragging || hover || self.options.always) {
            let (key, color) = if self.dragging {
                ("minimapSlider.activeBackground", 0xbfbfbf50)
            } else if hover {
                ("minimapSlider.hoverBackground", 0x99999950)
            } else {
                ("minimapSlider.background", 0x79797940)
            };
            let slider = Bounds::new(
                point(bounds.left(), bounds.top() + px(view.thumb as f32)),
                size(bounds.size.width, px(view.length as f32)),
            );
            window.paint_quad(fill(slider, rgba(theme::ink(cx, key, color, color))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_language_overrides_apply_to_each_editor_independently() {
        let mut settings = settings::Settings::default();
        let defaults = Options::read(&settings, None, "rust", None).unwrap();
        assert!(!defaults.left && !defaults.always && defaults.characters);
        assert_eq!(defaults.size, Size::Proportional);
        assert_eq!((defaults.columns, defaults.scale), (120, 1));
        assert_eq!(defaults.hiding, hiding::Hiding::Never);
        assert_eq!((defaults.look.size, defaults.look.spacing), (9., 1.));
        settings.user = json!({"editor.minimap.enabled":false,"[rust]":{
            "editor.minimap.enabled":true,"editor.minimap.size":"fill","editor.minimap.side":"left"
        }});
        settings.workspace = json!({"editor.minimap.renderCharacters":false,"editor.minimap.scale":99,
            "editor.minimap.maxColumn":999999,"editor.minimap.showSlider":"always",
            "editor.minimap.autohide":"scroll","editor.minimap.sectionHeaderFontSize":1});
        assert!(Options::read(&settings, None, "javascript", None).is_none());
        let rust = Options::read(&settings, None, "rust", None).unwrap();
        assert!(rust.left && rust.always && !rust.characters);
        assert_eq!(rust.size, Size::Fill);
        assert_eq!((rust.columns, rust.scale), (240, 3));
        assert_eq!((rust.hiding, rust.look.size), (hiding::Hiding::Still, 4.));
    }
}
