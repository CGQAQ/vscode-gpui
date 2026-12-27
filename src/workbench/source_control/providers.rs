//! Provider handles live for a single host session. Each provider owns its
//! own input entity so switching repositories preserves undo, selection and drafts.
use super::*;
use gpui_kit::component::input::TextareaState;
use host::scm::Provider;

#[derive(Default)]
pub(in crate::workbench) struct Providers {
    pub active: Option<usize>,
    pub entries: BTreeMap<usize, Entry>,
}

pub(in crate::workbench) struct Entry {
    pub model: Box<Provider>,
    pub input: Entity<TextareaState>,
    sent: Option<(u64, SharedString, usize)>,
    /// Counts the models, so that the list knows when to change.
    pub serial: u64,
}

impl Entry {
    pub(in crate::workbench) fn matches_input(
        &self,
        text: &str,
        cursor: Option<usize>,
        cx: &gpui::App,
    ) -> bool {
        let input = self.input.read(cx);
        input.value().as_ref() == text
            && cursor.is_none_or(|pos| {
                text.get(..input.selected_range().start)
                    .is_some_and(|prefix| prefix.encode_utf16().count() == pos)
            })
    }
}

impl Workbench {
    pub(in crate::workbench) fn update_provider(
        &mut self,
        handle: usize,
        provider: Option<Box<Provider>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut model) = provider else {
            self.changes.forget(Some(handle));
            self.scm.entries.remove(&handle);
            if self.scm.active == Some(handle) {
                // Keep the active handle valid even if the workspace root
                // changed and the host is no longer trusted for new actions.
                self.scm.active = None;
                self.send(json!({"type":"scm", "op":"select", "handle":null}));
            }
            return;
        };
        let place = (model.label.clone(), model.root.clone().unwrap_or_default());
        if let Some(entry) = self.scm.entries.get_mut(&handle) {
            let mut replaced = None;
            // Group refreshes can be in flight while the user is typing.
            // Only explicit input replacements receive a new revision.
            entry.input.update(cx, |input, cx| {
                if entry.model.input.revision != model.input.revision
                    && input.value().as_ref() != model.input.text
                {
                    replaced = Some(input.value());
                    input.set_value(model.input.text.clone(), window, cx);
                }
                if entry.model.input.placeholder != model.input.placeholder {
                    input.set_placeholder(model.input.placeholder.clone(), window, cx);
                }
            });
            if !entry.matches_input(&model.input.text, model.input.cursor, cx) {
                model.input.validation = None;
            }
            let text = replaced.map(|before| (before, model.input.text.clone()));
            entry.model = model;
            entry.serial += 1;
            if let Some((before, after)) = text {
                self.message_replaced(place, &before, &after);
            }
            return;
        }
        let input = self.message_field(&place, &model.input.placeholder, window, cx);
        if !model.input.text.is_empty() {
            let text = model.input.text.clone();
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        // An extension has to know the message that the last session left.
        let kept = input.read(cx).value();
        if model.input.text.is_empty() && !kept.is_empty() && model.input.visible {
            self.send(json!({"type":"scm", "op":"input", "handle":handle,
                "text": kept.as_ref(), "revision": model.input.revision,
                "cursor": kept.encode_utf16().count()}));
        }
        // Validators depend on the selection as well as draft changes.
        cx.observe(&input, move |app, _, cx| app.scm_input(handle, false, cx))
            .detach();
        self.scm.entries.insert(
            handle,
            Entry {
                input,
                sent: None,
                model,
                serial: 0,
            },
        );
    }

    pub(in crate::workbench) fn select_provider(
        &mut self,
        handle: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust_in_folder(cx)
            || handle.is_some_and(|id| !self.scm.entries.contains_key(&id))
        {
            return;
        }
        self.show_provider(handle, cx);
    }

    pub(super) fn show_provider(&mut self, handle: Option<usize>, cx: &mut Context<Self>) {
        self.scm.active = handle;
        if let Some(id) = handle {
            self.scm_input(id, false, cx);
        }
        self.send(json!({"type":"scm", "op":"select", "handle":handle}));
        cx.notify();
    }

    pub(in crate::workbench) fn scm_input(
        &mut self,
        handle: usize,
        accept: bool,
        cx: &mut Context<Self>,
    ) {
        if self.scm.active != Some(handle) || !self.require_trust_in_folder(cx) {
            return;
        }
        let Some(entry) = self.scm.entries.get_mut(&handle) else {
            return;
        };
        let model = &mut entry.model;
        let input = entry.input.read(cx);
        if !model.input.visible
            || !model.input.enabled
            || input.is_composing()
            || (accept && model.accept.is_none())
        {
            return;
        }
        let text = input.value();
        let offset = input.selected_range().start;
        let revision = model.input.revision;
        let command_version = model.command_version;
        let state = (revision, text.clone(), offset);
        let changed = entry.sent.as_ref() != Some(&state);
        if changed {
            if entry.sent.is_some() && model.input.validation.take().is_some() {
                cx.notify();
            }
            entry.sent = Some(state);
            let place = (model.label.clone(), model.root.clone().unwrap_or_default());
            self.note_message(place, &text);
            let Some(prefix) = text.get(..offset) else {
                return;
            };
            self.send(json!({"type":"scm", "op":"input", "handle":handle,
                "text": text.as_ref(), "revision":revision, "cursor":prefix.encode_utf16().count()}));
        }
        if accept {
            self.send(json!({"type":"scm","op":"accept","handle":handle,
                "text":text.as_ref(),"revision":revision,"commandVersion":command_version}));
        }
    }

    pub(in crate::workbench) fn scm_resource(
        &mut self,
        handle: usize,
        group: usize,
        resource: usize,
        keeps_focus: bool,
        cx: &mut Context<Self>,
    ) {
        if self.scm.active == Some(handle) && self.require_trust_in_folder(cx) {
            self.send(
                json!({"type":"scm","op":"resource","handle":handle,"group":group,
                "resource":resource,"preserveFocus":keeps_focus}),
            );
        }
    }

    pub(in crate::workbench) fn browse_scm_provider(
        &mut self,
        handle: usize,
        op: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.scm.active == Some(handle)
            && self.scm.entries.get(&handle).is_some_and(|entry| match op {
                "history" => entry.model.has_history_provider,
                "artifacts" => entry.model.has_artifact_provider,
                _ => false,
            })
            && self.require_trust_in_folder(cx)
        {
            self.send(json!({"type":"scm","op":op,"handle":handle}));
        }
    }

    pub(in crate::workbench) fn scm_status_command(
        &mut self,
        handle: usize,
        index: usize,
        version: u64,
        cx: &mut Context<Self>,
    ) {
        if self.scm.active == Some(handle)
            && self.scm.entries.get(&handle).is_some_and(|entry| {
                entry.model.status_version == version && index < entry.model.status.len()
            })
            && self.require_trust_in_folder(cx)
        {
            self.send(
                json!({"type":"scm","op":"status","handle":handle,"index":index,
                "statusVersion":version}),
            );
        }
    }

    pub(in crate::workbench) fn scm_count(&self) -> u64 {
        let setting = self.settings.get("scm.countBadge", "");
        match setting.as_str() {
            Some("off") => return 0,
            Some("focused") => {
                let entry = self.scm.active.and_then(|id| self.scm.entries.get(&id));
                return entry.map_or_else(|| self.own_count(), |entry| entry.model.count);
            }
            _ => {}
        }
        let own = self.own_count() + self.other_changes();
        self.scm
            .entries
            .values()
            .fold(own, |count, entry| count.saturating_add(entry.model.count))
    }
}
