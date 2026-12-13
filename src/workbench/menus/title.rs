//! Editor title contributions share one visibility mask and one dispatch path
//! between the tab strip, drop-downs and More Actions.
use super::*;

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Command(String),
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
    pub art: TitleArt,
    pub tooltip: String,
    pub enabled: bool,
    pub command: TitleCommand,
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
    let svg = item
        .icon_id
        .as_deref()
        .and_then(|id| theme.lookup(id))
        .map(<[u8]>::to_vec)
        .or_else(|| item.icon.and_then(icons::codicon));
    svg.map(TitleArt::Glyph).or_else(|| {
        item.id
            .as_deref()
            .and_then(|id| theme.command(id))
            .cloned()
            .map(TitleArt::Images)
    })
}

fn slots(width: f32, provider: bool) -> usize {
    // Keep at least 104px for tabs, 14px of toolbar padding, and the built-in
    // controls. Each action uses 23px plus a 3px gap. Code - OSS caps at nine.
    let fixed = if provider { 1 } else { 3 };
    (((width - 118.) / 26.) as usize)
        .saturating_sub(fixed)
        .min(9)
}

#[derive(Default)]
struct Sections<'a> {
    primary: Vec<(&'a MenuEntry, TitleArt, Action)>,
    overflow: Vec<&'a MenuEntry>,
}

fn sections<'a>(
    entries: &'a [MenuEntry],
    mask: u32,
    limit: usize,
    theme: &file_icons::ProductIcons,
) -> Sections<'a> {
    let mut result = Sections::default();
    for (index, entry) in entries.iter().enumerate() {
        if !visible(entry, mask) {
            continue;
        }
        if result.primary.len() < limit && entry.group == "navigation" {
            // The editor title inlines a navigation submenu with one visible action.
            let mut children = entry.children.iter().filter(|item| visible(item, mask));
            let item = match (children.next(), children.next()) {
                (Some(only), None) if only.id.is_some() => only,
                _ => entry,
            };
            if let Some(art) = art(item, theme) {
                let action = match &item.id {
                    Some(id) => Action::Command(id.clone()),
                    None => Action::Submenu(index, item.title.clone()),
                };
                result.primary.push((item, art, action));
                continue;
            }
        }
        result.overflow.push(entry);
    }
    result
}

impl Workbench {
    fn title_command(&self, action: Action) -> TitleCommand {
        TitleCommand {
            group: self.groups.focused(),
            tab: self.tabs[self.active].tab_id(),
            resource: self.active_path().map(Path::to_owned),
            uri: self.menu_uri().map(str::to_owned),
            action,
        }
    }

    fn title_sections(&self, width: f32, mask: u32) -> Sections<'_> {
        if mask == 0
            || (self.active_path().is_none()
                && self.menu_uri().is_none()
                && self.menu_panel().is_none())
        {
            return Sections::default();
        }
        let Some(state) = self.contributions.state.as_ref() else {
            return Sections::default();
        };
        sections(
            &state.title,
            mask,
            slots(
                width - if self.groups.maximized() { 26. } else { 0. },
                self.menu_uri().is_some(),
            ),
            &self.product_icons,
        )
    }

    pub(in crate::workbench) fn editor_title_actions(
        &self,
        width: f32,
        focus: u16,
        cx: &App,
    ) -> Vec<TitleButton> {
        let mask = self.menu_mask(focus, cx);
        self.title_sections(width, mask)
            .primary
            .into_iter()
            .map(|(item, art, action)| {
                let shortcut = item
                    .id
                    .as_deref()
                    .and_then(|id| self.contributions.shortcut(id, mask));
                TitleButton {
                    art,
                    tooltip: match shortcut {
                        Some(label) => format!("{} ({label})", item.title),
                        None => item.title.clone(),
                    },
                    enabled: enabled(item, mask),
                    command: self.title_command(action),
                }
            })
            .collect()
    }

    fn title_menu<'a>(
        &self,
        entries: impl IntoIterator<Item = &'a MenuEntry>,
        mask: u32,
    ) -> NativeMenu {
        Contributions::build_menu(entries, mask, &|item, id| {
            let label = match self.contributions.shortcut(id, mask) {
                Some(shortcut) => format!("{}    {}", item.title, shortcut),
                None => item.title.clone(),
            };
            let command = self.title_command(Action::Command(id.into()));
            (label, Box::new(command))
        })
    }

    pub(super) fn title_overflow(&self, width: f32, mask: u32) -> NativeMenu {
        self.title_menu(self.title_sections(width, mask).overflow, mask)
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
        match &command.action {
            Action::Command(id) => {
                self.send(json!({
                    "type":"editorTitleCommand", "command":id, "groupId":command.group + 1,
                    "resource":command.resource, "resourceUri":command.uri, "panel":self.menu_panel(), "mask":mask
                }));
            }
            Action::Submenu(index, title) => {
                let item = self
                    .contributions
                    .state
                    .as_ref()
                    .and_then(|state| state.title.get(*index));
                if let Some(item) = item
                    && item.title == *title
                    && enabled(item, mask)
                {
                    self.title_menu(&item.children, mask)
                        .show(window.mouse_position(), window, cx);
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
            id: Some(id.into()),
            title: id.into(),
            group: "navigation".into(),
            icon_id: None,
            icon: Some('\u{ea6d}'),
            visible: u32::MAX,
            enabled: u32::MAX,
            children: vec![],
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
    fn navigation_submenus_inline_one_visible_command_and_drop_empty_groups() {
        let icons = file_icons::ProductIcons::default();
        let mut submenu = item("Tools");
        submenu.id = None;
        submenu.children = vec![item("first"), item("second")];
        submenu.children[0].visible = 3;
        submenu.children[1].visible = 2;
        let entries = [submenu];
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
