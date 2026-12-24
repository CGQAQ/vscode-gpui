//! Preserve the identity of each provider entry across a native menu popup.
//! TimelineItem handles can be reused by a provider on the next refresh.
use super::*;
use host::{MenuEntry, TimelineMenus};
use std::collections::BTreeSet;

#[derive(Default)]
pub(in crate::workbench) struct Selection {
    pub focus: Option<usize>,
    anchor: Option<usize>,
    indices: BTreeSet<usize>,
}

impl Selection {
    pub fn contains(&self, index: usize) -> bool {
        self.indices.contains(&index)
    }

    pub fn many(&self) -> bool {
        self.indices.len() > 1
    }

    /// Several rows become none. The second time the focus goes too.
    pub fn clear(&mut self) {
        let focus = self.focus.filter(|_| self.many());
        *self = Self {
            focus,
            ..Default::default()
        };
    }

    pub fn select(&mut self, index: usize, toggle: bool, range: bool) {
        if !toggle {
            self.indices.clear();
        }
        if range {
            let anchor = *self.anchor.get_or_insert(index);
            self.indices.extend(anchor.min(index)..=anchor.max(index));
        } else {
            self.anchor = Some(index);
            if !self.indices.insert(index) {
                self.indices.remove(&index);
            }
        }
        self.focus = Some(index);
    }

    /// The same selection when every row is somewhere else.
    pub(super) fn map(&self, place: impl Fn(&usize) -> Option<usize>) -> Self {
        Self {
            focus: self.focus.as_ref().and_then(&place),
            anchor: self.anchor.as_ref().and_then(&place),
            indices: self.indices.iter().filter_map(&place).collect(),
        }
    }

    pub(super) fn indices(&self) -> impl Iterator<Item = usize> {
        self.indices.iter().copied()
    }

    // Native Git rows count towards the selection size without exposing
    // anything from the repository to extensions.
    fn keys(&self, rows: &[Row]) -> Vec<Option<u64>> {
        self.indices
            .iter()
            .map(|&i| match rows.get(i) {
                Some(Row::Provider(item)) => Some(item.key),
                _ => None,
            })
            .collect()
    }
}

#[derive(PartialEq)]
pub(super) struct MenuContext {
    selection: Vec<Option<u64>>,
    pinned: bool,
    focused: bool,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct TimelineCommand {
    pub token: String,
    pub key: Option<u64>,
    pub id: String,
}

pub(in crate::workbench) struct Actions<'a> {
    pub primary: Vec<&'a MenuEntry>,
    pub context: Vec<&'a MenuEntry>,
    pub token: &'a str,
    key: Option<u64>,
}

impl Actions<'_> {
    pub fn command(&self, id: &str) -> TimelineCommand {
        TimelineCommand {
            token: self.token.to_owned(),
            key: self.key,
            id: id.to_owned(),
        }
    }
    pub fn menu(&self) -> NativeMenu {
        self.menu_after(NativeMenu::new())
    }

    /// The same below what the menu has already.
    pub fn menu_after(&self, menu: NativeMenu) -> NativeMenu {
        let entries = self.context.iter().copied();
        menus::Contributions::add_to_menu(menu, entries, 1, &|item, id| {
            (item.title.clone(), Box::new(self.command(id)))
        })
    }
}

impl TimelineMenus {
    fn entries(&self, key: Option<u64>) -> Option<&[MenuEntry]> {
        let table = match key {
            Some(key) => *self.rows.get(&key.to_string())?,
            None => 0,
        };
        self.tables.get(table).map(Vec::as_slice)
    }

    fn actions(&self, key: Option<u64>, width: f32) -> Option<Actions<'_>> {
        let entries = self.entries(key)?;
        let (group, reserved) = if key.is_some() {
            ("inline", 140.)
        } else {
            // The title keeps room for the button with more actions.
            ("navigation", 178.)
        };
        let slots = ((width - reserved) / 23.).clamp(0., 3.) as usize;
        let mut primary = Vec::new();
        let mut context = Vec::new();
        for item in entries {
            if item.visible & 1 == 0 {
                continue;
            }
            if item.group == group
                && item.id.is_some()
                && item.icon.is_some()
                && primary.len() < slots
            {
                primary.push(item);
            } else {
                context.push(item);
            }
        }
        if primary.is_empty() && context.is_empty() {
            return None;
        }
        Some(Actions {
            primary,
            context,
            token: &self.token,
            key,
        })
    }
}

impl Timeline {
    pub(in crate::workbench) fn receive_menus(&mut self, id: u64, menus: Box<TimelineMenus>) {
        if self.id == id && self.host && self.target.is_some() {
            self.menus = Some(menus);
        }
    }

    pub(in crate::workbench) fn actions(
        &self,
        key: Option<u64>,
        width: f32,
    ) -> Option<Actions<'_>> {
        self.menus.as_ref()?.actions(key, width)
    }
}

impl Workbench {
    pub(in crate::workbench) fn sync_timeline_context(&mut self, w: &Window) {
        let state = &mut self.timeline;
        if state.menus.is_none() {
            return;
        }
        let next = MenuContext {
            selection: state.selection.keys(&state.rows),
            pinned: state.pinned(),
            focused: state.focus.is_focused(w),
        };
        if state.context.as_ref() == Some(&next) {
            return;
        }
        let event = json!({"type":"timeline","op":"context","id":state.id,
            "selection":next.selection,"pinned":next.pinned,"focused":next.focused});
        state.context = Some(next);
        self.send(event);
    }

    pub(in crate::workbench) fn click_timeline_row(
        &mut self,
        version: u64,
        index: usize,
        event: &gpui::ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers();
        let toggle = self.click_adds(modifiers, cx);
        if !modifiers.shift && !toggle && self.click_opens(event) {
            return self.open_timeline_item(version, index, w, cx);
        }
        let state = &mut self.timeline;
        if state.version != version || index >= state.rows.len() {
            return;
        }
        state.selection.select(index, toggle, modifiers.shift);
        w.focus(&state.focus, cx);
        self.sync_timeline_context(w);
        cx.notify();
    }

    pub(in crate::workbench) fn run_timeline_menu(
        &mut self,
        action: &TimelineCommand,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) || self.timeline_target() != self.timeline.target {
            return;
        }
        self.sync_timeline_context(w);
        let state = &self.timeline;
        let Some(menus) = &state.menus else {
            return;
        };
        if menus.token != action.token
            || state.pinned() != menus.pinned
            || menus.selection != state.selection.keys(&state.rows)
            || menus.entries(action.key).is_none()
        {
            return;
        }
        self.send(
            json!({"type":"timelineMenuCommand","id":state.id,"token":action.token,
            "key":action.key,"command":action.id}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_selection_toggles_and_ranges_use_the_anchor() {
        let mut rows = Selection::default();
        rows.select(4, false, false);
        rows.select(2, true, false);
        rows.select(5, false, true);
        assert_eq!(rows.indices, BTreeSet::from([2, 3, 4, 5]));
        rows.select(1, false, true);
        assert_eq!(rows.indices, BTreeSet::from([1, 2]));
        rows.select(4, true, false);
        rows.select(5, true, true);
        assert_eq!(rows.indices, BTreeSet::from([1, 2, 4, 5]));
        rows.select(2, true, false);
        assert_eq!(rows.indices, BTreeSet::from([1, 4, 5]));
    }

    #[test]
    fn timeline_inline_and_navigation_actions_keep_secondary_and_iconless_entries_available() {
        let event: host::Event = serde_json::from_value(json!({
            "type":"timelineMenus","id":22,"menus":{
                "selection":[4,7,null],"pinned":false,"token":"active",
                "rows":{"4":1,"7":1},
                "tables":[
                    [
                        {"id":"start","title":"Start","icon":"a","visible":1,"enabled":1,"group":"navigation"},
                        {"id":"other","title":"Other","visible":1,"enabled":1,"group":"history"}
                    ],
                    [
                        {"id":"inspect","title":"Inspect","icon":"i","visible":1,"enabled":0,"group":"inline"},
                        {"id":"copy","title":"Copy","visible":1,"enabled":1,"group":"inline"},
                        {"id":"hidden","title":"Hidden","visible":0,"enabled":1,"group":"detail"}
                    ]
                ]
            }
        })).unwrap();
        let host::Event::TimelineMenus { menus, .. } = event else {
            panic!()
        };
        let title = menus.actions(None, 300.).unwrap();
        assert_eq!(title.primary.len(), 1);
        assert_eq!(title.context.len(), 1);
        assert_eq!(menus.actions(None, 180.).unwrap().context.len(), 2);
        let row = menus.actions(Some(7), 300.).unwrap();
        assert_eq!(row.primary[0].enabled, 0);
        assert_eq!(row.context[0].id.as_deref(), Some("copy"));
        assert_eq!(row.command("copy").key, Some(7));
        assert_eq!(row.command("copy").token, "active");
        assert_eq!(menus.actions(Some(4), 145.).unwrap().context.len(), 2);
        assert!(menus.actions(Some(8), 300.).is_none());
    }
}
