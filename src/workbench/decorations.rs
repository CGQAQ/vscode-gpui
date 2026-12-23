//! Extension decorations use separate GPUI collections from breakpoints and diagnostics.
use super::{Document, EditorState, Pos, Tab, Workbench, document, theme};
use gpui::{
    App, Context, Entity, FontStyle, FontWeight, HighlightStyle, Hsla, StrikethroughStyle,
    UnderlineStyle, WeakEntity, px, rgba,
};
use gpui_kit::component::input::{
    GutterDecoration, GutterDecorationCollection, LineDecoration, LineDecorationCollection,
    LineDecorationProvider, OverviewRulerDecoration, OverviewRulerDecorationCollection, Rope,
    RopeExt, TextDecoration, TextDecorationCollection,
};
use serde::Deserialize;
use std::{collections::BTreeMap, ops::Range, path::PathBuf, rc::Rc};

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Update {
    Register {
        key: String,
        whole: bool,
        dark: Style,
        light: Style,
    },
    Set {
        tab_id: Option<String>,
        key: String,
        path: PathBuf,
        version: u64,
        ranges: Vec<[usize; 4]>,
    },
    Dispose {
        key: String,
    },
    Clear {
        tab_id: Option<String>,
        path: PathBuf,
    },
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Style {
    background: Option<String>,
    foreground: Option<String>,
    overview: Option<String>,
    gutter: bool,
    underline: bool,
    wavy: bool,
    strike: bool,
    italic: bool,
    bold: bool,
}

pub(super) fn color(value: &str, theme: Option<&theme::ColorTheme>) -> Option<Hsla> {
    let value = theme
        .and_then(|t| t.colors.get(value))
        .map_or(value, String::as_str);
    let value = match value {
        "diffEditor.insertedLineBackground" | "diffEditor.insertedTextBackground" => "#2ea04338",
        "diffEditor.removedLineBackground" | "diffEditor.removedTextBackground" => "#f8514938",
        "editorGutter.addedBackground" | "gitDecoration.addedResourceForeground" => "#3fb950",
        "editorGutter.deletedBackground" | "gitDecoration.deletedResourceForeground" => "#f85149",
        "editorGutter.modifiedBackground" | "editorInfo.foreground" => "#3794ff",
        "editorWarning.foreground" => "#cca700",
        "editorError.foreground" => "#f14c4c",
        "editor.selectionBackground" | "editor.rangeHighlightBackground" => "#3794ff40",
        _ => value,
    };
    let hex = value.strip_prefix('#')?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(rgba((n << 8) | 255).into()),
        8 => Some(rgba(n).into()),
        _ => None,
    }
}

fn bytes(
    [line, character, last, end]: [usize; 4],
    text: &Rope,
    whole: bool,
) -> Option<Range<usize>> {
    if line >= text.lines_len() || (line, character) > (last, end) {
        return None;
    }
    if whole {
        return Some(
            text.line_start_offset(line)..text.line_end_offset(last.min(text.lines_len() - 1)),
        );
    }
    Some(
        Pos { line, character }.byte(text)..Pos {
            line: last,
            character: end,
        }
        .byte(text),
    )
}

// Keep disjoint intervals rather than expanding a large selection to one object per line.
pub(super) struct Bands {
    rows: Vec<Range<usize>>,
    color: Hsla,
}

impl Bands {
    pub(super) fn lines(rows: Range<usize>, color: Hsla) -> Self {
        Self {
            rows: vec![rows],
            color,
        }
    }

    fn new(text: &Rope, ranges: &[Range<usize>], color: Hsla) -> Self {
        let mut rows: Vec<_> = ranges
            .iter()
            .map(|range| {
                text.offset_to_point(range.start).row..text.offset_to_point(range.end).row + 1
            })
            .collect();
        rows.sort_unstable_by_key(|r| r.start);
        rows.dedup_by(|next, previous| {
            if next.start > previous.end {
                return false;
            }
            previous.end = previous.end.max(next.end);
            true
        });
        Self { rows, color }
    }
}

impl LineDecorationProvider for Bands {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        let first = self.rows.partition_point(|r| r.end <= rows.start);
        self.rows[first..]
            .iter()
            .take_while(|r| r.start < rows.end)
            .flat_map(|r| r.start.max(rows.start)..r.end.min(rows.end))
            .map(|row| LineDecoration::new(row).with_background(self.color))
            .collect()
    }
}

struct Kind {
    whole: bool,
    dark: Style,
    light: Style,
}

#[derive(Default)]
struct Layer {
    text: Option<TextDecorationCollection>,
    gutter: Option<GutterDecorationCollection>,
    ruler: Option<OverviewRulerDecorationCollection>,
    lines: Option<(LineDecorationCollection, Hsla)>,
}

impl Layer {
    fn ranges(&self, cx: &App) -> Vec<Range<usize>> {
        if let Some(ruler) = &self.ruler {
            ruler.get_ranges(cx)
        } else if let Some(gutter) = &self.gutter {
            gutter.get_ranges(cx)
        } else {
            self.text
                .as_ref()
                .map(|t| t.get_ranges(cx))
                .unwrap_or_default()
        }
    }
}

/// The decorated ranges by kind.
pub(super) type Marks = Vec<(String, Vec<Range<usize>>)>;

#[derive(Default)]
pub(super) struct Decorations {
    kinds: BTreeMap<String, Kind>,
    editors: BTreeMap<WeakEntity<EditorState>, EditorLayers>,
}

#[derive(Default)]
struct EditorLayers {
    tab_id: String,
    path: PathBuf,
    layers: BTreeMap<String, Layer>,
    // Text collections have clear() but no dispose(). Reuse them across editor switches.
    spare: Vec<TextDecorationCollection>,
}

impl Decorations {
    pub(super) fn clear(&mut self, cx: &mut App) {
        self.editors.retain(|editor, layers| {
            layers.reset(cx);
            editor.is_upgradable()
        });
        self.kinds.clear();
    }

    #[cfg(feature = "smoke")]
    pub(super) fn active_layers(&self) -> usize {
        self.editors
            .values()
            .map(|editor| editor.layers.len())
            .sum()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn ranges(
        &self,
        editor: &Entity<EditorState>,
        key: &str,
        cx: &App,
    ) -> Vec<Range<usize>> {
        self.editors
            .get(&editor.downgrade())
            .and_then(|owner| owner.layers.get(key))
            .map(|layer| layer.ranges(cx))
            .unwrap_or_default()
    }

    pub(super) fn edited(&self, doc: &Document, cx: &mut App) {
        self.edited_view(&doc.editor, cx);
    }

    pub(super) fn edited_view(&self, editor: &Entity<EditorState>, cx: &mut App) {
        let Some(owner) = self.editors.get(&editor.downgrade()) else {
            return;
        };
        // GPUI tracks byte ranges through edits. Only whole-row providers need a fresh index.
        for layer in owner.layers.values() {
            if let Some((lines, color)) = &layer.lines {
                let bands = Bands::new(editor.read(cx).text(), &layer.ranges(cx), *color);
                lines.set_provider(Rc::new(bands), cx);
            }
        }
    }

    /// What extensions have decorated in an editor.
    pub(super) fn marks(&self, editor: &Entity<EditorState>, cx: &App) -> Marks {
        let owner = self.editors.get(&editor.downgrade());
        let layers = owner.into_iter().flat_map(|owner| &owner.layers);
        layers
            .map(|(key, layer)| (key.clone(), layer.ranges(cx)))
            .collect()
    }

    /// Decorate the same text again. GPUI clips what one of its edits covers.
    pub(super) fn follow(
        &mut self,
        editor: &Entity<EditorState>,
        marks: Marks,
        edits: &document::Tracked,
        themes: &[theme::ColorTheme],
        cx: &mut App,
    ) {
        let Some(owner) = self.editors.get_mut(&editor.downgrade()) else {
            return;
        };
        for (key, ranges) in marks {
            let ranges = ranges
                .iter()
                .map(|range| (range, edits.mark(range)))
                .filter(|(old, new)| old.is_empty() || !new.is_empty())
                .map(|(_, new)| new)
                .collect::<Vec<_>>();
            let kept = owner.layers.get(&key).map(|layer| layer.ranges(cx));
            if kept.unwrap_or_default() != ranges {
                owner.paint(editor, key.clone(), &self.kinds[&key], ranges, themes, cx);
            }
        }
    }

    pub(super) fn exchange_views(
        &mut self,
        first: &Entity<EditorState>,
        second: &Entity<EditorState>,
        themes: &[theme::ColorTheme],
        cx: &mut App,
    ) {
        if first == second {
            return;
        }
        // GPUI collections belong to their creating editor. Capture the
        // tracked ranges of both tabs before painting either destination,
        // leaving cleared text collections in each entity's own spare pool.
        let [a, b] = [first, second].map(|editor| {
            let owner = self.editors.get_mut(&editor.downgrade())?;
            if owner.layers.is_empty() {
                return None;
            }
            let marks = owner
                .layers
                .iter()
                .map(|(key, layer)| (key.clone(), layer.ranges(cx)))
                .collect::<Vec<_>>();
            owner.reset(cx);
            Some((
                std::mem::take(&mut owner.tab_id),
                std::mem::take(&mut owner.path),
                marks,
            ))
        });
        for (editor, snapshot) in [(first, b), (second, a)] {
            let Some((tab_id, path, marks)) = snapshot else {
                continue;
            };
            let owner = self.editors.entry(editor.downgrade()).or_default();
            owner.tab_id = tab_id;
            owner.path = path;
            for (key, ranges) in marks {
                let kind = &self.kinds[&key];
                owner.paint(editor, key, kind, ranges, themes, cx);
            }
        }
    }

    fn remove_type(&mut self, key: &str, cx: &mut App) {
        self.kinds.remove(key);
        for editor in self.editors.values_mut() {
            editor.remove(key, cx);
        }
    }
}

impl EditorLayers {
    fn matches(&self, path: &std::path::Path, tab_id: Option<&str>) -> bool {
        self.path == path && tab_id.is_none_or(|id| self.tab_id == id)
    }

    fn remove(&mut self, key: &str, cx: &mut App) {
        let Some(layer) = self.layers.remove(key) else {
            return;
        };
        if let Some((lines, _)) = layer.lines {
            lines.dispose(cx);
        }
        if let Some(gutter) = layer.gutter {
            gutter.dispose(cx);
        }
        if let Some(ruler) = layer.ruler {
            ruler.dispose(cx);
        }
        if let Some(text) = layer.text {
            text.clear(cx);
            self.spare.push(text);
        }
    }

    fn reset(&mut self, cx: &mut App) {
        for key in self.layers.keys().cloned().collect::<Vec<_>>() {
            self.remove(&key, cx);
        }
    }

    fn paint(
        &mut self,
        editor: &Entity<EditorState>,
        key: String,
        kind: &Kind,
        ranges: Vec<Range<usize>>,
        themes: &[theme::ColorTheme],
        cx: &mut App,
    ) {
        self.remove(&key, cx);
        if ranges.is_empty() {
            return;
        }
        let active = cx.global::<theme::Active>();
        let current = themes.iter().find(|t| t.id == active.id);
        let style = if matches!(active.kind.as_str(), "light" | "hcLight") {
            &kind.light
        } else {
            &kind.dark
        };
        let resolve = |v: &String| color(v, current);
        let foreground = style.foreground.as_ref().and_then(resolve);
        let background = style.background.as_ref().and_then(resolve);
        let overview = style.overview.as_ref().and_then(resolve);
        let highlight = HighlightStyle {
            color: foreground,
            background_color: if kind.whole { None } else { background },
            font_weight: style.bold.then_some(FontWeight::BOLD),
            font_style: style.italic.then_some(FontStyle::Italic),
            underline: style.underline.then_some(UnderlineStyle {
                thickness: px(1.),
                color: foreground,
                wavy: style.wavy,
            }),
            strikethrough: style.strike.then_some(StrikethroughStyle {
                thickness: px(1.),
                color: foreground,
            }),
            ..Default::default()
        };
        let mut layer = Layer::default();
        if highlight != HighlightStyle::default() {
            let marks = ranges
                .iter()
                .cloned()
                .map(|r| TextDecoration::new(r, highlight))
                .collect();
            layer.text = Some(if let Some(text) = self.spare.pop() {
                text.set(marks, cx);
                text
            } else {
                editor.update(cx, |s, cx| s.create_decorations_collection(marks, cx))
            });
        }
        editor.update(cx, |s, cx| {
            if style.gutter {
                // Never fetch the extension's icon URI. The native gutter has a color strip.
                let color = overview
                    .or(foreground)
                    .unwrap_or_else(|| gpui::rgb(theme::palette(cx).accent).into());
                let marks = ranges
                    .iter()
                    .cloned()
                    .map(|r| GutterDecoration::new(r).with_color(color))
                    .collect();
                layer.gutter = Some(s.create_gutter_decorations_collection(marks, cx));
            }
            if kind.whole
                && let Some(color) = background
            {
                let bands = Bands::new(s.text(), &ranges, color);
                layer.lines = Some((
                    s.create_line_decorations_collection(Rc::new(bands), cx),
                    color,
                ));
            }
            // Unlike text highlights, ruler ranges keep empty lines and track edits.
            // A transparent ruler acts as an anchor for otherwise untracked row bands.
            if overview.is_some()
                || (!style.gutter && (layer.lines.is_some() || layer.text.is_none()))
            {
                let color = overview.unwrap_or_else(|| rgba(0).into());
                let marks = ranges
                    .into_iter()
                    .map(|r| OverviewRulerDecoration::new(r).with_color(color))
                    .collect();
                layer.ruler = Some(s.create_overview_ruler_decorations_collection(marks, cx));
            }
        });
        self.layers.insert(key, layer);
    }
}

impl Workbench {
    pub(super) fn refresh_decorations(&mut self, cx: &mut Context<Self>) {
        for (handle, owner) in &mut self.decorations.editors {
            let Some(editor) = handle.upgrade() else {
                continue;
            };
            for key in owner.layers.keys().cloned().collect::<Vec<_>>() {
                let ranges = owner.layers[&key].ranges(cx);
                let kind = &self.decorations.kinds[&key];
                owner.paint(&editor, key, kind, ranges, &self.themes, cx);
            }
        }
    }

    pub(super) fn decorate(&mut self, update: Update, cx: &mut Context<Self>) {
        let decorations = &mut self.decorations;
        decorations
            .editors
            .retain(|editor, _| editor.is_upgradable());
        // A legacy path-only update must identify a single editor, including
        // when clearing marks on a tab that has just been hidden.
        if let Update::Set {
            path, tab_id: None, ..
        }
        | Update::Clear { path, tab_id: None } = &update
            && self
                .tabs
                .iter()
                .filter(|tab| tab.view_key() == Some(path.as_path()))
                .nth(1)
                .is_some()
        {
            return;
        }
        match update {
            Update::Register {
                key,
                whole,
                dark,
                light,
            } => {
                decorations.remove_type(&key, cx);
                decorations.kinds.insert(key, Kind { whole, dark, light });
            }
            Update::Dispose { key } => decorations.remove_type(&key, cx),
            Update::Clear { path, tab_id } => {
                for owner in decorations
                    .editors
                    .values_mut()
                    .filter(|e| e.matches(&path, tab_id.as_deref()))
                {
                    owner.reset(cx);
                }
            }
            Update::Set {
                tab_id,
                key,
                path,
                version,
                ranges,
            } => {
                // Clearing has no coordinates. A late clear after typing must still
                // remove this editor's old layer, even if the version has advanced.
                if ranges.is_empty() {
                    for owner in decorations
                        .editors
                        .values_mut()
                        .filter(|e| e.matches(&path, tab_id.as_deref()))
                    {
                        owner.remove(&key, cx);
                    }
                    return;
                }
                let Some(tab) = (0..self.groups.len())
                    .filter_map(|group| self.groups.selected(group))
                    .filter_map(|ix| self.tabs.get(ix))
                    .find(|tab| {
                        tab.view_key() == Some(path.as_path())
                            && tab_id.as_ref().is_none_or(|id| tab.tab_id() == *id)
                    })
                else {
                    return;
                };
                let (editor, current_version) = match tab {
                    Tab::Doc(doc) => (&doc.editor, doc.version),
                    Tab::Linked(view) => (&view.editor, view.version),
                    Tab::Virtual(doc) => (&doc.editor, doc.version),
                    _ => return,
                };
                if version != current_version {
                    return;
                }
                let Some(kind) = decorations.kinds.get(&key) else {
                    return;
                };
                let text = editor.read(cx).text();
                let marks = ranges
                    .into_iter()
                    .filter_map(|r| bytes(r, text, kind.whole))
                    .collect();
                let owner = decorations.editors.entry(editor.downgrade()).or_default();
                let view = tab.tab_id();
                if !owner.matches(&path, Some(&view)) {
                    owner.reset(cx);
                    owner.path = path;
                    owner.tab_id = view;
                }
                owner.paint(editor, key, kind, marks, &self.themes, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ranges_keep_utf16_columns_and_whole_lines_include_empty_rows() {
        let text = Rope::from("😀ab\n\nb\n");
        assert_eq!(bytes([0, 2, 0, 4], &text, false), Some(4..6));
        assert_eq!(bytes([0, 2, 0, 2], &text, true), Some(0..6));
        assert_eq!(bytes([1, 0, 1, 0], &text, true), Some(7..7));
        assert_eq!(bytes([2, 0, usize::MAX, 0], &text, true), Some(8..10));
        assert_eq!(bytes([4, 0, 5, 0], &text, false), None);
        assert_eq!(bytes([0, 4, 0, 2], &text, true), None);
        let bands = Bands::new(&text, &[8..9, 7..7, 7..7, 0..7], rgba(0).into());
        assert_eq!(bands.rows, vec![0..3]);
    }

    #[test]
    fn styles_deserialize_and_preserve_theme_colors_and_alpha() {
        let event: crate::host::Event = serde_json::from_value(json!({
            "type": "decorations", "update": {
                "kind": "register", "key": "a", "whole": true,
                "light": { "background": "diffEditor.insertedLineBackground" },
                "dark": { "gutter": true, "background": "#1e784033" }
            }
        }))
        .unwrap();
        let crate::host::Event::Decorations {
            update: Update::Register { dark, light, .. },
        } = event
        else {
            panic!("unexpected registration")
        };
        assert!(dark.gutter);
        assert_eq!(
            color(dark.background.as_deref().unwrap(), None),
            Some(rgba(0x1e784033).into())
        );
        let mut theme = theme::builtins().remove(0);
        let token = light.background.unwrap();
        theme.colors.insert(token.clone(), "#aa1122".into());
        assert_eq!(color(&token, Some(&theme)), Some(rgba(0xaa1122ff).into()));
        assert_eq!(color("url(https://invalid.example/image)", None), None);
    }
}
