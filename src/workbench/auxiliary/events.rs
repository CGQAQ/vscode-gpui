//! What extensions send reaches the main window, which has their views. Only
//! what belongs to the active editor or asks the user something goes to the
//! window with that editor, since the keyboard is there.
use super::*;
use anyhow::Context as _;
use gpui::AsyncApp;
use host::Event;

fn follows_editor(event: &Event) -> bool {
    if let Event::NativeCommand { id, .. } = event {
        return !routes::about_main_window(id);
    }
    matches!(
        event,
        // Suggestions, hints and actions at the cursor.
        Event::Completions { .. }
            | Event::CompletionsChanged
            | Event::CompletionDropped { .. }
            | Event::CompletionEdit { .. }
            | Event::SnippetTransformed { .. }
            | Event::TriggerSuggest { .. }
            | Event::Signatures { .. }
            | Event::TriggerSignature
            | Event::InlineCompletions { .. }
            | Event::InlineAction { .. }
            | Event::InlineCompletionEdit { .. }
            | Event::RefreshInlineCompletions { .. }
            | Event::DismissInlinePreview { .. }
            | Event::Lookup { .. }
            | Event::HoverParts { .. }
            | Event::HoverChanged { .. }
            | Event::CodeActions { .. }
            | Event::CodeActionList { .. }
            | Event::ColorPresentations { .. }
            | Event::LinkedEditing { .. }
            | Event::SmartSelect { .. }
            | Event::SelectionRanges { .. }
            | Event::DefaultPaste { .. }
            | Event::TransferChoices { .. }
            | Event::TransferWait { .. }
            // Places in texts.
            | Event::ShowLocations { .. }
            | Event::FindReferences { .. }
            | Event::NavigateHighlight { .. }
            | Event::NavigateScmChange { .. }
            | Event::OpenDocumentLink
            | Event::GotoSymbol
            | Event::DocumentSymbols { .. }
            | Event::WorkspaceSymbols { .. }
            | Event::WorkspaceSymbol { .. }
            | Event::ShowAllSymbols
            | Event::Open { .. }
            | Event::Selection { .. }
            | Event::RevealRange { .. }
            // Commands and changes.
            | Event::EditorCommand { .. }
            | Event::EditorViewCommand { .. }
            | Event::EditorPicker { .. }
            | Event::FoldingCommand { .. }
            | Event::Edit { .. }
            | Event::Formatters { .. }
            // Lists and questions.
            | Event::QuickOpen { .. }
            | Event::Pick { .. }
            | Event::DismissPick { .. }
            | Event::CloseQuickInput { .. }
            | Event::RenameSuggestions { .. }
            | Event::ModalMessage { .. }
    )
}

impl Workbench {
    /// Do what an extension asks for, in the window that it is about.
    pub(in crate::workbench) fn hear(
        this: &WeakEntity<Self>,
        event: Event,
        cx: &mut AsyncApp,
        heard: impl FnOnce(&mut Self, Event, &mut Window, &mut Context<Self>),
    ) -> anyhow::Result<()> {
        let entity = this.upgrade().context("the workbench is closed")?;
        let window = entity.read_with(cx, |app, _| {
            let front = app.groups.front_window();
            let elsewhere = front != MAIN && follows_editor(&event);
            elsewhere.then(|| app.handle_of(front, entity.entity_id()))
        });
        let window = window.flatten();
        bound::enter(&entity, window, cx, |app, w, cx| heard(app, event, w, cx))
    }
}
