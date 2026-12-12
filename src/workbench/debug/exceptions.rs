use super::*;

// Picker input outlives a frame and potentially the focused debugger. Bind
// edits to the exact set of filters that was advertised when it opened.
pub(in crate::workbench) struct ExceptionEdit {
    session: String,
    revision: u64,
    filter: String,
    pub(super) label: String,
    pub(super) prompt: String,
}

impl Workbench {
    pub(in crate::workbench) fn edit_exception(
        &mut self,
        index: usize,
        condition: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) {
            return;
        }
        let (Some(session), Some(point)) =
            (&self.debug.session_id, self.debug.exceptions.get(index))
        else {
            return;
        };
        let edit = ExceptionEdit {
            session: session.clone(),
            revision: self.debug.exception_revision,
            filter: point.filter.clone(),
            label: point.label.clone(),
            prompt: point
                .condition_description
                .clone()
                .unwrap_or_else(|| "Exception condition".into()),
        };
        if !condition {
            self.change_exception(&edit, None);
        } else if point.supports_condition {
            let query = point.condition.clone().unwrap_or_default();
            self.pick_with_query(Picker::Debug(DebugInput::Exception(edit)), &query, w, cx);
            self.query
                .update(cx, |q, cx| q.set_selected_range(0..query.len(), cx));
        } else if point.condition.is_some() {
            self.change_exception(&edit, Some(""));
        }
    }

    pub(super) fn change_exception(&self, edit: &ExceptionEdit, value: Option<&str>) {
        if self.debug.session_id.as_ref() != Some(&edit.session)
            || self.debug.exception_revision != edit.revision
        {
            return;
        }
        self.send(json!({
            "type":"debug", "action":"exception", "sessionId":edit.session,
            "revision":edit.revision, "filter":edit.filter,
            "field":if value.is_some() {"condition"} else {"enabled"}, "value":value,
        }));
    }
}
