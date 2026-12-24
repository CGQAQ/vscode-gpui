//! Commands that run the tests of the open file, or the one at the cursor.
use super::*;
use gpui::App;

const RUN: &str = "testing.runAtCursor";
const DEBUG: &str = "testing.debugAtCursor";
const COVER: &str = "testing.coverageAtCursor";
const RUN_FILE: &str = "testing.runCurrentFile";
const DEBUG_FILE: &str = "testing.debugCurrentFile";
const COVER_FILE: &str = "testing.coverageCurrentFile";

/// What the command does, and whether it does it with all tests of the file.
fn read(id: &str) -> Option<(&'static str, bool)> {
    Some(match id {
        RUN => ("run", false),
        DEBUG => ("debug", false),
        COVER => ("coverage", false),
        RUN_FILE => ("run", true),
        DEBUG_FILE => ("debug", true),
        COVER_FILE => ("coverage", true),
        _ => return None,
    })
}

pub(crate) fn handles(id: &str) -> bool {
    read(id).is_some()
}

impl Workbench {
    /// What the host needs to find the tests.
    fn tests_place(&self, whole: bool, cx: &App) -> Option<Value> {
        let doc = self.tabs.get(self.active)?.text()?;
        let mut place = json!({ "file": doc.key()? });
        if !whole {
            let at = document::selections(doc.editor.read(cx)).0.1;
            place["line"] = (at.line + 1).into();
            place["column"] = (at.character + 1).into();
        }
        Some(place)
    }

    pub(super) fn offers_tests_here(&self, cx: &App) -> bool {
        self.tests_place(true, cx).is_some()
    }

    pub(super) fn run_tests_here(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((op, whole)) = read(id) else {
            return;
        };
        let Some(place) = self.tests_place(whole, cx) else {
            return;
        };
        if self.host.is_some() && self.require_trust(cx) {
            self.coverage.clear(cx);
            self.send(json!({ "type": "testing", "op": op, "args": [place] }));
        }
    }
}
