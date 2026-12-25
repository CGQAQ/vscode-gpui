//! Tabs of the panel without room are in a menu at the end of the bar.
use super::*;
use gpui_kit::component::ActiveTheme as _;
use panel::Activate;
use parts::PanelTab;
use std::{cell::Cell, rc::Rc};

/// The room for the button that opens the menu.
const MORE: f32 = 26.;
pub(super) const BUTTON: &str = "panel-more-tabs";

#[derive(Default)]
pub(in crate::workbench) struct Strip {
    /// How wide the panel is.
    width: f32,
    /// How wide the bar was when it was drawn last.
    room: Rc<Cell<f32>>,
    /// The tabs and what each one needs.
    tabs: Vec<(PanelTab, f32)>,
}

/// Which of these sizes fit. The active one stays, others leave from the end.
fn fit(sizes: &[f32], active: Option<usize>, limit: f32, more: f32) -> Vec<usize> {
    let mut size = 0.;
    let mut shown: Vec<_> = (0..sizes.len())
        .take_while(|ix| {
            let next = size + sizes[*ix];
            let fits = next <= limit;
            size = if fits { next } else { size };
            fits
        })
        .collect();
    if let Some(active) = active.filter(|active| !shown.contains(active)) {
        size += sizes[active];
        shown.push(active);
    }
    if shown.len() < sizes.len() {
        size += more;
    }
    while size > limit
        && let Some(last) = shown.pop()
    {
        let before = (Some(last) == active).then(|| shown.pop()).flatten();
        size -= sizes[before.unwrap_or(last)];
        shown.extend(before.map(|_| last));
    }
    shown
}

impl Strip {
    pub fn panel_width(&self) -> f32 {
        self.width
    }
}

impl Workbench {
    pub(super) fn tab_gap(&self) -> f32 {
        if self.panel_labels() { 22. } else { 10. }
    }

    /// Measure the names of the tabs before they are drawn.
    pub(super) fn sync_strip(&mut self, w: &Window, cx: &gpui::App) {
        if !self.bottom_visible {
            return;
        }
        let names = self.panel_labels();
        let gap = self.tab_gap();
        let font = gpui::font(cx.theme().font_family.clone());
        let wide = |text: String, size: f32| {
            let run = gpui::TextRun {
                len: text.len(),
                font: font.clone(),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = (w.text_system()).shape_line(text.into(), px(size), &[run], None);
            f32::from(line.width()).ceil()
        };
        let tabs = self.panel_containers().into_iter().map(|tab| {
            let own = match names {
                true => wide(cards::heading(&self.panel_tab_name(&tab)), 11.),
                false => 24.,
            };
            let badge = self.panel_tab_badge(&tab).map_or(0., |count| {
                (wide(badge_label(count), 10.) + 8.).clamp(16., 40.) + 6.
            });
            let busy = tab == PanelTab::Own(Bottom::Tasks) && self.tasks.busy();
            (tab, own + badge + gap + if busy { 14. } else { 0. })
        });
        let tabs = tabs.collect();
        let gaps = self.card(parts::Part::Panel).map_or(0., |card| {
            let gpui::Edges { left, right, .. } = card.margins;
            left + right + card.lines.left + card.lines.right
        });
        let width = self.panel_layout(w).panel[0] - gaps;
        let strip = &mut self.view_locations.panes.strip;
        (strip.tabs, strip.width) = (tabs, width);
    }

    /// The tabs with room, and those without.
    pub(in crate::workbench) fn strip_tabs(&self) -> [Vec<PanelTab>; 2] {
        let Strip { room, tabs, .. } = &self.view_locations.panes.strip;
        let shown = self.shown_panel_tab();
        let active = tabs.iter().position(|(tab, _)| *tab == shown);
        let sizes: Vec<_> = tabs.iter().map(|(_, size)| *size).collect();
        let gap = self.tab_gap();
        // Nothing was drawn yet.
        let limit = match room.get() {
            0. => f32::INFINITY,
            room => room + gap,
        };
        let fits = fit(&sizes, active, limit, MORE + gap);
        let name = |ix: usize| tabs[ix].0.clone();
        let rest = (0..tabs.len()).filter(|ix| !fits.contains(ix)).map(name);
        [fits.iter().copied().map(name).collect(), rest.collect()]
    }

    /// Notice how much room the tabs have.
    pub(super) fn strip_room(&self) -> gpui::AnyElement {
        let room = self.view_locations.panes.strip.room.clone();
        gpui::canvas(
            move |bounds, w, _| {
                let width = f32::from(bounds.size.width);
                if room.replace(width) != width {
                    w.on_next_frame(|w, _| w.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    pub(super) fn strip_menu(&self) -> NativeMenu {
        let shown = self.shown_panel_tab();
        let [_, rest] = self.strip_tabs();
        rest.into_iter().fold(NativeMenu::new(), |menu, tab| {
            let name = self.panel_tab_name(&tab);
            let name = match self.panel_tab_badge(&tab) {
                Some(count) => format!("{name} ({count})"),
                None => name,
            };
            menu.menu_with_check(name, tab == shown, Box::new(Activate(tab)))
        })
    }

    pub(super) fn strip_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let marked = self.parts.links.bar == Some(Side::Panel)
            && self.parts.tabs.at.as_deref() == Some(BUTTON);
        tool_button(BUTTON, "Additional Views", cx)
            .child(icon(glyph, 16., theme::palette(cx).icon))
            .when(marked, |s| s.relative().child(self.parts.links.mark()))
            .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                app.strip_menu().show(event.position(), w, cx);
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_leave_from_the_end_but_the_active_one_stays() {
        let sizes = [50., 60., 70., 80.];
        let fit = |active, limit| fit(&sizes, active, limit, 20.);
        assert_eq!(fit(Some(0), 260.), [0, 1, 2, 3]);
        assert_eq!(fit(Some(0), 259.), [0, 1, 2]);
        // The button needs room, too.
        assert_eq!(fit(Some(0), 199.), [0, 1]);
        assert_eq!(fit(Some(3), 259.), [0, 1, 3]);
        assert_eq!(fit(Some(3), 150.), [0, 3]);
        assert_eq!(fit(Some(3), 110.), [3]);
        assert_eq!(fit(Some(3), 90.), [0; 0]);
        assert_eq!(fit(None, 0.), [0; 0]);
    }
}
