//! Customize Layout: a list that stays open, so that each choice shows at once.
use super::*;
use picker::{Choice, Picker};
use quick_access::keys::{CENTER as QUICK_CENTER, TOP as QUICK_TOP};
use quick_input::matching::Query;
use view::menu_bar::{Mode, VISIBILITY};

struct Row {
    id: &'static str,
    title: &'static str,
    icon: char,
    group: &'static str,
    /// It shows or hides something. The others choose one of several places.
    toggles: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Mark {
    Shown,
    Hidden,
    Chosen,
}

fn rows(mac: bool, right: bool, cards: bool) -> Vec<Row> {
    let (left_bar, right_bar) = ('\u{ebf3}', '\u{ebf4}');
    let (primary, secondary, rail) = match right {
        true => (right_bar, left_bar, '\u{ebed}'),
        false => (left_bar, right_bar, '\u{ebec}'),
    };
    let shows = |id, title, icon| Row {
        id,
        title: say(title),
        icon,
        group: "Visibility",
        toggles: true,
    };
    let places = |group, id, title, icon| Row {
        id,
        title: say(title),
        icon,
        group,
        toggles: false,
    };
    let mut rows = vec![];
    if !mac {
        rows.push(shows(frame::MENU_BAR, "Menu Bar", '\u{ebf6}'));
    }
    let side = "Primary Side Bar Position";
    let quick = "Quick Input Position";
    rows.extend([
        shows(TOGGLE_ACTIVITY, "Activity Bar", rail),
        shows("sidebar", "Primary Side Bar", primary),
        shows("secondary", "Secondary Side Bar", secondary),
        shows("panel", "Panel", '\u{ebf2}'),
        shows(TOGGLE_STATUS, "Status Bar", '\u{ebf5}'),
        places(side, SIDE_LEFT, "Left", left_bar),
        places(side, SIDE_RIGHT, "Right", right_bar),
    ]);
    let icons = [
        (Alignment::Left, '\u{ebee}'),
        (Alignment::Right, '\u{ebf1}'),
        (Alignment::Center, '\u{ebef}'),
        (Alignment::Justify, '\u{ebf0}'),
    ];
    rows.extend(icons.into_iter().filter_map(|(alignment, icon)| {
        let mut menu = Alignment::MENU.into_iter();
        let (title, id, _) = menu.find(|entry| entry.2 == alignment)?;
        Some(places("Panel Alignment", id, title, icon))
    }));
    rows.extend([
        places(quick, QUICK_TOP, "Top", '\u{eaa1}'),
        places(quick, QUICK_CENTER, "Center", '\u{eabc}'),
    ]);
    if cards {
        let density = "Layout Density";
        rows.extend([
            places(density, cards::DEFAULT, "Default", '\u{eb73}'),
            places(density, cards::COMPACT, "Compact", '\u{eaf5}'),
        ]);
    }
    rows.extend([
        places("Modes", frame::FULL_SCREEN, "Full Screen", '\u{eb4c}'),
        places("Modes", zen::TOGGLE, "Zen Mode", '\u{ebf8}'),
        places("Modes", centered::TOGGLE, "Centered Layout", '\u{ebf7}'),
    ]);
    rows
}

/// The open list. Only the window knows whether it fills the screen.
#[derive(Default)]
pub(in crate::workbench) struct Menu {
    full_screen: bool,
}

impl Workbench {
    fn layout_rows(&self) -> Vec<Row> {
        rows(
            cfg!(target_os = "macos"),
            self.side_right(),
            self.is_modern(),
        )
    }

    pub(super) fn customize_layout(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu {
            full_screen: frame::screen::full(w),
        };
        self.pick(Picker::Layout(menu), w, cx);
    }

    /// Call this while drawing.
    pub(in crate::workbench) fn sync_customize(&mut self, w: &Window) {
        if let Some(Picker::Layout(menu)) = &mut self.picker {
            menu.full_screen = frame::screen::full(w);
        }
    }

    pub(in crate::workbench) fn filter_layout(&mut self, cx: &mut Context<Self>) -> bool {
        if !matches!(self.picker, Some(Picker::Layout(_))) {
            return false;
        }
        let query = Query::new(&self.query.read(cx).value());
        let chosen = self.choices.get(self.selected).map(|choice| choice.index);
        let mut group = "";
        let mut choices = vec![];
        for (index, row) in self.layout_rows().into_iter().enumerate() {
            let title = query.marks(row.title);
            let group_fits = || query.marks(row.group).map(|_| Default::default());
            let Some(marks) = title.or_else(group_fits) else {
                continue;
            };
            choices.push(Choice {
                index,
                title: row.title.to_owned(),
                glyph: Some(icons::drawn(row.icon)),
                marks,
                group: (group != row.group).then(|| row.group.into()),
                ..Default::default()
            });
            group = row.group;
        }
        let selected = chosen.and_then(|id| choices.iter().position(|row| row.index == id));
        self.choices = choices;
        self.selected = selected.unwrap_or(0);
        self.choice_scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    /// Run the command of a row and keep the list open.
    pub(in crate::workbench) fn choose_layout(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(self.picker, Some(Picker::Layout(_))) {
            return false;
        }
        let index = self.choices.get(ix).map(|choice| choice.index);
        let mut rows = self.layout_rows();
        if let Some(index) = index.filter(|index| *index < rows.len()) {
            self.selected = ix;
            self.run_behind(rows.swap_remove(index).id, w, cx);
            self.refresh_customize(w, cx);
        }
        true
    }

    /// A command closes any list. This one stays.
    fn run_behind(&mut self, id: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        let list = self.picker.take();
        self.command(&Cmd(id), w, cx);
        self.picker = list;
    }

    fn refresh_customize(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.filter_layout(cx);
        let query = self.query.focus_handle(cx);
        w.focus(&query, cx);
    }

    /// What the row says about the window as it is now.
    pub(in crate::workbench) fn layout_mark(&self, index: usize) -> Option<Mark> {
        let Some(Picker::Layout(menu)) = &self.picker else {
            return None;
        };
        let mut rows = self.layout_rows();
        let row = (index < rows.len()).then(|| rows.swap_remove(index))?;
        let active = match row.id {
            frame::MENU_BAR => matches!(self.menu_bar.mode, Mode::Classic | Mode::Visible),
            "sidebar" => self.sidebar_visible,
            "secondary" => self.secondary.visible,
            "panel" => self.bottom_visible,
            QUICK_TOP => !self.quick.stored.centered,
            QUICK_CENTER => self.quick.stored.centered,
            frame::FULL_SCREEN => menu.full_screen,
            zen::TOGGLE => self.zen_active(),
            centered::TOGGLE => self.centered.enabled,
            id => self.layout_checked(id),
        };
        match (row.toggles, active) {
            (true, true) => Some(Mark::Shown),
            (true, false) => Some(Mark::Hidden),
            (false, true) => Some(Mark::Chosen),
            (false, false) => None,
        }
    }

    /// Back to how the window is at first. What is open stays open.
    pub(in crate::workbench) fn restore_layout(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut usual = vec![
            (ACTIVITY, json!("default")),
            (SIDE, json!("left")),
            (STATUS, json!(true)),
            (panel_position::SETTING, json!("bottom")),
        ];
        if !cfg!(target_os = "macos") {
            usual.push((VISIBILITY, json!("classic")));
        }
        for (key, value) in usual {
            for workspace in [true, false] {
                let set = match workspace {
                    true => self.settings.workspace.get(key),
                    false => self.settings.mine(key),
                };
                if set.is_some_and(|set| *set != value) {
                    self.set_preference(workspace, key, value.clone(), cx);
                }
            }
        }
        self.align_panel(Alignment::Center, cx);
        self.run_behind(QUICK_TOP, w, cx);
        self.refresh_customize(w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_every_choice_and_follows_the_side_bar() {
        let list = rows(false, false, false);
        let titles: Vec<_> = list.iter().map(|row| (row.group, row.title)).collect();
        assert_eq!(titles.len(), 17);
        assert_eq!(titles[0], ("Visibility", "Menu Bar"));
        assert_eq!(titles[5], ("Visibility", "Status Bar"));
        assert_eq!(titles[8], ("Panel Alignment", "Left"));
        assert_eq!(titles[11], ("Panel Alignment", "Justify"));
        assert_eq!(titles[16], ("Modes", "Centered Layout"));
        assert_eq!(list.iter().filter(|row| row.toggles).count(), 6);
        assert_eq!(rows(true, false, false).len(), 16);
        let list = rows(false, false, true);
        assert_eq!(list.len(), 19);
        assert_eq!(list[15].group, "Layout Density");
        let icon = |right, id| {
            let rows = rows(false, right, false);
            rows.iter().find(|row| row.id == id).unwrap().icon
        };
        assert_eq!(icon(false, "sidebar"), icon(true, "secondary"));
        assert_ne!(icon(false, TOGGLE_ACTIVITY), icon(true, TOGGLE_ACTIVITY));
        // Every row runs a command and has a picture.
        for row in list {
            assert!(COMMANDS.iter().any(|entry| entry.0 == row.id), "{}", row.id);
            assert!(icons::codicon(row.icon).is_some(), "{}", row.title);
        }
    }
}
