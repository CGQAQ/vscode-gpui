//! The commands for a suggestion at the cursor. Keys and extensions run them.
use super::InlineAction;

pub const COMMIT: &str = "editor.action.inlineSuggest.commit";
pub const WORD: &str = "editor.action.inlineSuggest.acceptNextWord";
pub const LINE: &str = "editor.action.inlineSuggest.acceptNextLine";
pub const NEXT: &str = "editor.action.inlineSuggest.showNext";
pub const PREVIOUS: &str = "editor.action.inlineSuggest.showPrevious";
pub const HIDE: &str = "editor.action.inlineSuggest.hide";
pub const JUMP: &str = "editor.action.inlineSuggest.jump";
pub const OTHER: &str = "editor.action.inlineSuggest.commitAlternativeAction";

pub fn action(id: &str) -> Option<InlineAction> {
    Some(match id {
        COMMIT => InlineAction::Commit,
        WORD => InlineAction::AcceptNextWord,
        LINE => InlineAction::AcceptNextLine,
        NEXT => InlineAction::ShowNext,
        PREVIOUS => InlineAction::ShowPrevious,
        HIDE => InlineAction::Hide,
        JUMP => InlineAction::Jump,
        OTHER => InlineAction::CommitAlternativeAction,
        _ => return None,
    })
}
