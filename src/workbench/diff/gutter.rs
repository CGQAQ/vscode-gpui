//! Buttons of extensions beside the changes of a comparison.
use super::*;
use crate::workbench::menus::{Beside, PlaceButton, Press};
use crate::workbench::view;
use gpui::{AnyElement, App, WeakEntity};
use gpui_kit::component::input::{Rope, RopeExt};
use serde_json::{Value, json};

const SIZE: f32 = 18.;
const GAP: f32 = 2.;
/// The rows with buttons that come with the mouse.
const ROW: &str = "diff-change";

#[derive(Default)]
pub(super) struct Gutter {
    /// The change with selected text. Then only this one has buttons.
    selected: Option<usize>,
    buttons: Vec<PlaceButton>,
    more: Option<Press>,
}

impl DiffEditor {
    /// The modified text and what is selected there. It can be an editor.
    fn modified_selection(&self, cx: &App) -> Option<(Rope, Vec<Range<usize>>)> {
        let editor = match self.right_on(Side::New) {
            Some(right) => &right.editor,
            None => &self.text(Side::New)?.editor,
        };
        let editor = editor.read(cx);
        let ranges = editor.selections().into_iter().map(|(range, _)| range);
        let ranges = ranges.filter(|range| !range.is_empty());
        Some((editor.text().clone(), ranges.collect()))
    }

    /// The first change with selected text on its right side.
    fn selected_change(&self, cx: &App) -> Option<usize> {
        let (text, selected) = self.modified_selection(cx)?;
        let line = |at| text.offset_to_point(at).row;
        let lines: Vec<_> = (selected.iter())
            .map(|range| line(range.start)..line(range.end) + 1)
            .collect();
        touched(&self.state.model(), &lines)
    }

    /// What the host needs to describe a change to a command.
    pub(in crate::workbench) fn beside(&self, at: &Beside, cx: &App) -> Option<Value> {
        let model = self.state.model();
        let (old, new) = model.changes.get(at.change)?.ranges();
        let selected = self.modified_selection(cx).filter(|_| at.selected);
        let selections = selected.map(|(text, ranges)| {
            let place = |at| {
                let place = text.offset_to_position(at);
                [place.line, place.character]
            };
            let ends = |range: Range<usize>| [place(range.start), place(range.end)];
            Vec::from_iter(ranges.into_iter().map(ends))
        });
        Some(json!({
            "texts":[model.old.text, model.new.text],
            "lines":[old.start, old.end, new.start, new.end],
            "selections":selections,
        }))
    }
}

fn touched(model: &Model, lines: &[Range<usize>]) -> Option<usize> {
    let mut changes = model.changes.iter();
    changes.position(|change| {
        let touches =
            |lines: &Range<usize>| lines.start < change.new.end && change.new.start < lines.end;
        lines.iter().any(touches)
    })
}

impl Workbench {
    pub(super) fn gutter(&self, diff: &DiffEditor, tab: &str, uri: &str, cx: &App) -> Gutter {
        if !self.fills_gutter() || !diff.state.options.get().gutter_menu {
            diff.state.tools.set(px(0.));
            return Gutter::default();
        }
        let selected = diff.selected_change(cx);
        let [changes, selections] = [false, true].map(|selects| {
            let (buttons, more) = self.beside_buttons(tab, uri, selects);
            Gutter {
                selected,
                buttons,
                more,
            }
        });
        // The text keeps its width when some of it is selected.
        let room = changes.width().max(selections.width());
        diff.state.tools.set(room);
        match selected {
            Some(_) => selections,
            None => changes,
        }
    }
}

impl Gutter {
    fn width(&self) -> Pixels {
        let count = self.buttons.len() + usize::from(self.more.is_some());
        px(count as f32 * (SIZE + GAP))
    }

    fn shows(&self, change: usize) -> bool {
        self.selected.is_none_or(|selected| selected == change)
            && !(self.buttons.is_empty() && self.more.is_none())
    }

    /// The first line of a change with the buttons beside the one that takes
    /// it back. The mouse shows those of the other changes.
    pub fn on_row(
        &self,
        line: Div,
        state: &State,
        (version, change): (u64, usize),
        (style, reverts): (Style, bool),
        owner: &WeakEntity<Workbench>,
        cx: &App,
    ) -> Div {
        if !self.shows(change) {
            return line;
        }
        let own = if reverts { SIZE + GAP } else { 0. };
        let is_current = state.current.get() == change;
        let place = div()
            .absolute()
            .top(px(1.))
            .flex()
            .gap(px(GAP))
            .map(|place| match style.layout {
                Layout::Split => {
                    let end = state.middle() - style.lanes - px(1. + own);
                    // An editor in the original leaves room for them.
                    place.left((end - self.width()).max(px(0.)))
                }
                Layout::Unified => place.right(px(16. + own)),
            })
            .when(!is_current && self.selected.is_none(), |place| {
                place.invisible().group_hover(ROW, |place| place.visible())
            });
        let at = Beside {
            version,
            change,
            selected: self.selected.is_some(),
        };
        let tools = self.buttons.iter().enumerate();
        let tools = tools.map(|(ix, button)| {
            let id = ("diff-gutter", change * 16 + ix);
            let art = button.art.clone().map(|art| view::toolbar_icon(art, cx));
            let press = button.enabled.then_some(&button.press);
            tool(id, &button.tooltip, art, press, &at, (style, owner))
        });
        let more = self.more.iter().map(|press| {
            let glyph = view::icon(icons::ELLIPSIS, 14., style.colors.text);
            let id = ("diff-gutter", change * 16 + 15);
            let glyph = Some(glyph.into_any_element());
            tool(
                id,
                "More Actions...",
                glyph,
                Some(press),
                &at,
                (style, owner),
            )
        });
        let tools: Vec<_> = tools.chain(more).collect();
        line.group(ROW).child(place.children(tools))
    }
}

fn tool(
    id: (&'static str, usize),
    title: &str,
    art: Option<AnyElement>,
    press: Option<&Press>,
    at: &Beside,
    (style, owner): (Style, &WeakEntity<Workbench>),
) -> gpui::Stateful<Div> {
    let button = toolbar::plain(id, title.to_owned(), SIZE, style.colors)
        .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
        .bg(rgb(style.colors.editor))
        .children(art);
    let Some(press) = press.cloned() else {
        return button.opacity(0.5).cursor_default();
    };
    let (at, owner) = (at.clone(), owner.clone());
    button.on_click(move |event, w, cx| {
        cx.stop_propagation();
        let held = event.modifiers();
        let _ = owner.update(cx, |app, cx| {
            app.press_place(&press, Some(&at), held, w, cx);
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_lines_find_their_change() {
        let Prepared(model) = Prepared::new("a\nb\nc\nd\n".into(), "a\nB\nc\nd\nx\ny\n".into());
        assert_eq!(touched(&model, &[]), None);
        assert_eq!(touched(&model, &[0..1, 2..4]), None);
        assert_eq!(touched(&model, &[0..2, 2..4]), Some(0));
        assert_eq!(touched(&model, &[0..1, 5..6]), Some(1));
        let gutter = Gutter {
            selected: Some(1),
            more: Some(Press::More(String::new())),
            ..Default::default()
        };
        assert!(gutter.shows(1) && !gutter.shows(0));
        assert!(!Gutter::default().shows(0));
    }
}
