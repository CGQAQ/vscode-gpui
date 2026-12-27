//! The headings of a section stay at the top of a notebook while its cells
//! scroll below them.
use super::*;
use crate::host::Symbol;
use crate::workbench::menus::rows::RowMenu;
use crate::workbench::view::roles::Spoken as _;
use gpui::{Div, MouseButton, Role, ScrollEvent, Stateful, div, point, px, rgb};
use outline::{EXPAND, FOLD, RUN, SectionAction, entries};

pub(in crate::workbench) const TOGGLE: &str = "notebook.action.toggleNotebookStickyScroll";
pub(super) const ENABLED: &str = "notebook.stickyScroll.enabled";
const ROW: f32 = 22.;
/// How often a frame can move a cell that a command scrolled to.
const TRIES: u8 = 4;

#[derive(Default)]
pub(super) struct Sticky {
    /// Entries of the outline, from the outside in.
    pub(super) rows: Vec<usize>,
    /// A cell that must not end up below the rows.
    kept: Option<(usize, u8)>,
}

impl Sticky {
    pub(super) fn keep(&mut self, index: usize) {
        self.kept = Some((index, TRIES));
    }

    /// For another editor at the same place.
    pub(super) fn copy(&self) -> Self {
        Self {
            rows: self.rows.clone(),
            kept: None,
        }
    }
}

/// A cell in view, and where it starts and ends in the list.
#[derive(Clone, Copy)]
struct Place {
    cell: usize,
    top: f32,
    bottom: f32,
}

/// Which headings to show. `rows` of them cover the start of the list already,
/// and the list is as much further down.
fn headings(entries: &[Symbol], places: &[Place], scrolled: f32, rows: usize) -> Vec<usize> {
    let first = places.iter().position(|place| place.bottom > scrolled);
    let Some(first) = first else {
        return vec![];
    };
    let of = |place: &Place| entries::headings_of(entries, place.cell);
    if first == 0 {
        return match scrolled > ROW {
            true => of(&places[0]),
            false => vec![],
        };
    }
    let top = scrolled - rows as f32 * ROW;
    // The cell before the first one can be below the rows.
    for pair in places[first - 1..].windows(2) {
        let (mut here, there) = (of(&pair[0]), of(&pair[1]));
        let starts = |ix: &usize| entries::cell_at(&entries[*ix]).0 == pair[1].cell;
        if !there.last().is_some_and(starts) {
            continue;
        }
        let space = pair[1].top - top;
        let height = |path: &[usize]| path.len() as f32 * ROW;
        // The rows of a section go one by one when the next one comes.
        if height(&here) < space || (there.len() < here.len() && space >= height(&there)) {
            here.truncate((space / ROW) as usize);
            return here;
        }
        return there;
    }
    places.last().map(of).unwrap_or_default()
}

impl Notebook {
    /// Whether the rows changed. The text below them stays where it is.
    fn move_headings(&mut self, enabled: bool) -> bool {
        let old = self.sticky.rows.len();
        let offset = self.scroll.offset();
        let view = self.scroll.bounds();
        let hidden = self.hidden();
        let place = |cell: usize| {
            let bounds = self.scroll.bounds_for_item(cell)?;
            let top = f32::from(bounds.top() - view.top());
            let bottom = top + f32::from(bounds.size.height);
            Some(Place { cell, top, bottom })
        };
        let next = if enabled {
            let cells = (0..self.cells.len()).filter(|cell| !hidden.contains(cell));
            let places: Vec<_> = cells.filter_map(place).collect();
            headings(&self.outline.entries, &places, -f32::from(offset.y), old)
        } else {
            vec![]
        };
        let kept = self
            .sticky
            .kept
            .and_then(|(cell, tries)| Some((place(cell)?, tries)));
        self.sticky.kept = None;
        if next == self.sticky.rows {
            return false;
        }
        let change = (next.len() as f32 - old as f32) * ROW;
        let mut y = f32::from(offset.y) - change;
        if let Some((place, tries)) = kept.filter(|(_, tries)| *tries > 0) {
            if place.top + y < 0. {
                y = -place.top;
            }
            self.sticky.kept = Some((place.cell, tries - 1));
        }
        self.sticky.rows = next;
        self.scroll.set_offset(point(offset.x, px(y.min(0.))));
        true
    }

    pub(super) fn headings_view(&self, indented: bool, cx: &mut Context<Workbench>) -> Option<Div> {
        if self.sticky.rows.is_empty() {
            return None;
        }
        let colors = crate::theme::palette(cx);
        let entries = &self.outline.entries;
        let rows = self.sticky.rows.iter().filter_map(|ix| entries.get(*ix));
        let rows = rows.enumerate().map(|(row, entry)| {
            let index = entries::cell_at(entry).0;
            let handle = self.cells.get(index).map_or(0, |cell| cell.handle);
            let folded = self.section(index).map(|(_, folded)| folded);
            let turn = SectionAction(
                self.id.clone(),
                handle,
                match folded {
                    Some(true) => EXPAND,
                    _ => FOLD,
                },
            );
            let (glyph, turns) = match folded {
                Some(true) => (icons::CHEVRON_RIGHT, "Expand"),
                _ => (icons::CHEVRON_DOWN, "Collapse"),
            };
            let run = SectionAction(self.id.clone(), handle, RUN);
            let (id, to) = (self.id.clone(), entry.clone());
            let show = {
                let (id, to) = (id.clone(), to.clone());
                cx.listener(move |app, _, w, cx| app.show_entry(&id, &to, true, w, cx))
            };
            let arrow = div()
                .id(("sticky-fold", row))
                .named(Role::Button, turns)
                .cursor_pointer()
                .child(
                    gpui::svg()
                        .data(glyph)
                        .size(px(16.))
                        .text_color(rgb(colors.text)),
                )
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.section_action(&turn, w, cx);
                    app.show_entry(&id, &to, true, w, cx);
                }));
            let row: Stateful<Div> = parts::row()
                .id(("sticky-heading", row))
                .h(px(ROW))
                .px(px(12.))
                .gap(px(6.))
                .when(indented, |s| s.pl(px(12. + 10. * entry.depth as f32)))
                .hover(|s| s.hovered(colors))
                .child(arrow)
                .child(
                    div()
                        .id("name")
                        .role(Role::Link)
                        .says(entry.name.clone())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .cursor_pointer()
                        .child(entry.name.clone())
                        .on_click(show),
                );
            row.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let run = run.clone();
                    let menu = RowMenu::new("NotebookStickyScrollContext");
                    let menu = menu.act(move |id| match id {
                        RUN => Some(Box::new(run.clone())),
                        _ => Some(Box::new(Cmd(id))),
                    });
                    app.plain_menu(menu).show(event.position, w, cx);
                }),
            )
        });
        let rows: Vec<_> = rows.collect();
        let scroll = self.scroll.clone();
        Some(
            div()
                .flex_shrink_0()
                .bg(rgb(colors.editor))
                .shadow_md()
                .on_scroll(cx.listener(move |_, event: &ScrollEvent, w, cx| {
                    let by = event.delta.pixel_delta(w.line_height()).y;
                    let offset = scroll.offset();
                    let y = (offset.y + by).clamp(-scroll.max_offset().y, px(0.));
                    scroll.set_offset(point(offset.x, y));
                    cx.notify();
                }))
                .children(rows),
        )
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    pub(in crate::workbench) fn kept_headings(&self) -> Vec<String> {
        let entries = self.sticky.rows.iter().map(|ix| &self.outline.entries[*ix]);
        entries
            .map(|entry| format!("{}{}", " ".repeat(entry.depth), entry.name))
            .collect()
    }
}

impl Workbench {
    /// After a frame, when the places of the cells are known.
    pub(super) fn sync_headings(&mut self, view: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.notebook_view(view) else {
            return;
        };
        let Some(book) = self.tabs[ix].book_mut() else {
            return;
        };
        let enabled = self.settings.at(book.path.as_deref(), ENABLED, "") == true;
        if (enabled || !book.sticky.rows.is_empty()) && book.move_headings(enabled) {
            book.go_on();
            cx.defer_here(w, |_, _, cx| cx.notify());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells of 100 each, below 12 of space.
    fn sample() -> (Vec<Symbol>, Vec<Place>) {
        let texts = ["# One", "a", "## Two", "b", "### Three", "c", "# Four", "d"];
        let parts: Vec<_> = texts.iter().map(|text| entries::read(text)).collect();
        let places = (0..texts.len()).map(|cell| {
            let top = 12. + 100. * cell as f32;
            let bottom = top + 100.;
            Place { cell, top, bottom }
        });
        (entries::entries(parts.iter()), places.collect())
    }

    #[test]
    fn headings_of_the_first_cells_in_view_stay() {
        let (entries, places) = sample();
        let names = |scrolled: f32, rows| {
            let found = headings(&entries, &places, scrolled, rows);
            let names = found.iter().map(|ix| entries[*ix].name.as_str());
            names.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(names(0., 0), "");
        assert_eq!(names(22., 0), "");
        assert_eq!(names(23., 0), "One");
        assert_eq!(names(45., 1), "One");
        assert_eq!(names(150., 1), "One");
        // The heading of the next section comes near.
        assert_eq!(names(212. + 22., 1), "One Two");
        assert_eq!(names(320., 2), "One Two");
        assert_eq!(names(530., 3), "One Two Three");
        // Its own rows go one by one before a higher heading.
        assert_eq!(names(612. + 66. - 50., 3), "One Two");
        assert_eq!(names(612. + 44. - 30., 2), "One");
        assert_eq!(names(612. + 22. - 10., 1), "Four");
        assert_eq!(names(700., 1), "Four");
        assert_eq!(names(10_000., 1), "");
        assert!(headings(&entries, &[], 50., 0).is_empty());
    }

    /// Cells with their level and height, from `scripts/conform-parts.mjs`.
    #[test]
    fn headings_stay_as_in_vs_code() {
        let all: Value = serde_json::from_str(include_str!("cases/sticky.json")).unwrap();
        let mut wrong = vec![];
        for case in all["cases"].as_array().unwrap() {
            let number = |value: &Value| value.as_u64().unwrap() as usize;
            let cells = case["cells"].as_array().unwrap();
            let parts = cells.iter().map(|cell| match number(&cell[0]) {
                7 => entries::read("text"),
                level => entries::read(&format!("{} Title", "#".repeat(level))),
            });
            let parts: Vec<_> = parts.collect();
            let mut bottom = 0.;
            let places = cells.iter().enumerate().map(|(cell, size)| {
                let top = bottom;
                bottom += number(&size[1]) as f32;
                Place { cell, top, bottom }
            });
            let places: Vec<_> = places.collect();
            let entries = entries::entries(parts.iter());
            let [scrolled, rows] = ["scrolled", "rows"].map(|name| number(&case[name]));
            let own = headings(&entries, &places, scrolled as f32, rows);
            let own: Vec<_> = own
                .iter()
                .map(|ix| entries::cell_at(&entries[*ix]).0)
                .collect();
            if json!(own) != case["shown"] {
                wrong.push(format!("{case} app {own:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn text_above_the_first_heading_has_no_rows() {
        let parts = [entries::read("intro"), entries::read("# One")];
        let entries = entries::entries(parts.iter());
        let place = |cell, top, bottom| Place { cell, top, bottom };
        let places = [place(0, 12., 412.), place(1, 412., 512.)];
        assert!(headings(&entries, &places, 300., 0).is_empty());
        assert_eq!(headings(&entries, &places, 440., 0), [1]);
    }
}
