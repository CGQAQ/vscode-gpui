//! Commands that run the tests of a file or a folder, or the one at the cursor.
use super::*;
use gpui::App;

const RUN: &str = "testing.runAtCursor";
const DEBUG: &str = "testing.debugAtCursor";
const COVER: &str = "testing.coverageAtCursor";
const RUN_FILE: &str = "testing.runCurrentFile";
const DEBUG_FILE: &str = "testing.debugCurrentFile";
const COVER_FILE: &str = "testing.coverageCurrentFile";

// These are for what is selected in Explorer.
const RUN_UNDER: &str = "testing.run.uri";
const DEBUG_UNDER: &str = "testing.debug.uri";
const COVER_UNDER: &str = "testing.coverage.uri";

#[derive(Clone, Copy, PartialEq)]
enum Reach {
    Cursor,
    File,
    Under,
}

/// What the command does, and with which tests.
fn read(id: &str) -> Option<(&'static str, Reach)> {
    Some(match id {
        RUN => ("run", Reach::Cursor),
        DEBUG => ("debug", Reach::Cursor),
        COVER => ("coverage", Reach::Cursor),
        RUN_FILE => ("run", Reach::File),
        DEBUG_FILE => ("debug", Reach::File),
        COVER_FILE => ("coverage", Reach::File),
        RUN_UNDER => ("run", Reach::Under),
        DEBUG_UNDER => ("debug", Reach::Under),
        COVER_UNDER => ("coverage", Reach::Under),
        _ => return None,
    })
}

pub(crate) fn handles(id: &str) -> bool {
    read(id).is_some()
}

impl Workbench {
    /// What the host needs to find the tests.
    fn tests_place(&self, reach: Reach, w: &Window, cx: &App) -> Option<Value> {
        if reach == Reach::Under {
            let path = self.chosen_files(w).into_iter().next()?;
            return Some(json!({ "file": path, "under": true }));
        }
        let doc = self.tabs.get(self.active)?.text()?;
        let mut place = json!({ "file": doc.key()? });
        if reach == Reach::Cursor {
            let at = document::selections(doc.editor.read(cx)).0.1;
            place["line"] = (at.line + 1).into();
            place["column"] = (at.character + 1).into();
        }
        Some(place)
    }

    pub(super) fn offers_tests_here(&self, id: &str) -> bool {
        let text = self.tabs.get(self.active).and_then(Tab::text);
        read(id).is_some_and(|(_, reach)| reach != Reach::Under)
            && text.is_some_and(|doc| doc.key().is_some())
    }

    pub(super) fn run_tests_here(&mut self, id: &str, w: &Window, cx: &mut Context<Self>) {
        let Some((op, reach)) = read(id) else {
            return;
        };
        let Some(place) = self.tests_place(reach, w, cx) else {
            return;
        };
        if self.host.is_some() && self.can_start_there(cx) {
            self.coverage.clear(cx);
            self.send(json!({ "type": "testing", "op": op, "args": [place] }));
        }
    }
}
