//! The picture and the name in a row of an extension's tree.
use super::{
    find_row::{Runs, mark_color},
    *,
};
use crate::workbench::list_commands::List;
use gpui::{AnyElement, App, HighlightStyle, StyledText};
use host::{TreeIcon, TreeRow};
use std::ops::Range;

/// Symbols without a color given by the extension have the usual one.
fn symbol(id: &str) -> Option<(&'static str, u32, u32)> {
    Some(match id.strip_prefix("symbol-")? {
        "class" => ("class", 0xee9d28, 0xd67e00),
        "method" => ("method", 0xb180d7, 0x652d90),
        "function" => ("function", 0xb180d7, 0x652d90),
        "constructor" => ("constructor", 0xb180d7, 0x652d90),
        "field" => ("field", 0x75beff, 0x007acc),
        "variable" => ("variable", 0x75beff, 0x007acc),
        "interface" => ("interface", 0x75beff, 0x007acc),
        "enum" => ("enumerator", 0xee9d28, 0xd67e00),
        "enum-member" => ("enumeratorMember", 0x75beff, 0x007acc),
        "event" => ("event", 0xee9d28, 0xd67e00),
        _ => return None,
    })
}

/// VS Code counts UTF-16 units, GPUI bytes. Ranges that don't fit are left out.
fn spans(text: &str, ranges: &[[usize; 2]]) -> Vec<Range<usize>> {
    let at = |units: usize| {
        let mut seen = 0;
        let mut ends = text.char_indices().map(|(at, c)| {
            let here = (seen, at);
            seen += c.len_utf16();
            here
        });
        let found = ends.find(|(before, _)| *before >= units);
        found.map_or(text.len(), |(_, at)| at)
    };
    let mut spans: Vec<Range<usize>> = Vec::new();
    for [start, end] in ranges {
        let span = at(*start)..at(*end);
        if span.start < span.end && spans.last().is_none_or(|last| last.end <= span.start) {
            spans.push(span);
        }
    }
    spans
}

/// The parts of a name that an extension sets apart.
fn highlights(item: &TreeRow, cx: &App) -> Runs {
    let style = HighlightStyle {
        color: Some(rgb(mark_color(cx)).into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let spans = spans(&item.label, &item.highlights).into_iter();
    spans.map(|span| (span, style)).collect()
}

/// The dim text after a name. It gives up its room before the name does.
pub(super) fn beside(text: String, cx: &App) -> Div {
    let dim = theme::palette(cx).dim;
    let mut text = div().text_color(rgb(dim)).truncate().child(text);
    text.style().flex_shrink = Some(1000.);
    text
}

/// The box in front of a row that somebody can check.
fn check_box(row: usize, item: &TreeRow, checked: bool, cx: &App) -> Stateful<Div> {
    let usual = if checked { "Checked" } else { "Unchecked" };
    let tip = item
        .box_tip
        .clone()
        .unwrap_or_else(|| say(usual).to_owned());
    let spoken = item.box_spoken.clone().unwrap_or_else(|| tip.clone());
    super::row()
        .id(("check", row))
        .named(Role::CheckBox, spoken)
        .aria_toggled(match checked {
            true => gpui::accesskit::Toggled::True,
            false => gpui::accesskit::Toggled::False,
        })
        .size(px(16.))
        .mr(px(3.))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(3.))
        .check_box(cx)
        .text_size(px(12.))
        .when(checked, |s| s.child("✓"))
        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
        .tooltip_show_delay(tip_delay::delay())
}

/// Whether an extension brings its own button for this.
pub(super) fn has_button(tree: &host::Tree, icon: &str) -> bool {
    let actions = tree.actions.first().map_or(&[][..], |menu| &menu.primary);
    (actions.iter()).any(|action| action.icon_id.as_deref() == Some(icon))
}

/// What the rows of one tree have in common.
#[derive(Clone, Copy)]
pub(super) struct Marks {
    /// The row with the keyboard.
    cursor: Option<usize>,
    /// Several selected rows are dragged together, and one is a file.
    file: bool,
}

impl Workbench {
    pub(super) fn tree_marks(&self, ix: usize, w: &Window) -> Marks {
        let (tree, _) = &self.trees[ix];
        let several = tree.selection.len() > 1 && !tree.drag_types.is_empty();
        let mut rows = tree.rows.iter();
        Marks {
            cursor: tree.at().filter(|_| self.focused_tree(w) == Some(ix)),
            file: several
                && rows.any(|row| row.resource.is_some() && tree.selection.contains(&row.handle)),
        }
    }

    pub(super) fn tree_item(
        &self,
        ix: usize,
        row: usize,
        marks: Marks,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let list = List::Tree(ix);
        let (tree, _) = &self.trees[ix];
        let item = &tree.rows[row];
        let event = |action: &str| json!({"type":"treeAction","action":action,"id":tree.id,"handle":item.handle,"version":tree.version});
        let [open, toggle, check] = ["open", "toggle", "check"].map(event);
        let selected = tree.selection.contains(&item.handle);
        let cursor = marks.cursor == Some(row) && (!selected || tree.selection.len() > 1);
        let arrow = match item.expanded {
            true => self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
            false => (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT),
        };
        // What an extension sets apart goes before the marks of a search.
        let runs = match item.highlights.is_empty() {
            true => self.found_runs(list, &item.label, cx),
            false => highlights(item, cx),
        };
        let name = StyledText::new(SharedString::from(item.label.clone())).with_highlights(runs);
        let branch = div().id(("branch", row)).w(px(16.)).flex_shrink_0();
        let branch = branch.when(item.branch, |s| {
            s.child(icon(arrow, 16., colors.sidebar_text))
                .on_click(cx.listener(move |app, event, w, cx| {
                    cx.stop_propagation();
                    if app.is_pinned(list, row) {
                        return app.fold_pinned(list, row, w, cx);
                    }
                    app.click_tree_item(toggle.clone(), event, cx);
                }))
        });
        list_row(row, selected, colors)
            .says(roles::tree_words(item))
            .branch(item.depth as usize, item.branch.then_some(item.expanded))
            .follows(marks.cursor == Some(row), self)
            .when(cursor, |s| {
                s.border_1().border_color(gpui::rgba(colors.row_line))
            })
            .pl(px(8. + self.indent_of(item.depth as usize)))
            .child(branch)
            .when_some(item.checked, |s, checked| {
                s.child(check_box(row, item, checked, cx).on_click(cx.listener(
                    move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.send(check.clone());
                    },
                )))
            })
            .children(self.tree_picture(item, cx))
            .child(div().truncate().child(name))
            .when_some(item.description.clone(), |s, text| {
                s.child(beside(text, cx))
            })
            .child(spacer())
            .when_some(item.resource.as_ref(), |s, path| {
                let held = selected && marks.cursor.is_some();
                self.mark_file(s, path, (In::Explorer, held), cx)
            })
            .map(|s| {
                if item.asks {
                    let ask = json!({"of":"tree","id":tree.id,"handle":item.handle});
                    return self.asked_tip(s, (list, row), ask, cx);
                }
                let text = item.tooltip.clone().unwrap_or_else(|| item.label.clone());
                let text = match &item.resource {
                    Some(path) => self.tip_with_marks(text, path),
                    None => text,
                };
                self.tip(s, (list, row), text, cx)
            })
            .map(|s| self.tree_row_actions(s, tree, row, cx))
            .map(|s| tree_drag::source(s, tree, item, marks.file, cx))
            .map(|s| tree_drag::target(s, tree, Some(item), cx))
            .map(|s| {
                clicks::both(s, cx, move |app, event, w, cx| {
                    if !app.takes_pinned(list, row, event, w, cx) {
                        app.click_tree_item(open.clone(), event, cx);
                    }
                })
            })
    }

    pub(super) fn tree_picture(&self, item: &TreeRow, cx: &App) -> Option<AnyElement> {
        let colors = theme::palette(cx);
        let look = item.icon.as_ref()?;
        let symbol = match look {
            TreeIcon::Glyph { id, .. } => symbol(id),
            _ => None,
        };
        let usual = symbol.map_or(colors.sidebar_text, |(key, dark, light)| {
            theme::tint(cx, &format!("symbolIcon.{key}Foreground"), dark, light)
        });
        self.item_picture(look, item.expanded, usual, colors.sidebar, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_of_the_extension_replaces_the_usual_one() {
        let tree = |icon: Option<&str>| -> host::Tree {
            let entry =
                json!({ "iconId": icon, "title": "Again", "group": "navigation", "visible": 0 });
            serde_json::from_value(json!({
                "id": "a", "title": "A", "version": 1, "dragTypes": [], "dropTypes": [], "rows": [],
                "actions": [{ "primary": [entry], "context": [] }],
            }))
            .unwrap()
        };
        assert!(has_button(&tree(Some("refresh")), "refresh"));
        assert!(!has_button(&tree(Some("add")), "refresh"));
        assert!(!has_button(&tree(None), "refresh"));
    }

    #[test]
    fn highlights_count_like_vs_code() {
        let text = "é😀 greet()";
        assert_eq!(spans(text, &[[4, 9]]).first(), Some(&(7..12)));
        assert_eq!(&text[7..12], "greet");
        assert_eq!(spans(text, &[[0, 1], [1, 3]]), [0..2, 2..6]);
        // Overlapping, reversed and too long ones.
        assert_eq!(
            spans(text, &[[0, 3], [1, 4], [5, 2], [9, 99]]),
            [0..6, 12..14]
        );
        assert!(spans("", &[[0, 1]]).is_empty());
    }

    #[test]
    fn symbols_have_usual_colors() {
        assert_eq!(symbol("symbol-enum").unwrap().0, "enumerator");
        assert!(symbol("symbol-file").is_none() && symbol("class").is_none());
    }
}
