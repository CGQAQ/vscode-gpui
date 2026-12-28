//! Editor title contributions share one visibility mask and one dispatch path
//! between the tab strip, drop-downs and More Actions.
use super::{items::Items, *};
use toolbars::Bar;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Action {
    Command(String),
    /// The same from the list of a button, which has it from now on.
    Chosen(String),
    Submenu(usize, String),
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct TitleCommand {
    tab: String,
    group: usize,
    resource: Option<PathBuf>,
    uri: Option<String>,
    action: Action,
}

#[derive(Clone)]
pub(in crate::workbench) enum TitleArt {
    Glyph(Vec<u8>),
    Images([std::sync::Arc<gpui::Image>; 2]),
}

pub(in crate::workbench) struct TitleButton {
    pub name: String,
    pub title: String,
    pub art: TitleArt,
    pub tooltip: String,
    pub enabled: bool,
    pub command: Choice<TitleCommand>,
    /// Opens the list of a button that runs a file.
    pub arrow: Option<TitleCommand>,
}

pub(super) fn visible(item: &MenuEntry, mask: u32) -> bool {
    item.visible & mask != 0
        && (item.id.is_some() || item.children.iter().any(|child| visible(child, mask)))
}

pub(super) fn enabled(item: &MenuEntry, mask: u32) -> bool {
    item.visible & mask != 0
        && if item.id.is_some() {
            item.enabled & mask != 0
        } else {
            item.children.iter().any(|child| enabled(child, mask))
        }
}

pub(super) fn art(item: &MenuEntry, theme: &file_icons::ProductIcons) -> Option<TitleArt> {
    let glyph = (item.icon_id.as_deref(), item.icon);
    art_of(item.id.as_deref(), glyph, theme)
}

/// The icon that a menu gives a command, or the one of the command itself.
pub(in crate::workbench) fn art_of(
    id: Option<&str>,
    (icon_id, icon): (Option<&str>, Option<char>),
    theme: &file_icons::ProductIcons,
) -> Option<TitleArt> {
    let svg = theme.glyph(icon_id, icon);
    svg.map(TitleArt::Glyph).or_else(|| {
        id.and_then(|id| theme.command(id))
            .cloned()
            .map(TitleArt::Images)
    })
}

pub(super) fn slots(width: f32, provider: bool) -> usize {
    // Keep at least 104px for tabs, 14px of toolbar padding, and the built-in
    // controls. Each action uses 23px plus a 3px gap. Code - OSS caps at nine.
    let fixed = if provider { 1 } else { 3 };
    (((width - 118.) / 26.) as usize)
        .saturating_sub(fixed)
        .min(9)
}

#[derive(Default)]
pub(super) struct Sections<'a> {
    pub primary: Vec<(&'a MenuEntry, TitleArt, Action)>,
    /// Hidden buttons. They are in `overflow` too.
    pub hidden: Vec<(&'a MenuEntry, Action)>,
    /// What has no button.
    pub overflow: Vec<&'a MenuEntry>,
}

/// What hides a button: its command, or the name of its menu.
pub(in crate::workbench) fn name(item: &MenuEntry) -> &str {
    item.id.as_deref().unwrap_or(&item.title)
}

pub(super) fn sections<'a>(
    entries: &'a [MenuEntry],
    mask: u32,
    limit: usize,
    theme: &file_icons::ProductIcons,
    held: bool,
    hides: impl Fn(&str) -> bool,
) -> Sections<'a> {
    let mut result = Sections::default();
    for (index, entry) in entries.iter().enumerate() {
        if !visible(entry, mask) {
            continue;
        }
        if entry.group == "navigation" {
            // The editor title inlines a navigation submenu with one visible action.
            let mut children = entry.children.iter().filter(|item| visible(item, mask));
            let item = match (children.next(), children.next()) {
                (Some(only), None) if only.id.is_some() => only,
                _ => entry,
            };
            if let Some(art) = art(item.shown(held, mask), theme) {
                let action = match &item.id {
                    Some(id) => Action::Command(id.clone()),
                    None => Action::Submenu(index, item.title.clone()),
                };
                if hides(name(item)) {
                    result.hidden.push((item, action));
                } else if result.primary.len() < limit {
                    result.primary.push((item, art, action));
                    continue;
                }
            }
        }
        result.overflow.push(entry);
    }
    result
}

impl Workbench {
    /// Other editors have an address of their own.
    fn title_file(&self) -> Option<&Path> {
        let book = || self.tabs.get(self.active)?.book()?.path.as_deref();
        self.active_path().or_else(book)
    }

    fn title_command(&self, action: Action) -> TitleCommand {
        TitleCommand {
            group: self.groups.focused(),
            tab: self.tabs[self.active].tab_id(),
            resource: self.title_file().map(Path::to_owned),
            uri: self.menu_uri().map(str::to_owned),
            action,
        }
    }

    /// The group above the others has a menu of its own.
    fn title_entries(&self) -> &[MenuEntry] {
        match self.contributions.state.as_ref() {
            Some(state) if self.groups.above_focused() => &state.modal,
            Some(state) => &state.title,
            None => &[],
        }
    }

    fn title_sections(&self, width: f32, mask: u32, cx: &App) -> Sections<'_> {
        if mask == 0
            || (self.active_path().is_none()
                && self.tabs.get(self.active).and_then(Tab::book).is_none()
                && self.menu_uri().is_none()
                && self.menu_panel().is_none()
                && self.active_merge().is_none())
        {
            return Sections::default();
        }
        let bar = self.toolbar(toolbars::EDITOR, cx);
        sections(
            self.title_entries(),
            mask,
            slots(
                width
                    - if self.groups.maximized() { 26. } else { 0. }
                    - if self.customize_menu().is_some() {
                        26.
                    } else {
                        0.
                    },
                !self.has_split_tools(),
            ),
            &self.product_icons,
            self.alt_held(),
            |name| bar.hides(name),
        )
    }

    /// Tell the toolbar which of these buttons are hidden.
    pub(in crate::workbench) fn note_hidden_title(
        &self,
        bar: &Bar,
        width: f32,
        focus: u16,
        cx: &App,
    ) {
        let mask = self.menu_mask(focus, cx);
        for (item, action) in self.title_sections(width, mask, cx).hidden {
            let run = Box::new(self.title_command(action));
            bar.note(name(item), item.title.clone(), Some(run));
        }
    }

    pub(in crate::workbench) fn editor_title_actions(
        &self,
        width: f32,
        focus: u16,
        cx: &App,
    ) -> Vec<TitleButton> {
        let mask = self.menu_mask(focus, cx);
        self.title_sections(width, mask, cx)
            .primary
            .into_iter()
            .map(|(item, art, action)| {
                let (shown, art, has_arrow) = self.face(item, art, mask);
                let shortcut = shown
                    .id
                    .as_deref()
                    .and_then(|id| self.contributions.shortcut(id, mask));
                let open = || enabled(item, mask).then(|| self.title_command(action.clone()));
                let command = match &shown.id {
                    Some(_) => {
                        let run = |id: &str| self.title_command(Action::Command(id.into()));
                        Choice::new(shown, mask, run)
                    }
                    None => Choice::only(open()),
                };
                TitleButton {
                    name: name(item).to_owned(),
                    title: item.title.clone(),
                    art,
                    tooltip: shown.hint(mask, shortcut),
                    enabled: command.enabled(self.alt_held()),
                    command,
                    arrow: has_arrow.then(open).flatten(),
                }
            })
            .collect()
    }

    fn title_menu<'a>(
        &self,
        entries: impl IntoIterator<Item = &'a MenuEntry>,
        mask: u32,
        act: fn(String) -> Action,
    ) -> NativeMenu {
        Contributions::build_menu(entries, mask, &self.title_maker(mask, act))
    }

    fn title_maker(
        &self,
        mask: u32,
        act: fn(String) -> Action,
    ) -> impl Fn(&MenuEntry, &str) -> (String, Box<dyn gpui::Action>) {
        move |item, id| {
            let label = match self.contributions.shortcut(id, mask) {
                Some(shortcut) => format!("{}    {}", item.title, shortcut),
                None => item.title.clone(),
            };
            let command = self.title_command(act(id.into()));
            (label, Box::new(command))
        }
    }

    /// Everything that the header of the box above the editors has.
    pub(in crate::workbench) fn modal_menu(&self, focus: u16, cx: &App) -> NativeMenu {
        let mask = self.menu_mask(focus, cx);
        let shown = self.title_sections(0., mask, cx).overflow;
        let mut menu = self.title_menu(shown, mask, Action::Command);
        if let Some((id, title)) = self.modal_switch() {
            menu = menu.menu(title, Box::new(Cmd(id)));
        }
        let size = match self.modal_maximized() {
            true => "Restore Modal Editor",
            false => "Maximize Modal Editor",
        };
        for (id, title) in [
            (modal::TO_MAIN, "Open Modal Editor in Main Window"),
            (modal::TO_WINDOW, "Open Modal Editor in New Window"),
            (modal::MAXIMIZE, size),
            (modal::CLOSE, "Close Modal Editor"),
        ] {
            if self.offers_modal(id) {
                menu = menu.menu(title, Box::new(Cmd(id)));
            }
        }
        menu
    }

    /// Entries of extensions that have no button.
    pub(super) fn title_overflow(&self, width: f32, mask: u32, items: &mut Items, cx: &App) {
        let shown = self.title_sections(width, mask, cx).overflow;
        items.contribute(shown, mask, &self.title_maker(mask, Action::Command));
    }

    pub(in crate::workbench) fn run_editor_title(
        &mut self,
        command: &TitleCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A native popup can outlive Save As, a group switch or a tab close.
        if self.tabs.get(self.active).is_none()
            || *command != self.title_command(command.action.clone())
        {
            return;
        }
        let mask = self.menu_mask(self.binding_focus(window, cx), cx);
        if mask == 0 {
            return;
        }
        if let Action::Chosen(id) = &command.action {
            self.set_last_run(Some(id.clone()));
            cx.notify();
        }
        match &command.action {
            Action::Command(id) | Action::Chosen(id) => {
                self.send(json!({
                    "type":"editorTitleCommand", "command":id, "groupId":command.group + 1,
                    "resource":command.resource, "resourceUri":command.uri, "panel":self.menu_panel(), "mask":mask
                }));
            }
            Action::Submenu(index, title) => {
                if let Some(item) = self.title_entries().get(*index)
                    && item.title == *title
                    && enabled(item, mask)
                {
                    let act = match item.split {
                        true => Action::Chosen,
                        false => Action::Command,
                    };
                    let menu = self.title_menu(&item.children, mask, act);
                    self.open_menu_of("editor-submenu", menu, window, cx);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> MenuEntry {
        MenuEntry {
            order: 0.,
            id: Some(id.into()),
            title: id.into(),
            group: "navigation".into(),
            icon_id: None,
            icon: Some('\u{ea6d}'),
            visible: u32::MAX,
            enabled: u32::MAX,
            children: vec![],
            split: false,
            alt: None,
        }
    }

    #[test]
    fn primary_uses_only_renderable_navigation_icons_and_leaves_overflow_in_order() {
        let mut entries = ["hidden", "plain", "disabled", "second", "extra", "other"].map(item);
        entries[0].visible = 2;
        entries[1].icon = None;
        entries[2].enabled = 2;
        entries[5].group = "other".into();
        let icons = file_icons::ProductIcons::default();
        let sections =
            |entries, mask, limit, icons| sections(entries, mask, limit, icons, false, |_| false);
        let compact = sections(&entries, 1, 2, &icons);
        assert_eq!(compact.primary.len(), 2);
        assert_eq!(compact.primary[0].0.title, "disabled");
        assert!(!enabled(compact.primary[0].0, 1));
        assert!(enabled(compact.primary[0].0, 2));
        assert_eq!(compact.primary[1].0.title, "second");
        assert_eq!(
            compact
                .overflow
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            ["plain", "extra", "other"]
        );
        assert_eq!(sections(&entries, 1, 0, &icons).overflow.len(), 5);
        assert_eq!(sections(&entries, 2, 9, &icons).primary.len(), 4);
        assert_eq!(slots(190., false), 0);
        assert_eq!(slots(190., true), 1);
        assert_eq!(slots(800., false), 9);
    }

    #[test]
    fn hidden_buttons_leave_their_place_to_others() {
        let mut entries = ["first", "second", "third"].map(item);
        entries[1].group = "other".into();
        let icons = file_icons::ProductIcons::default();
        let sections = sections(&entries, 1, 1, &icons, false, |name| name == "first");
        let names =
            |entries: &[&MenuEntry]| entries.iter().map(|e| e.title.clone()).collect::<Vec<_>>();
        assert_eq!(sections.primary[0].0.title, "third");
        assert_eq!(sections.hidden[0].0.title, "first");
        assert_eq!(names(&sections.overflow), ["first", "second"]);
    }

    #[test]
    fn navigation_submenus_inline_one_visible_command_and_drop_empty_groups() {
        let icons = file_icons::ProductIcons::default();
        let mut submenu = item("Tools");
        submenu.id = None;
        submenu.children = vec![item("first"), item("second")];
        submenu.children[0].visible = 3;
        submenu.children[1].visible = 2;
        let entries = [submenu];
        let sections =
            |entries, mask, limit, icons| sections(entries, mask, limit, icons, false, |_| false);
        assert_eq!(
            sections(&entries, 1, 1, &icons).primary[0].2,
            Action::Command("first".into())
        );
        assert_eq!(
            sections(&entries, 2, 1, &icons).primary[0].2,
            Action::Submenu(0, "Tools".into())
        );
        let empty = sections(&entries, 4, 1, &icons);
        assert!(empty.primary.is_empty() && empty.overflow.is_empty());
    }
}
