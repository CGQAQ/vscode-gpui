//! All signals with their sounds and texts.
use super::{Way, player::Sound};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::workbench) enum Signal {
    ErrorHere,
    WarningHere,
    ErrorOnLine,
    WarningOnLine,
    FoldedOnLine,
    BreakpointOnLine,
    InlineSuggestionOnLine,
    TerminalQuickFix,
    DebugBreak,
    TaskCompleted,
    TaskFailed,
    CommandFailed,
    CommandSucceeded,
    TerminalBell,
    CellCompleted,
    CellFailed,
    LineInserted,
    LineDeleted,
    LineModified,
    CodeActionTriggered,
    CodeActionApplied,
    Progress,
    Clear,
    Save,
    Format,
    NoInlayHints,
    NextEditSuggestion,
}

pub(super) struct Row {
    pub signal: Signal,
    pub key: &'static str,
    pub name: &'static str,
    /// Completes "Tell with a sound or a text ...".
    pub when: &'static str,
    pub sound: Sound,
    /// What a screen reader says.
    pub text: Option<&'static str>,
}

impl Row {
    pub fn setting(&self) -> String {
        format!("accessibility.signals.{}", self.key)
    }

    /// The user does it often. A signal can be limited to that.
    pub fn by_user(&self) -> bool {
        matches!(self.signal, Signal::Save | Signal::Format)
    }

    pub fn usual(&self, way: Way) -> &'static str {
        match (self.signal, way) {
            _ if self.by_user() => "never",
            (Signal::Progress, Way::Text) => "off",
            _ => "auto",
        }
    }
}

impl Signal {
    pub(super) fn row(self) -> &'static Row {
        &ROWS[self as usize]
    }

    /// What going to a change of these lines tells.
    pub fn of_change(old: &Range<usize>, new: &Range<usize>) -> Self {
        match (old.is_empty(), new.is_empty()) {
            (true, _) => Self::LineInserted,
            (_, true) => Self::LineDeleted,
            _ => Self::LineModified,
        }
    }

    pub fn named(key: &str) -> Option<Self> {
        (ROWS.iter().find(|row| row.key == key)).map(|row| row.signal)
    }
}

macro_rules! sound {
    ($name:literal) => {
        Sound {
            name: $name,
            file: include_bytes!(concat!("../../../assets/signals/", $name, ".wav")),
        }
    };
}

const ERROR: Sound = sound!("error");
const WARNING: Sound = sound!("warning");
const BREAK: Sound = sound!("break");
const FIX: Sound = sound!("quickFixes");
const COMPLETED: Sound = sound!("taskCompleted");
const FAILED: Sound = sound!("taskFailed");

const fn row(
    signal: Signal,
    key: &'static str,
    name: &'static str,
    when: &'static str,
    sound: Sound,
    text: Option<&'static str>,
) -> Row {
    Row {
        signal,
        key,
        name,
        when,
        sound,
        text,
    }
}

pub(super) static ROWS: [Row; 27] = [
    row(
        Signal::ErrorHere,
        "positionHasError",
        "Error at Position",
        "when the cursor is in an error",
        ERROR,
        Some("Error"),
    ),
    row(
        Signal::WarningHere,
        "positionHasWarning",
        "Warning at Position",
        "when the cursor is in a warning",
        WARNING,
        Some("Warning"),
    ),
    row(
        Signal::ErrorOnLine,
        "lineHasError",
        "Error on Line",
        "when the line of the cursor has an error",
        ERROR,
        Some("Error on Line"),
    ),
    row(
        Signal::WarningOnLine,
        "lineHasWarning",
        "Warning on Line",
        "when the line of the cursor has a warning",
        WARNING,
        Some("Warning on Line"),
    ),
    row(
        Signal::FoldedOnLine,
        "lineHasFoldedArea",
        "Folded Area on Line",
        "when lines are folded into the line of the cursor",
        sound!("foldedAreas"),
        Some("Folded"),
    ),
    row(
        Signal::BreakpointOnLine,
        "lineHasBreakpoint",
        "Breakpoint on Line",
        "when the line of the cursor has a breakpoint",
        BREAK,
        Some("Breakpoint"),
    ),
    row(
        Signal::InlineSuggestionOnLine,
        "lineHasInlineSuggestion",
        "Inline Suggestion on Line",
        "when an inline suggestion appears",
        FIX,
        None,
    ),
    row(
        Signal::TerminalQuickFix,
        "terminalQuickFix",
        "Terminal Quick Fix",
        "when a terminal offers quick fixes",
        FIX,
        Some("Quick Fix"),
    ),
    row(
        Signal::DebugBreak,
        "onDebugBreak",
        "Debugger Stopped on Breakpoint",
        "when the debugger stops at a breakpoint",
        BREAK,
        Some("Breakpoint"),
    ),
    row(
        Signal::TaskCompleted,
        "taskCompleted",
        "Task Completed",
        "when a task is done",
        COMPLETED,
        Some("Task Completed"),
    ),
    row(
        Signal::TaskFailed,
        "taskFailed",
        "Task Failed",
        "when a task ends with an error",
        FAILED,
        Some("Task Failed"),
    ),
    row(
        Signal::CommandFailed,
        "terminalCommandFailed",
        "Terminal Command Failed",
        "when a command in a terminal ends with an error",
        ERROR,
        Some("Command Failed"),
    ),
    row(
        Signal::CommandSucceeded,
        "terminalCommandSucceeded",
        "Terminal Command Succeeded",
        "when a command in a terminal is done",
        sound!("terminalCommandSucceeded"),
        Some("Command Succeeded"),
    ),
    row(
        Signal::TerminalBell,
        "terminalBell",
        "Terminal Bell",
        "when a program in a terminal rings the bell",
        sound!("terminalBell"),
        Some("Terminal Bell"),
    ),
    row(
        Signal::CellCompleted,
        "notebookCellCompleted",
        "Notebook Cell Completed",
        "when a cell of a notebook is done and no other one runs",
        COMPLETED,
        Some("Notebook Cell Completed"),
    ),
    row(
        Signal::CellFailed,
        "notebookCellFailed",
        "Notebook Cell Failed",
        "when a cell of a notebook ends with an error",
        FAILED,
        Some("Notebook Cell Failed"),
    ),
    row(
        Signal::LineInserted,
        "diffLineInserted",
        "Diff Line Inserted",
        "when Go to Next or Previous Change finds added lines",
        sound!("diffLineInserted"),
        None,
    ),
    row(
        Signal::LineDeleted,
        "diffLineDeleted",
        "Diff Line Deleted",
        "when Go to Next or Previous Change finds removed lines",
        sound!("diffLineDeleted"),
        None,
    ),
    row(
        Signal::LineModified,
        "diffLineModified",
        "Diff Line Modified",
        "when Go to Next or Previous Change finds changed lines",
        sound!("diffLineModified"),
        None,
    ),
    row(
        Signal::CodeActionTriggered,
        "codeActionTriggered",
        "Code Action Request Triggered",
        "when a code action starts",
        sound!("codeActionTriggered"),
        None,
    ),
    row(
        Signal::CodeActionApplied,
        "codeActionApplied",
        "Code Action Applied",
        "when a code action is done",
        sound!("codeActionApplied"),
        None,
    ),
    row(
        Signal::Progress,
        "progress",
        "Progress",
        "again and again while something takes longer than three seconds",
        sound!("progress"),
        Some("Progress"),
    ),
    row(
        Signal::Clear,
        "clear",
        "Clear",
        "when the output, a terminal, the debug console or the results of a search are cleared",
        sound!("clear"),
        Some("Clear"),
    ),
    row(
        Signal::Save,
        "save",
        "Save",
        "when a file is saved",
        sound!("save"),
        Some("Save"),
    ),
    row(
        Signal::Format,
        "format",
        "Format",
        "when a file or a part of it is formatted",
        sound!("format"),
        Some("Format"),
    ),
    row(
        Signal::NoInlayHints,
        "noInlayHints",
        "No Inlay Hints on Line",
        "when Read Line with Inlay Hints finds none on the line",
        ERROR,
        Some("No Inlay Hints"),
    ),
    row(
        Signal::NextEditSuggestion,
        "nextEditSuggestion",
        "Next Edit Suggestion on Line",
        "when an extension suggests a change elsewhere in the file",
        sound!("nextEditSuggestion"),
        Some("Next Edit Suggestion"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_signal_finds_its_own_row() {
        for (index, row) in ROWS.iter().enumerate() {
            assert_eq!(row.signal as usize, index, "{}", row.key);
            assert_eq!(Signal::named(row.key), Some(row.signal));
        }
        assert_eq!(Signal::named("confetti"), None);
    }

    #[test]
    fn a_change_is_named_by_its_empty_side() {
        assert_eq!(Signal::of_change(&(2..2), &(2..5)), Signal::LineInserted);
        assert_eq!(Signal::of_change(&(2..3), &(2..2)), Signal::LineDeleted);
        assert_eq!(Signal::of_change(&(2..3), &(2..3)), Signal::LineModified);
    }
}
