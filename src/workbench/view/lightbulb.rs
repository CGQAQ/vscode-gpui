//! Draws the lightbulb where it covers no code.
use super::*;
use code_actions::{AUTO_KEY, Around, FIX, FIX_KEY, Spot};
use gpui::{AnyElement, App, AvailableSpace, Bounds, Pixels, canvas, point, size};
use gpui_kit::component::input::RopeExt;

const PLAIN: char = '\u{ea61}';
const PREFERRED: char = '\u{eb13}';
const WIDTH: f32 = 16.;

impl Workbench {
    /// Whether a breakpoint, the program, a test or an extension has a picture
    /// beside this row.
    fn has_picture(&self, editor: &Entity<EditorState>, path: &Path, row: usize, cx: &App) -> bool {
        let drawn = self.decorations.drawn(editor.entity_id(), cx);
        self.debug.marked_rows(path).contains(&row)
            || self.test_rows(editor.entity_id()).contains(&row)
            || drawn.is_some_and(|drawn| drawn.needs_lane(editor.read(cx).text(), &[row]))
    }

    /// Where the lightbulb goes in the window.
    fn lightbulb_bounds(&self, w: &mut Window, cx: &App) -> Option<Bounds<Pixels>> {
        let bulb = self.code_actions.bulb.as_ref()?;
        let doc = self.tabs.get(self.active).and_then(Tab::text)?;
        let editor = bulb.editor.read(cx);
        let text = editor.text();
        let cursor = text.offset_to_point(bulb.at.min(text.len()));
        let line = |row: usize| text.slice_line(row).to_string();
        let (_, letters) = self.look_of(&bulb.editor, doc.path.as_deref(), doc.language(), cx);
        let system = w.text_system();
        let face = system.resolve_font(&letters.font);
        let space = system.advance(face, letters.size, ' ').ok()?.width;
        let icons = self
            .settings
            .has_icon_column(doc.path.as_deref(), doc.language());
        let Spot {
            row,
            column,
            gutter,
        } = Around {
            row: cursor.row,
            column: cursor.column,
            count: text.lines_len(),
            line: &line,
            folded: &|row| editor.row_bounds(row).is_none(),
            taken: (doc.path.as_deref())
                .is_some_and(|path| self.has_picture(&bulb.editor, path, cursor.row, cx)),
            space: space.into(),
            tab: doc.indent.tab_size,
        }
        .spot()?;
        let height = editor.line_height()?;
        let area = editor.input_bounds();
        let corner = if gutter {
            // Without its column the gutter has no place for it.
            let top = editor.row_bounds(row).filter(|_| icons)?.top();
            point(area.left(), top)
        } else {
            let start = text.line_start_offset(row);
            let before: usize = line(row).chars().take(column).map(char::len_utf8).sum();
            let at = start + before;
            editor.range_to_bounds(&(at..at))?.origin
        };
        let middle = corner.y + height / 2.;
        let shown = middle > area.top() && middle < area.bottom();
        shown.then(|| Bounds::new(corner, size(px(WIDTH), height)))
    }

    fn lightbulb(&self, w: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bulb = self.code_actions.bulb.as_ref()?;
        let (glyph, key, dark, light) = if bulb.preferred {
            (
                PREFERRED,
                "editorLightBulbAutoFix.foreground",
                0x75beff,
                0x007acc,
            )
        } else {
            (PLAIN, "editorLightBulb.foreground", 0xffcc00, 0xddb100)
        };
        let svg = icons::codicon(glyph)?;
        let color = theme::tint(cx, key, dark, light);
        let (id, keys, title) = if bulb.preferred {
            let title = "Show Code Actions. Preferred Quick Fix Available";
            (code_actions::AUTO, AUTO_KEY, title)
        } else {
            ("codeAction", FIX_KEY, "Show Code Actions")
        };
        let key = self.list_key(id, [keys].into_iter(), w, cx);
        let title = key.map_or(title.to_owned(), |key| format!("{title} ({key})"));
        let editor = bulb.editor.clone();
        let element = row()
            .id("lightbulb")
            .named(Role::Button, title.clone())
            .size_full()
            .justify_center()
            .occlude()
            .cursor_pointer()
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(icon(&svg, WIDTH, color))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    w.focus(&editor.focus_handle(cx), cx);
                    app.code_action(FIX, &json!({"lightbulb":true}), cx);
                }),
            );
        Some(element.into_any_element())
    }

    /// Place this over the editor.
    pub(in crate::workbench) fn lightbulb_layer(
        &self,
        state: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let bulb = self.code_actions.bulb.as_ref()?;
        if bulb.editor != *state {
            return None;
        }
        let owner = cx.entity();
        Some(
            canvas(
                move |_, w, cx| {
                    let place = owner.update(cx, |app, cx| app.lightbulb_bounds(w, cx))?;
                    let mut bulb = owner.update(cx, |app, cx| app.lightbulb(w, cx))?;
                    let space = place.size.map(AvailableSpace::Definite);
                    bulb.prepaint_as_root(place.origin, space, w, cx);
                    #[cfg(feature = "smoke")]
                    owner.read(cx).code_actions.place.set(Some(place));
                    Some(bulb)
                },
                |_, bulb: Option<AnyElement>, w, cx| {
                    if let Some(mut bulb) = bulb {
                        bulb.paint(w, cx);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_glyph() {
        assert!(icons::codicon(PLAIN).is_some() && icons::codicon(PREFERRED).is_some());
    }
}
