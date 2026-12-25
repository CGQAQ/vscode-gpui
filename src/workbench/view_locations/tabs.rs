//! The tabs that the panel has without extensions. Each is a view in a
//! container of its own, which can go elsewhere or take other views.
use super::*;
use gpui::App;

/// The owner of these views, in place of an extension.
pub(super) const NATIVE: &str = "vscode";

impl Bottom {
    pub const TABS: [Self; 9] = [
        Self::Problems,
        Self::Output,
        Self::Debug,
        Self::Terminal,
        Self::Ports,
        Self::Comments,
        Self::Tasks,
        Self::TestResults,
        Self::RefactorPreview,
    ];

    /// Its number in VS Code, which has no such place for tasks.
    pub fn rank(self) -> Option<usize> {
        Some(match self {
            Self::Problems => 0,
            Self::Output => 1,
            Self::Debug => 2,
            Self::Terminal | Self::TestResults => 3,
            Self::Tasks => 4,
            Self::Ports => 5,
            Self::Comments => 10,
            Self::RefactorPreview | Self::Views => return None,
        })
    }

    pub fn title(self) -> &'static str {
        say(match self {
            Self::Problems => "Problems",
            Self::Output => "Output",
            Self::Debug => "Debug Console",
            Self::Terminal => "Terminal",
            Self::Ports => "Ports",
            Self::Comments => "Comments",
            Self::Tasks => "Tasks",
            Self::TestResults => "Test Results",
            Self::RefactorPreview => "Refactor Preview",
            Self::Views => "",
        })
    }

    pub fn container(self) -> &'static str {
        match self {
            Self::Problems => "workbench.panel.markers",
            Self::Output => "workbench.panel.output",
            Self::Debug => "workbench.panel.repl",
            Self::Terminal => "terminal",
            Self::Ports => "~remote.forwardedPortsContainer",
            Self::Comments => "workbench.panel.comments",
            Self::Tasks => "workbench.panel.tasks",
            Self::TestResults => "workbench.panel.testResults",
            Self::RefactorPreview => "refactorPreview",
            Self::Views => "",
        }
    }

    pub fn view(self) -> &'static str {
        match self {
            Self::Problems => "workbench.panel.markers.view",
            Self::Debug => "workbench.panel.repl.view",
            Self::Ports => "~remote.forwardedPorts",
            Self::TestResults => "workbench.panel.testResults.view",
            other => other.container(),
        }
    }

    pub fn named(container: &str) -> Option<Self> {
        (Self::TABS.into_iter()).find(|tab| tab.container() == container)
    }

    pub fn of_view(view: &str) -> Option<Self> {
        Self::TABS.into_iter().find(|tab| tab.view() == view)
    }

    fn record(self) -> Record {
        let view = json!({"viewId": self.view(), "extensionId": NATIVE,
            "title": self.title(), "container": self.container()});
        let view = serde_json::from_value(view).expect("a complete view");
        Record {
            key: Key::new(&view),
            view,
            original: Side::Panel,
        }
    }
}

impl Locations {
    pub(super) fn add_tabs(&mut self) {
        self.available.extend(Bottom::TABS.map(Bottom::record));
    }

    /// Whether a tab is in the panel, alone in its own container.
    pub fn plain(&self, tab: Bottom) -> bool {
        if tab == Bottom::Views {
            return false;
        }
        if self.places.is_empty() || self.record(tab.view()).is_none() {
            return true;
        }
        let id = tab.container();
        let mut views = (self.available.iter()).map(|record| &record.key.id);
        self.container_side(id) == Side::Panel
            && self.place(tab.view()) == id
            && !views.any(|view| view != tab.view() && self.place(view) == id)
    }
}

impl Workbench {
    /// Whether a tab is on the screen, in the panel or elsewhere.
    pub(in crate::workbench) fn tab_open(&self, tab: Bottom) -> bool {
        match self.view_locations.plain(tab) {
            true => self.bottom_visible && self.bottom == tab,
            false => self.on_screen(tab.view()),
        }
    }

    /// Open a tab where it is, without giving it the keyboard.
    pub(in crate::workbench) fn raise_tab(&mut self, tab: Bottom) {
        if self.view_locations.plain(tab) {
            self.bottom = tab;
            self.bottom_visible = true;
        } else {
            self.raise_view(tab.view());
        }
        self.sync_terminal_selection();
    }

    /// Close a tab. The part closes with it, unless there are other views.
    pub(in crate::workbench) fn lower_tab(&mut self, tab: Bottom) {
        if !self.tab_open(tab) {
            return;
        }
        let layout = &self.view_locations;
        let id = tab.view();
        let alone = layout.shown(&layout.stack(&layout.place(id))).len() < 2;
        if layout.plain(tab) || layout.within(id).is_none() && alone {
            self.open_side(layout.side(id), false);
        } else {
            self.view_locations.collapse(id, true);
        }
        self.sync_terminal_selection();
    }

    /// A tab has nothing to show any more. Its part goes on with another one.
    pub(in crate::workbench) fn leave_tab(&mut self, tab: Bottom) {
        self.lower_tab(tab);
        let place = self.view_locations.place(tab.view());
        let side = self.view_locations.container_side(&place);
        let alone = self.view_locations.stack(&place).views.len() < 2;
        if alone && self.shown_place(side).as_ref() == Some(&place) {
            let next = self.bar(side).into_iter().find(|id| *id != place);
            self.choose_container(side, next.as_deref());
        }
        self.sync_idle();
    }

    pub(in crate::workbench) fn tab_has_focus(&self, tab: Bottom, w: &Window, cx: &App) -> bool {
        let layout = &self.view_locations;
        match layout.panes.focus(tab.view()) {
            Some(focus) if !layout.plain(tab) => [&focus.head, &focus.body]
                .iter()
                .any(|focus| focus.contains_focused(w, cx)),
            _ => self.parts.panel.contains_focused(w, cx),
        }
    }

    pub(in crate::workbench) fn focus_tab(
        &mut self,
        tab: Bottom,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match tab {
            Bottom::Problems => return self.focus_problems(w, cx),
            Bottom::TestResults => return w.focus(&self.results.focus, cx),
            Bottom::Comments => return self.focus_comment_list(w, cx),
            Bottom::Ports => return self.focus_ports(w, cx),
            Bottom::RefactorPreview => return w.focus(&self.refactor.focus, cx),
            Bottom::Debug if self.repl.enabled() => {
                return w.focus(&self.repl.input.focus_handle(cx), cx);
            }
            Bottom::Terminal => {
                if let Some(terminal) = self.active_terminal() {
                    w.focus(&terminal.focus_handle(cx), cx);
                    self.terminals.panel_focused = true;
                    return;
                }
            }
            Bottom::Output => {
                if let Some(editor) = &self.channels.editor {
                    return w.focus(&editor.focus_handle(cx), cx);
                }
            }
            _ => {}
        }
        match self.view_locations.panes.focus(tab.view()) {
            Some(focus) if !self.view_locations.plain(tab) => w.focus(&focus.body, cx),
            _ => self.focus_editor(w, cx),
        }
    }

    /// Whether a tab has something to show. It has no name in a bar otherwise.
    pub(super) fn tab_used(&self, tab: Bottom) -> bool {
        match tab {
            _ if self.bottom == tab => true,
            Bottom::Comments => !self.comments.data.controllers.is_empty(),
            Bottom::TestResults => !self.results.runs.is_empty(),
            Bottom::RefactorPreview => self.refactoring(),
            _ => true,
        }
    }

    /// Comments and runs come and go in many places.
    pub(in crate::workbench) fn sync_idle(&mut self) {
        let idle = [
            Bottom::Comments,
            Bottom::TestResults,
            Bottom::RefactorPreview,
        ];
        let idle = idle.into_iter().filter(|tab| !self.tab_used(*tab));
        self.view_locations.idle = idle.map(Bottom::view).collect();
    }

    pub(in crate::workbench) fn tab_badge(&self, tab: Bottom) -> u64 {
        match tab {
            Bottom::Problems if !self.problems.is_empty() => self.problem_view.rows.total() as u64,
            Bottom::Ports => self.ports.all.len() as u64,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_is_plain_until_it_leaves_or_another_view_joins() {
        let mut layout = Locations::default();
        assert!(layout.plain(Bottom::Problems));
        layout.add_tabs();
        assert_eq!(layout.stacks(Side::Panel).len(), 9);
        assert!(Bottom::TABS.into_iter().all(|tab| layout.plain(tab)));
        let problems = Bottom::Problems;
        // Problems beside the terminal, as many people have it.
        (layout.places).move_view(problems.view(), "terminal", problems.container());
        assert!(!layout.plain(problems) && !layout.plain(Bottom::Terminal));
        assert!(layout.plain(Bottom::Output));
        let stacks = layout.stacks(Side::Panel);
        assert_eq!(stacks.len(), 8);
        let shared = stacks.iter().find(|stack| stack.id == "terminal").unwrap();
        assert_eq!(shared.views, ["terminal", "workbench.panel.markers.view"]);
        layout.places.clear();
        (layout.places).move_container("terminal", Side::Primary, Side::Panel);
        assert!(!layout.plain(Bottom::Terminal) && layout.plain(problems));
        assert_eq!(layout.side("terminal"), Side::Primary);
        layout.idle = vec![Bottom::Comments.view()];
        assert_eq!(layout.stacks(Side::Panel).len(), 7);
    }

    #[test]
    fn every_tab_has_one_view_and_one_container() {
        for tab in Bottom::TABS {
            assert_eq!(Bottom::named(tab.container()), Some(tab));
            assert_eq!(Bottom::of_view(tab.view()), Some(tab));
            assert!(!tab.title().is_empty());
        }
        assert_eq!(Bottom::named(""), None);
        assert_eq!(Bottom::of_view(""), None);
    }
}
