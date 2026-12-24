//! The tools that fill an editor tab. Each kind has one tab at most.
use super::*;
use gpui::{Keystroke, ScrollStrategy, UniformListScrollHandle};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Kind {
    Running,
    Processes,
    Disassembly,
    Memory,
    Report,
    Trust,
    Welcome,
    Notes,
    Output,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Running => "Running Extensions",
            Self::Processes => "Process Explorer",
            Self::Disassembly => "Disassembly",
            Self::Memory => "Memory",
            Self::Report => "Issue Reporter",
            Self::Trust => "Workspace Trust",
            Self::Welcome => "Welcome",
            Self::Notes => "Release Notes",
            Self::Output => "Notebook Output Preview",
        }
    }

    /// Its name in icon themes, and the picture without one.
    pub fn icon(self) -> (&'static str, &'static [u8]) {
        static PROCESSES: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{eba2}').unwrap_or_default());
        static CODE: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{ead8}').unwrap_or_default());
        static BYTES: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{eae8}').unwrap_or_default());
        static WELCOME: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{ebd5}').unwrap_or_default());
        static REPORT: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon('\u{eb42}').unwrap_or_default());
        match self {
            Self::Running => ("extensions", icons::EXTENSIONS),
            Self::Processes => ("server-process", &PROCESSES),
            Self::Disassembly => ("debug", &CODE),
            Self::Memory => ("file-binary", &BYTES),
            Self::Report => ("report", &REPORT),
            Self::Trust => ("shield", icons::drawn('\u{eb53}')),
            Self::Welcome => ("compass", &WELCOME),
            Self::Notes => ("book", icons::drawn('\u{eaa4}')),
            Self::Output => ("notebook", icons::drawn('\u{eb85}')),
        }
    }

    pub fn command(self) -> &'static str {
        match self {
            Self::Running => running::OPEN,
            Self::Processes => processes::OPEN,
            Self::Disassembly => debug::disassembly::OPEN,
            Self::Memory => debug::memory::VIEW,
            Self::Report => report::OPEN,
            Self::Trust => trust::MANAGE,
            Self::Welcome => walkthroughs::OPEN,
            Self::Notes => updates::NOTES,
            Self::Output => notebook::output_preview::OPEN,
        }
    }
}

pub(in crate::workbench) struct Tool {
    pub kind: Kind,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    /// The key of the row, so that it stays when the order changes.
    pub selected: String,
    /// What the page is about now, if the kind alone doesn't tell.
    pub about: Option<String>,
}

impl Tool {
    pub fn title(&self) -> &str {
        self.about.as_deref().unwrap_or(self.kind.title())
    }
}

fn trust_keys() -> gpui::Modifiers {
    match cfg!(target_os = "macos") {
        true => gpui::Modifiers::command(),
        false => gpui::Modifiers::control(),
    }
}

/// Where the selection goes from `at` in `count` rows.
fn step(key: &str, at: Option<usize>, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(at) = at else {
        return ["up", "down", "home", "end", "pageup", "pagedown"]
            .contains(&key)
            .then_some(if key == "end" { last } else { 0 });
    };
    Some(match key {
        "up" => at.saturating_sub(1),
        "down" => (at + 1).min(last),
        "home" => 0,
        "end" => last,
        "pageup" => at.saturating_sub(10),
        "pagedown" => (at + 10).min(last),
        _ => return None,
    })
}

impl Workbench {
    /// Where the tab of a tool is. A new one has no place yet.
    pub(in crate::workbench) fn tool_tab(&mut self, kind: Kind, cx: &mut Context<Self>) -> usize {
        let found = |tab: &Tab| matches!(tab, Tab::Tool(page) if page.kind == kind);
        self.tabs.iter().position(found).unwrap_or_else(|| {
            self.tabs.push(Tab::Tool(Box::new(Tool {
                kind,
                focus: cx.focus_handle().tab_stop(true),
                scroll: UniformListScrollHandle::new(),
                selected: String::new(),
                about: None,
            })));
            self.tabs.len() - 1
        })
    }

    pub(in crate::workbench) fn show_tool(
        &mut self,
        kind: Kind,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ix = self.tool_tab(kind, cx);
        self.activate(ix, w, cx);
        self.focus_tool(w, cx);
        cx.notify();
    }

    /// Tells whether the active tab is a tool.
    pub(in crate::workbench) fn focus_tool(&self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Tab::Tool(page)) = self.tabs.get(self.active) else {
            return false;
        };
        let form = self.developer.report.as_ref();
        match form.filter(|_| page.kind == Kind::Report) {
            Some(form) => w.focus(&form.first(cx), cx),
            None => w.focus(&page.focus, cx),
        }
        true
    }

    pub(in crate::workbench) fn tool_shown(&self, kind: Kind) -> bool {
        let mut tabs = self.tabs.iter().enumerate();
        tabs.any(|(ix, tab)| {
            matches!(tab, Tab::Tool(page) if page.kind == kind) && self.groups.visible(ix)
        })
    }

    pub(in crate::workbench) fn tool_page(&self, kind: Kind) -> Option<&Tool> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Tool(page) if page.kind == kind => Some(page.as_ref()),
            _ => None,
        })
    }

    fn tool_rows(&self, kind: Kind, cx: &App) -> Vec<String> {
        match kind {
            Kind::Processes => {
                let rows = self.process_rows(cx).into_iter();
                rows.map(|row| row.id.to_string()).collect()
            }
            Kind::Report | Kind::Notes => vec![],
            Kind::Trust => self.trusted_rows(),
            Kind::Welcome => self.guide_steps(),
            Kind::Running => {
                let list = &self.developer.running.list;
                list.iter().map(|ext| ext.id.clone()).collect()
            }
            Kind::Disassembly => self.instruction_rows(),
            // It has bytes instead of rows.
            Kind::Memory | Kind::Output => vec![],
        }
    }

    pub(in crate::workbench) fn select_tool_row(
        &mut self,
        kind: Kind,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = match kind {
            // Lines of code are between the rows.
            Kind::Disassembly => self.instruction_line(key),
            _ => self.tool_rows(kind, cx).iter().position(|row| row == key),
        };
        for tab in &mut self.tabs {
            if let Tab::Tool(page) = tab
                && page.kind == kind
            {
                page.selected = key.to_owned();
                if let Some(at) = at {
                    page.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
                }
                w.focus(&page.focus, cx);
            }
        }
        cx.notify();
    }

    /// The menu of a row, below the mouse or beside the row.
    pub(in crate::workbench) fn tool_menu(
        &mut self,
        kind: Kind,
        row: &str,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_tool_row(kind, row, w, cx);
        match kind {
            Kind::Running => self.running_menu(row, position, w, cx),
            Kind::Processes => self.process_menu(row, position, w, cx),
            Kind::Disassembly => self.instruction_menu(position, w, cx),
            Kind::Memory | Kind::Output => {}
            Kind::Report | Kind::Trust | Kind::Welcome | Kind::Notes => {}
        }
    }

    /// Keys of a list in a tool. Tells whether it used the key.
    pub(in crate::workbench) fn tool_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() {
            return false;
        }
        let Some(Tab::Tool(page)) = self.tabs.get(self.active) else {
            return false;
        };
        // The arrows go through a walkthrough from each of its links too.
        let inside = page.kind == Kind::Welcome && page.focus.contains_focused(w, cx);
        if !inside && !page.focus.is_focused(w) {
            return false;
        }
        let (kind, selected) = (page.kind, page.selected.clone());
        if kind == Kind::Memory {
            return self.memory_key(key, w, cx);
        }
        if kind == Kind::Trust && key.key == "enter" && key.modifiers == trust_keys() {
            self.switch_trust(w, cx);
            return true;
        }
        let rows = self.tool_rows(kind, cx);
        let at = rows.iter().position(|row| *row == selected);
        let name = key.key.as_str();
        if !key.modifiers.modified()
            && let Some(next) = step(name, at, rows.len())
        {
            match kind {
                Kind::Welcome => self.select_guide_step(&rows[next], w, cx),
                _ => self.select_tool_row(kind, &rows[next], w, cx),
            }
            return true;
        }
        if at.is_none() {
            return false;
        }
        if name == "menu" || name == "f10" && key.modifiers == gpui::Modifiers::shift() {
            let position = self.tool_page(kind).map(|page| {
                let bounds = page.scroll.0.borrow().base_handle.bounds();
                bounds.origin + gpui::point(gpui::px(60.), gpui::px(30.))
            });
            self.tool_menu(kind, &selected, position.unwrap_or_default(), w, cx);
            return true;
        }
        self.tool_row_key(kind, &selected, key, w, cx)
    }

    fn tool_row_key(
        &mut self,
        kind: Kind,
        row: &str,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match kind {
            Kind::Running => {
                if key.key != "enter" || key.modifiers.modified() {
                    return false;
                }
                self.preview_local(row, w, cx);
                true
            }
            Kind::Processes => self.process_key(row, key, w, cx),
            Kind::Trust => self.trusted_row_key(row, key, w, cx),
            Kind::Welcome => {
                // On a link of the page, the key belongs to the link.
                let here = self.tool_page(kind).is_some_and(|p| p.focus.is_focused(w));
                here && key.key == "space" && !key.modifiers.modified() && {
                    self.switch_step(row, cx);
                    true
                }
            }
            Kind::Disassembly | Kind::Memory | Kind::Output => false,
            Kind::Report | Kind::Notes => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_the_selection_and_stay_in_the_list() {
        assert_eq!(step("down", Some(2), 3), Some(2));
        assert_eq!(step("down", None, 3), Some(0));
        assert_eq!(step("end", None, 3), Some(2));
        assert_eq!(step("up", Some(0), 3), Some(0));
        assert_eq!(step("pagedown", Some(1), 30), Some(11));
        assert_eq!(step("pageup", Some(4), 30), Some(0));
        assert_eq!(step("x", Some(4), 30), None);
        assert_eq!(step("x", None, 30), None);
        assert_eq!(step("down", None, 0), None);
    }
}
