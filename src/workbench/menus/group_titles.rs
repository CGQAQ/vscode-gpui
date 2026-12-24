//! The buttons of extensions above groups that don't have the keyboard. The
//! host reads the conditions for the editor that such a group shows.
use super::title::{self, TitleArt};
use super::*;
use gpui::{Pixels, Point};

const ALWAYS: &str = "workbench.editor.alwaysShowEditorActions";
/// No text has the keyboard there. The host knows only this one state.
const STATE: u32 = 1;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct GroupCommand {
    tab: String,
    command: String,
    /// From the list of the button that runs a file.
    chosen: bool,
}

pub(in crate::workbench) struct GroupButton {
    pub name: String,
    pub title: String,
    pub art: TitleArt,
    pub tooltip: String,
    pub enabled: bool,
    /// The place of a submenu.
    menu: Option<usize>,
    command: Choice<GroupCommand>,
    /// Whether an arrow beside it opens the submenu.
    pub arrow: bool,
}

impl Workbench {
    pub(in crate::workbench) fn shows_all_actions(&self) -> bool {
        self.settings.get(ALWAYS, "") == true
    }

    /// Tell the host what the other groups show, when that changes.
    pub(in crate::workbench) fn sync_group_titles(&mut self, cx: &App) {
        let Some(host) = &self.host else {
            self.group_titles = None;
            return;
        };
        let tabs = match self.settings.get(ALWAYS, "") == true {
            true => (0..self.groups.len())
                .filter(|&group| group != self.groups.focused())
                .filter_map(|group| self.tab_context(self.groups.selected(group)?, cx))
                .collect(),
            false => vec![],
        };
        let tabs = Value::Array(tabs);
        if self
            .group_titles
            .as_ref()
            .map_or(tabs == json!([]), |last| *last == tabs)
        {
            return;
        }
        host.send(json!({"type":"groupTitles", "tabs":tabs}));
        self.group_titles = Some(tabs);
    }

    fn group_entries(&self, group: usize) -> Option<(String, &[MenuEntry])> {
        let tab = self.tabs[self.groups.selected(group)?].tab_id();
        let titles = &self.contributions.menus()?.groups;
        let items = titles.iter().find(|title| title.tab == tab)?;
        Some((tab, &items.items))
    }

    /// Whether this is beside the tabs of a group. A press there doesn't give
    /// it the keyboard yet, so that its buttons don't change below the mouse.
    pub(in crate::workbench) fn on_title_buttons(&self, group: usize, at: Point<Pixels>) -> bool {
        let tabs = self.groups.scroll(group).bounds();
        self.tab_mode() != "none"
            && (tabs.top()..tabs.bottom()).contains(&at.y)
            && at.x >= tabs.right()
    }

    /// The buttons that show. The toolbar learns about the hidden ones too.
    pub(in crate::workbench) fn title_buttons(
        &self,
        group: usize,
        width: f32,
        bar: &toolbars::Bar,
    ) -> Vec<GroupButton> {
        let Some((tab, entries)) = self.group_entries(group) else {
            return vec![];
        };
        let slots = title::slots(width, false);
        let (hides, held) = (|name: &str| bar.hides(name), self.alt_held());
        let sections = title::sections(entries, STATE, slots, &self.product_icons, held, hides);
        for (item, _) in sections.hidden {
            bar.note(title::name(item), item.title.clone(), None);
        }
        (sections.primary.into_iter())
            .map(|(item, art, _)| {
                let (shown, art, arrow) = self.face(item, art, STATE);
                GroupButton {
                    name: title::name(item).to_owned(),
                    title: item.title.clone(),
                    art,
                    tooltip: shown.hint(STATE, None),
                    enabled: title::enabled(shown, STATE)
                        || self.alt_held() && shown.other(STATE).is_some(),
                    menu: (entries.iter()).position(|entry| std::ptr::eq(entry, item)),
                    command: Choice::new(shown, STATE, |id| GroupCommand {
                        tab: tab.clone(),
                        command: id.into(),
                        chosen: false,
                    }),
                    arrow,
                }
            })
            .collect()
    }

    pub(in crate::workbench) fn press_group_button(
        &mut self,
        group: usize,
        button: &GroupButton,
        held: gpui::Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(command) = button.command.pick(held) {
            return self.run_group_command(command, w, cx);
        }
        if !button.arrow {
            self.open_group_list(group, button, w, cx);
        }
    }

    /// The menu of a button, or of the arrow beside it.
    pub(in crate::workbench) fn open_group_list(
        &mut self,
        group: usize,
        button: &GroupButton,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((tab, entries)) = self.group_entries(group) else {
            return;
        };
        let entry = button.menu.and_then(|at| entries.get(at));
        let Some(entry) = entry.filter(|entry| entry.id.is_none() && title::enabled(entry, STATE))
        else {
            return;
        };
        Contributions::build_menu(&entry.children, STATE, &|item, id| {
            let command = GroupCommand {
                tab: tab.clone(),
                command: id.into(),
                chosen: entry.split,
            };
            (item.title.clone(), Box::new(command))
        })
        .show(w.mouse_position(), w, cx);
    }

    pub(in crate::workbench) fn run_group_command(
        &mut self,
        action: &GroupCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action.chosen {
            self.set_last_run(Some(action.command.clone()));
            cx.notify();
        }
        // The menu can outlive the tab.
        let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == action.tab) else {
            return;
        };
        if let Some(tab) = self.tab_context(ix, cx) {
            self.send(json!({"type":"groupTitleCommand", "command":action.command, "tab":tab}));
        }
    }

    /// "More Actions" of another group. Its entries need the keyboard there,
    /// and the host needs a moment to know about that.
    pub(in crate::workbench) fn group_menu(
        &mut self,
        group: usize,
        width: f32,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_group_at(group, w, cx);
        let id = self.groups.id(group);
        cx.spawn_in(w, async move |app, cx| {
            for _ in 0..15 {
                let ready = app.update_here(cx, |app, w, cx| {
                    let focus = app.binding_focus(w, cx);
                    app.host.is_none() || app.menu_mask(focus, cx) != 0
                });
                if !matches!(ready, Ok(false)) {
                    break;
                }
                let wait = Duration::from_millis(20);
                cx.background_executor().timer(wait).await;
            }
            let _ = app.update_here(cx, |app, w, cx| {
                if app.groups.with_id(id) == Some(app.groups.focused()) {
                    let focus = app.binding_focus(w, cx);
                    app.editor_menu_at(true, width, focus, cx).show(at, w, cx);
                }
            });
        })
        .detach();
    }
}
