//! The button after the last tab. It offers an empty file, a Markdown document
//! and a page of the browser. What was picked last comes first.
use super::{
    menus::items::{Runs, TABLE},
    *,
};
use anyhow::Result;
use std::fs;

const SETTING: &str = "workbench.editor.newTabButton";
pub(super) const TEXT: &str = "workbench.action.files.newUntitledFileFromNewTabButton";
pub(super) const MARKDOWN: &str = "workbench.action.files.newMarkdownDocumentFromNewTabButton";
pub(super) const PAGE: &str = "workbench.action.browser.open.fromNewTabButton";
const FILE: &str = "new-tab.json";

/// The entries of the button, with their titles.
fn kinds() -> impl Iterator<Item = (&'static str, &'static str)> {
    let entries = TABLE.get("EditorTabsBarAddTab").into_iter().flatten();
    entries.filter_map(|entry| match entry.runs {
        Runs::Command(id) => Some((id, entry.title)),
        Runs::Menu(_) => None,
    })
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct NewTabAction {
    group: u64,
    id: &'static str,
}

#[cfg(feature = "smoke")]
impl NewTabAction {
    pub fn new(group: u64, id: &'static str) -> Self {
        Self { group, id }
    }
}

pub(super) fn handles(id: &str) -> bool {
    matches!(id, TEXT | MARKDOWN | PAGE)
}

fn sorted(last: Option<&str>) -> Vec<(&'static str, &'static str)> {
    let mut kinds: Vec<_> = kinds().collect();
    kinds.sort_by_key(|(id, _)| Some(*id) != last);
    kinds
}

fn read(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write(dir: &Path, id: &str) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(file.as_file_mut(), id)?;
    Ok(document::replace(file, &dir.join(FILE))?)
}

impl Workbench {
    /// It belongs to the tabs, so it goes with them.
    pub(super) fn has_new_tab_button(&self) -> bool {
        self.settings.get(SETTING, "") == true && self.tab_mode() == "multiple"
    }

    /// What the button offers, in this order.
    pub(super) fn new_tab_kinds(&self) -> Vec<(&'static str, &'static str)> {
        let last = self.profiles.folder().ok().and_then(|dir| read(&dir));
        let browser = self.browser_available(browsers::OPEN);
        (sorted(last.as_deref()).into_iter())
            .filter(|(id, _)| *id != PAGE || browser)
            .collect()
    }

    pub(super) fn new_tab_menu(&self, group: usize, w: &mut Window, cx: &mut Context<Self>) {
        let group = self.groups.id(group);
        let kinds = self.new_tab_kinds().into_iter();
        let menu = kinds.fold(NativeMenu::new(), |menu, (id, title)| {
            menu.menu(title, Box::new(NewTabAction { group, id }))
        });
        self.open_menu("new-tab", menu, w, cx);
    }

    pub(super) fn new_tab_action(
        &mut self,
        action: &NewTabAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The menu can outlive the group.
        let Some(group) = self.groups.with_id(action.group) else {
            return;
        };
        let stored = self
            .profiles
            .folder()
            .and_then(|dir| write(&dir, action.id));
        if let Err(error) = stored {
            self.log(format!(
                "Could not keep the choice of the button: {error:#}"
            ));
        }
        self.new_tab(action.id, group, w, cx);
    }

    /// Open one behind the last tab of a group.
    pub(super) fn new_tab(
        &mut self,
        id: &str,
        group: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = host::Placement {
            column: Some(group as i32),
            preview: Some(false),
            ..Default::default()
        };
        if id == PAGE {
            if let Err(error) = self.new_browser_in(place, w, cx) {
                return self.message("warn", format!("{error:#}"), cx);
            }
        } else {
            self.new_file_at(place, w, cx);
        }
        let ix = self.active;
        if self.groups.group_of(ix) == Some(group) {
            let end = self.groups.indices(group).len();
            self.groups.move_tab(ix, group, end, None, false);
        }
        if id == MARKDOWN {
            self.set_mode(ix, "markdown".into(), true, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_picked_last_comes_first() -> Result<()> {
        let ids = |last| -> Vec<_> { sorted(last).into_iter().map(|(id, _)| id).collect() };
        assert_eq!(ids(None), [TEXT, MARKDOWN, PAGE]);
        assert_eq!(ids(Some(PAGE)), [PAGE, TEXT, MARKDOWN]);
        assert_eq!(ids(Some("other")), [TEXT, MARKDOWN, PAGE]);

        let dir = tempfile::tempdir()?;
        let dir = dir.path().join("profile");
        assert_eq!(read(&dir), None);
        write(&dir, MARKDOWN)?;
        assert_eq!(read(&dir).as_deref(), Some(MARKDOWN));
        fs::write(dir.join(FILE), "{")?;
        assert_eq!(read(&dir), None);
        Ok(())
    }
}
