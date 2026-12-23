//! A sequence validates one snapshot before touching an editor. All steps
//! then run in the same GPUI update, without waiting for host round trips.
use super::*;
use host::{DraftHistory, EditStep, SequenceTarget};

fn valid(steps: &[EditStep]) -> bool {
    !steps.is_empty()
        && steps
            .iter()
            .all(|s| s.text.len() <= 16 * 1024 * 1024 && !s.text.contains('\0'))
        && steps.iter().map(|s| s.text.len()).sum::<usize>() <= 64 * 1024 * 1024
}

// A draft can be edited before its first showTextDocument. Prime its native
// history before installing change listeners, without replaying host events.
pub(super) fn restore_draft(
    seed: DraftHistory,
    state: &mut EditorState,
    final_text: &str,
    final_crlf: bool,
    w: &mut Window,
    cx: &mut Context<EditorState>,
) -> document::EolHistory {
    let mut history = document::EolHistory::default();
    if !valid(&seed.steps)
        || !seed
            .steps
            .last()
            .is_some_and(|s| s.crlf == final_crlf && s.text.replace("\r\n", "\n") == final_text)
    {
        return history;
    }
    let mut text: SharedString = seed.text.replace("\r\n", "\n").into();
    let mut crlf = seed.crlf;
    state.set_value(text.clone(), w, cx);
    for step in seed.steps {
        let next: SharedString = step.text.replace("\r\n", "\n").into();
        if text == next && crlf == step.crlf {
            continue;
        }
        history.workspace_step(step.undo_stop_before, step.undo_stop_after);
        if text == next {
            history.push();
        } else {
            history.text_changed(&text, &next, crlf != step.crlf);
            state.replace_all(next.clone(), w, cx);
            text = next;
        }
        crlf = step.crlf;
    }
    history
}

impl Workbench {
    fn sequence_target(
        &mut self,
        target: SequenceTarget,
        last: &EditStep,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        match target {
            SequenceTarget::File {
                path,
                version,
                original,
                encoding,
            } => {
                let change = host::Change {
                    path,
                    version,
                    original,
                    encoding,
                    text: last.text.clone(),
                    crlf: Some(last.crlf),
                    tab_id: None,
                    tabstops: Vec::new(),
                    selection: None,
                    spans: Vec::new(),
                    format: None,
                };
                let (change, saved) = self.stage_changes(vec![change], None, cx).ok()?.pop()?;
                match saved {
                    Some(file) => Some(self.add_doc(Some(change.path), file, w, cx)),
                    None => self.text_index(self.key_index(&change.path)?),
                }
            }
            SequenceTarget::Virtual {
                uri,
                model,
                version,
            } => {
                let change = host::VirtualChange {
                    uri,
                    model,
                    version,
                    text: last.text.clone(),
                    crlf: Some(last.crlf),
                    spans: Vec::new(),
                    reload: None,
                    writable: true,
                    force: false,
                };
                if !self.validate_virtual_edits(std::slice::from_ref(&change), cx) {
                    return None;
                }
                self.tabs
                    .iter()
                    .position(|tab| matches!(tab, Tab::Virtual(doc) if doc.uri == change.uri))
            }
        }
    }

    pub(super) fn workspace_edit_sequence(
        &mut self,
        target: SequenceTarget,
        steps: Vec<EditStep>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !valid(&steps) {
            return false;
        }
        if let SequenceTarget::File { path, version, .. } = &target
            && let Some(key) = self.key_index(path)
            && matches!(self.tabs[key], Tab::Notebook(_))
        {
            // Undo in a cell takes back all steps at once.
            let last = steps.last().unwrap();
            return self.edit_cell(path.clone(), *version, last.text.clone(), w, cx);
        }
        let Some(ix) = self.sequence_target(target, steps.last().unwrap(), w, cx) else {
            return false;
        };
        let editor = self.tabs[ix].editor().unwrap().clone();
        let mut applied = false;
        for step in steps {
            let text = step.text.replace("\r\n", "\n");
            let changed = editor.read(cx).value().as_ref() != text;
            let (current, history) = self.tabs[ix].eol_state().unwrap();
            if !changed && *current == step.crlf {
                continue;
            }
            applied = true;
            history.workspace_step(step.undo_stop_before, step.undo_stop_after);
            if !changed {
                self.change_eol(ix, step.crlf, w, cx);
                continue;
            }
            self.edit_for_extension(ix, &text, &step.spans, None, w, cx);
            self.tabs[ix].text_mut().unwrap().snippet = None;
            self.changed_with_eol(ix, Some(step.crlf), w, cx);
        }
        applied
    }
}
