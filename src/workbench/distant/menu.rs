//! The menu behind the name of the computer in the status bar. Extensions fill
//! it, also in a window that isn't connected to any.
use super::*;
use gpui::App;

pub(crate) const SHOW: &str = "workbench.action.remote.showMenu";
pub(in crate::workbench) const RETRY: &str = "workbench.action.remote.retry";

pub(in crate::workbench) struct Entry {
    pub id: String,
    title: String,
    /// The name of the group that starts here.
    category: Option<String>,
}

pub(in crate::workbench) struct Menu(Vec<Entry>);

impl Menu {
    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (ix, entry) in self.0.iter().enumerate() {
            add(ix, &entry.title, "");
        }
    }

    pub fn id(&self, ix: usize) -> Option<&str> {
        Some(&self.0.get(ix)?.id)
    }

    pub fn group(&self, ix: usize) -> Option<&str> {
        self.0.get(ix)?.category.as_deref()
    }
}

impl Workbench {
    fn remote_entries(&self, w: &Window, cx: &App) -> Vec<Entry> {
        let mut entries: Vec<Entry> = vec![];
        if let Some(menus) = self.contributions.menus() {
            // The menu can be about an editor that was active before.
            let mask = match self.menu_mask(self.binding_focus(w, cx), cx) {
                0 => u32::MAX,
                mask => mask,
            };
            let mut last = None;
            for item in &menus.remote {
                if item.visible & mask == 0 {
                    continue;
                }
                let starts = last != Some(&item.category);
                last = Some(&item.category);
                entries.push(Entry {
                    id: item.id.clone(),
                    title: item.title.clone(),
                    category: item.category.clone().filter(|_| starts),
                });
            }
        }
        let mut own = |id: &str, title: &str, category: &str| {
            entries.push(Entry {
                id: id.into(),
                title: say(title).into(),
                category: (!category.is_empty()).then(|| category.into()),
            });
        };
        if self.authority().is_some() {
            own(windows::CLOSE_REMOTE, "Close Remote Connection", "Window");
            if self.distant.reach() == Reach::Lost {
                own(RETRY, "Retry", "");
                own(windows::RELOAD, "Reload Window", "");
            }
        } else if self.is_virtual() {
            own(windows::CLOSE_REMOTE, "Close Remote Workspace", "Window");
        }
        entries
    }

    /// Whether a click on the sign in the status bar has something to show.
    pub(in crate::workbench) fn has_remote_menu(&self) -> bool {
        let menus = self.contributions.menus();
        self.is_off_disk()
            || self.authority().is_some()
            || menus.is_some_and(|menus| !menus.remote.is_empty())
    }

    pub(in crate::workbench) fn show_remote_menu(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = self.remote_entries(w, cx);
        if entries.is_empty() {
            let text = "No extension here opens folders of other computers.";
            return self.message("info", text, cx);
        }
        self.remember_palette_focus(w, cx);
        self.pick(Picker::Remote(Menu(entries)), w, cx);
    }

    pub(in crate::workbench) fn choose_remote(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            windows::CLOSE_REMOTE | windows::RELOAD => self.windows_command(id, w, cx),
            RETRY => self.connect_again(w, cx),
            id => self.execute(id),
        }
    }
}
