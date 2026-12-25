//! REPLs: notebooks that an extension shows like an interactive window. Their
//! last cell is the box. Commands find the one that ran last from anywhere.
use super::*;

pub(super) const RUN: &str = "repl.execute";
const LAST: &str = "repl.focusLastItemExecuted";
pub(super) const BOX: &str = "repl.input.focus";

pub(super) const READS: &str = "accessibility.replEditor.readLastExecutionOutput";
pub(super) const GOES: &str = "accessibility.replEditor.autoFocusReplExecution";

pub fn handles(id: &str) -> bool {
    matches!(id, RUN | LAST | BOX)
}

/// Where the keyboard goes when code has run and a screen reader is there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Goes {
    Nowhere,
    Input,
    Last,
}

impl Goes {
    fn new(value: Option<&str>) -> Self {
        match value {
            Some("none") => Self::Nowhere,
            Some("lastExecution") => Self::Last,
            _ => Self::Input,
        }
    }
}

impl Notebook {
    /// The address for `mostRecentReplEditor`, as extensions know it.
    fn address(&self) -> Option<String> {
        let file = |path: &PathBuf| Some(url::Url::from_file_path(path).ok()?.to_string());
        (self.untitled_uri.clone()).or_else(|| self.path.as_ref().and_then(file))
    }
}

impl Workbench {
    /// The REPL that got a cell last.
    fn recent_repl(&self) -> Option<usize> {
        let repls = self.tabs.iter().enumerate().filter_map(|(ix, tab)| {
            let Tab::Notebook(book) = tab else {
                return None;
            };
            Some((book.repl_grew()?, ix))
        });
        repls.max().map(|(_, ix)| ix)
    }

    pub(in crate::workbench) fn has_recent_repl(&self) -> bool {
        self.recent_repl().is_some()
    }

    pub(in crate::workbench) fn recent_repl_address(&self) -> Option<String> {
        match &self.tabs[self.recent_repl()?] {
            Tab::Notebook(book) => book.address(),
            _ => None,
        }
    }

    /// Show the box or the last cell of the REPL in front, or of the recent one.
    pub(super) fn repl_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == RUN {
            return self.window_command(id, w, cx);
        }
        let here = self.tabs.get(self.active).is_some_and(Tab::has_box);
        let Some(ix) = here.then_some(self.active).or(self.recent_repl()) else {
            return;
        };
        self.go_to_repl(ix, id == LAST, w, cx);
    }

    fn go_to_repl(&mut self, ix: usize, last: bool, w: &mut Window, cx: &mut Context<Self>) {
        if ix != self.active {
            self.activate(ix, w, cx);
        }
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        if !last {
            book.ask(true);
        } else if let Some(index) = book.cells.len().checked_sub(1) {
            book.selection = Selection::single(index, book.cells.len());
            book.in_text = false;
            book.unfold_to(index);
            book.follow();
        } else {
            return;
        }
        let event = book.selection_event();
        self.send(event);
        self.focus_editor(w, cx);
        self.tell_cell();
        cx.notify();
    }

    /// A REPL has another cell. With a screen reader the keyboard follows it.
    pub(super) fn repl_ran(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        if !book.note_growth() || !self.reader_optimized() {
            return;
        }
        let shown = [Some(ix), self.other_book(ix)].into_iter().flatten();
        let Some(ix) = { shown }.find(|ix| self.groups.visible(*ix)) else {
            return;
        };
        let goes = Goes::new(self.settings.get(GOES, "").as_str());
        if goes == Goes::Nowhere {
            return;
        }
        let Some(view) = self.tabs[ix].book().map(|book| book.view.clone()) else {
            return;
        };
        // The cell is about to be drawn and to run.
        cx.defer_here(w, move |app, w, cx| {
            if let Some(ix) = app.notebook_view(&view) {
                app.go_to_repl(ix, goes == Goes::Last, w, cx);
            }
        });
    }

    /// Let a screen reader say what the code in a window has printed.
    pub(super) fn read_output(&mut self, text: String, cx: &mut Context<Self>) {
        if !text.is_empty() && self.settings.get(READS, "") != false {
            self.announce(text, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_goes_to_the_box_unless_a_setting_says_something_else() {
        assert_eq!(Goes::new(None), Goes::Input);
        assert_eq!(Goes::new(Some("input")), Goes::Input);
        assert_eq!(Goes::new(Some("none")), Goes::Nowhere);
        assert_eq!(Goes::new(Some("lastExecution")), Goes::Last);
    }

    #[test]
    fn every_command_of_a_repl_is_known() {
        for id in [RUN, LAST, BOX] {
            assert!(commands::handles(id), "{id}");
            assert!(COMMANDS.iter().any(|row| row.0 == id), "{id}");
        }
        assert!(!handles("repl.action.acceptInput"));
    }
}
