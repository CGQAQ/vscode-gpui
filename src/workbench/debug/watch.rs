//! The workspace owns the watch list. Only the current paused frame owns the
//! evaluated values, expandable references and permission to assign a value.
use super::*;
use crate::workbench::locale::say;

pub(in crate::workbench) enum DebugInput {
    Watch(Option<String>),
    Function(FunctionEdit),
    Data(DataEdit),
    Exception(exceptions::ExceptionEdit),
    Set {
        context: String,
        parent: Option<i64>,
        name: String,
    },
}

impl DebugInput {
    pub(in crate::workbench) fn title(&self) -> String {
        match self {
            Self::Function(action) => action.title(),
            Self::Data(action) => action.title().into(),
            Self::Exception(edit) => format!(
                "{} · Exception Condition — Leave empty to clear",
                edit.label
            ),
            Self::Watch(Some(_)) => "Edit Watch Expression".into(),
            Self::Watch(None) => "Add Watch Expression".into(),
            Self::Set { name, .. } => format!("Set Value · {name}"),
        }
    }

    pub(in crate::workbench) fn prompt(&self) -> &str {
        match self {
            Self::Function(action) => action.prompt(),
            Self::Data(action) => action.prompt(),
            Self::Exception(edit) => &edit.prompt,
            Self::Watch(_) => "Expression to evaluate when paused",
            Self::Set { .. } => "New value in the selected stack frame",
        }
    }
}

impl Variable {
    pub(super) fn pending(name: String) -> Self {
        Self {
            name,
            value: say("Not available").into(),
            ..Default::default()
        }
    }
}

impl Debugger {
    pub(in crate::workbench) fn restore_watches(&mut self, names: Vec<String>) {
        self.watches = names.into_iter().map(Variable::pending).collect();
    }

    pub(super) fn clear_values(&mut self) {
        self.context = None;
        self.variables.clear();
        self.asked.clear();
        self.value_links.borrow_mut().clear();
        self.renewed = (Some(std::time::Instant::now()), self.renewed.1 + 1);
        for item in &mut self.watches {
            *item = Variable::pending(std::mem::take(&mut item.name));
        }
    }

    pub(super) fn accept_watch(&mut self, context: String, item: Variable) {
        if self.context.as_ref() == Some(&context)
            && let Some(row) = self.watches.iter_mut().find(|row| row.name == item.name)
        {
            *row = item;
        }
    }
}

impl Workbench {
    pub(super) fn request_watch(&self, expression: &str) {
        if let Some(context) = &self.debug.context {
            self.send(
                json!({"type":"debug","action":"watch","expression":expression,"context":context}),
            );
        }
    }

    pub(super) fn refresh_watches(&self) {
        for watch in &self.debug.watches {
            self.request_watch(&watch.name);
        }
    }

    pub(in crate::workbench) fn edit_watch(
        &mut self,
        expression: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust_in_folder(cx) {
            return;
        }
        self.bring_inner(Inner::Watch, w, cx);
        let query = expression.unwrap_or_default();
        self.pick_with_query(
            Picker::Debug(DebugInput::Watch(expression.map(str::to_owned))),
            query,
            w,
            cx,
        );
        self.query
            .update(cx, |q, cx| q.set_selected_range(0..query.len(), cx));
    }

    pub(in crate::workbench) fn edit_debug_value(
        &mut self,
        parent: Option<i64>,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(context) = self.debug.context.clone() else {
            return;
        };
        let items = match parent {
            Some(id) => self.debug.variables.get(&id),
            None => Some(&self.debug.watches),
        };
        let Some(item) =
            items.and_then(|list| list.iter().find(|row| row.name == name && row.editable))
        else {
            return;
        };
        let text = item.value.clone();
        self.pick_with_query(
            Picker::Debug(DebugInput::Set {
                context,
                parent,
                name: name.to_owned(),
            }),
            &text,
            w,
            cx,
        );
        self.query
            .update(cx, |q, cx| q.set_selected_range(0..text.len(), cx));
    }

    pub(in crate::workbench) fn submit_debug_input(
        &mut self,
        input: DebugInput,
        query: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust_in_folder(cx) {
            return;
        }
        match input {
            DebugInput::Data(action) => self.change_data(&action, query, cx),
            DebugInput::Exception(edit) => self.change_exception(&edit, Some(query)),
            DebugInput::Function(action) => self.change_function(&action, query, cx),
            DebugInput::Watch(previous) => {
                let Some(name) = previous else {
                    return self.add_watch(query, cx);
                };
                let expression = query.trim();
                let mut watches = self.debug.watches.iter_mut();
                if expression.is_empty() || watches.any(|watch| watch.name == expression) {
                    return;
                }
                let mut watches = self.debug.watches.iter_mut();
                let Some(watch) = watches.find(|row| row.name == name) else {
                    return;
                };
                *watch = Variable::pending(expression.to_owned());
                self.debug.watch.list.chosen = Some(vec![expression.to_owned()]);
                self.request_watch(expression);
                cx.notify();
            }
            DebugInput::Set {
                context,
                parent,
                name,
            } => {
                if self.debug.context.as_ref() != Some(&context) {
                    self.message(
                        "warn",
                        "Debug frame changed. Reopen Set Value in the current frame.",
                        cx,
                    );
                    return;
                }
                self.send(json!({"type":"debug","action":"setValue","context":context,"parent":parent,"name":name,"value":query}));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watch_results_belong_to_the_current_frame_only() {
        let mut debug = Debugger::default();
        debug.restore_watches(vec!["count".into()]);
        debug.context = Some("current".into());
        let result = || Variable {
            name: "count".into(),
            value: "7".into(),
            reference: 5,
            editable: true,
            evaluated: true,
            ..Default::default()
        };
        debug.accept_watch("old".into(), result());
        assert_eq!(debug.watches[0].reference, 0);
        debug.accept_watch("current".into(), result());
        assert_eq!(debug.watches[0].value, "7");
        debug.reset();
        assert_eq!(debug.watches[0].name, "count");
        assert_eq!(debug.watches[0].reference, 0);
        assert!(!debug.watches[0].editable);
        debug.accept_watch("current".into(), result());
        assert_eq!(debug.watches[0].value, "Not available");
    }
}
