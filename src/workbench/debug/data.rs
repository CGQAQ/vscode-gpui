//! Ask about a variable only while the original frame is still selected.
//! Bound breakpoints then live independently of the variable tree.
use super::*;
use gpui_kit::component::native_menu::NativeMenu;
use host::debug::AccessType;

impl DataBreakpoint {
    pub(in crate::workbench) fn summary(&self) -> String {
        let access = match self.access_type {
            Some(AccessType::Read) => "Read",
            Some(AccessType::Write) => "Write",
            Some(AccessType::ReadWrite) => "Read or write",
            None => "Access",
        };
        let extra = points::summary(&self.message, &self.condition, &self.hit_condition, &None);
        if extra.is_empty() {
            access.into()
        } else {
            format!("{access} · {extra}")
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum DataField {
    Condition,
    HitCondition,
    Address,
    Enabled,
    Remove,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct DataEdit {
    id: String,
    field: DataField,
}

impl DataEdit {
    pub(in crate::workbench) fn at(id: &str, field: DataField) -> Self {
        Self {
            id: id.to_owned(),
            field,
        }
    }

    pub(super) fn title(&self) -> &'static str {
        match self.field {
            DataField::Condition => "Data Breakpoint Condition — Leave empty to clear",
            DataField::HitCondition => "Hit Count — Leave empty to clear",
            DataField::Address | DataField::Enabled | DataField::Remove => unreachable!(),
        }
    }

    pub(super) fn prompt(&self) -> &'static str {
        match self.field {
            DataField::Condition => "Expression that must evaluate to true",
            DataField::HitCondition => "Hit count or expression supported by your debugger",
            DataField::Address | DataField::Enabled | DataField::Remove => unreachable!(),
        }
    }
}

pub(in crate::workbench) fn data_menu(id: &str, address: bool) -> NativeMenu {
    let mut menu = NativeMenu::new();
    if address {
        let edit = DataEdit::at(id, DataField::Address);
        menu = menu.menu("Edit Address…", Box::new(edit));
    }
    menu.menu(
        "Breakpoint Condition…",
        Box::new(DataEdit::at(id, DataField::Condition)),
    )
    .menu(
        "Hit Count…",
        Box::new(DataEdit::at(id, DataField::HitCondition)),
    )
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct DataTarget {
    parent: Option<i64>,
    name: String,
    context: String,
    /// The debugger asks which one if there is none.
    pub(super) access: Option<AccessType>,
}

impl Debugger {
    pub(in crate::workbench) fn persisted_data(&self) -> Vec<DataBreakpoint> {
        self.data
            .iter()
            .filter(|bp| bp.can_persist)
            .cloned()
            .collect()
    }

    pub(in crate::workbench) fn restore_data(&mut self, mut data: Vec<DataBreakpoint>) {
        let mut ids = std::collections::HashSet::new();
        data.retain_mut(|bp| {
            bp.verified = None;
            bp.message = None;
            bp.can_persist
                && !bp.id.is_empty()
                && !bp.label.is_empty()
                && !bp.data_id.is_empty()
                && !bp.debug_type.is_empty()
                && ids.insert(bp.id.clone())
        });
        self.data = data;
    }

    pub(in crate::workbench) fn data_target(
        &self,
        parent: Option<i64>,
        item: &Variable,
    ) -> Option<DataTarget> {
        // Scopes use parent zero. A Watch root has no parent and can only
        // be resolved by expression after a successful frame evaluation.
        if item.visualization.is_some()
            || parent.is_some_and(|id| id <= 0)
            || (parent.is_none() && !item.evaluated)
        {
            return None;
        }
        if self.supports_data && self.status == Status::Paused {
            Some(DataTarget {
                parent,
                name: item.name.clone(),
                context: self.context.clone()?,
                access: None,
            })
        } else {
            None
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn add_data(
        &mut self,
        target: &DataTarget,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.require_trust(cx)
            && self.debug.supports_data
            && self.debug.context.as_ref() == Some(&target.context)
            && match target.parent {
                Some(id) => self
                    .debug
                    .variables
                    .get(&id)
                    .is_some_and(|items| items.iter().any(|i| i.name == target.name)),
                None => self
                    .debug
                    .watches
                    .iter()
                    .any(|item| item.name == target.name && item.evaluated),
            }
        {
            self.debug.collapsed[2] = false;
            self.send(
                json!({"type":"debug","action":"dataInfo","context":target.context,
                "parent":target.parent, "name":target.name, "accessType":target.access}),
            );
            cx.notify();
        }
    }

    pub(in crate::workbench) fn edit_data(
        &mut self,
        action: &DataEdit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) {
            return;
        }
        if action.field == DataField::Address {
            return self.ask_memory(Some(&list::Row::Data(action.id.clone())), w, cx);
        }
        let Some(bp) = self.debug.data.iter().find(|bp| bp.id == action.id) else {
            return;
        };
        let query = match action.field {
            DataField::Condition => bp.condition.clone().unwrap_or_default(),
            DataField::HitCondition => bp.hit_condition.clone().unwrap_or_default(),
            _ => {
                self.change_data(action, "", cx);
                return;
            }
        };
        self.pick_with_query(
            Picker::Debug(DebugInput::Data(action.clone())),
            &query,
            w,
            cx,
        );
        self.query
            .update(cx, |q, cx| q.set_selected_range(0..query.len(), cx));
    }

    pub(super) fn change_data(&mut self, action: &DataEdit, value: &str, cx: &mut Context<Self>) {
        if self.host.is_some() {
            self.send(json!({"type":"debug","action":"data","id":action.id,"field":action.field,"value":value}));
        } else if let Some(ix) = self.debug.data.iter().position(|bp| bp.id == action.id) {
            let bp = &mut self.debug.data[ix];
            let value = (!value.trim().is_empty()).then(|| value.trim().to_owned());
            match action.field {
                DataField::Condition => bp.condition = value,
                DataField::HitCondition => bp.hit_condition = value,
                DataField::Enabled => bp.enabled = !bp.enabled,
                DataField::Remove => {
                    self.debug.data.remove(ix);
                }
                DataField::Address => {}
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_and_watch_targets_require_data_capability_and_an_active_frame() {
        let mut debug = Debugger {
            context: Some("frame".into()),
            status: Status::Paused,
            ..Default::default()
        };
        let mut item = Variable::pending("count".into());
        assert!(debug.data_target(Some(1), &item).is_none());
        debug.supports_data = true;
        assert!(debug.data_target(Some(0), &item).is_none());
        assert!(debug.data_target(Some(1), &item).is_some());
        item.visualization = Some(-1);
        assert!(debug.data_target(Some(1), &item).is_none());
        item.visualization = None;
        assert!(debug.data_target(None, &item).is_none());
        item.evaluated = true;
        assert!(debug.data_target(None, &item).is_some());
        debug.clear_stack();
        assert!(debug.data_target(None, &item).is_none());
        assert!(debug.data_target(Some(1), &item).is_none());
    }

    #[test]
    fn transient_ids_and_verification_do_not_survive_adapter_exit_or_recovery() {
        let mut debug = Debugger::default();
        let point = DataBreakpoint {
            id: "one".into(),
            label: "count".into(),
            debug_type: "counter".into(),
            data_id: "counter:count".into(),
            can_persist: true,
            access_type: Some(AccessType::ReadWrite),
            verified: Some(true),
            message: Some("address".into()),
            ..Default::default()
        };
        debug.data.push(point.clone());
        debug.data.push(DataBreakpoint {
            id: "two".into(),
            can_persist: false,
            ..point
        });
        let saved = json!(debug.persisted_data());
        assert_eq!(saved.as_array().unwrap().len(), 1);
        assert_eq!(saved[0]["accessType"], "readWrite");
        assert!(saved[0].get("verified").is_none() && saved[0].get("message").is_none());
        debug.reset();
        assert_eq!(debug.data.len(), 1);
        assert!(debug.data[0].verified.is_none());
        let restored: Vec<DataBreakpoint> = serde_json::from_value(saved).unwrap();
        assert_eq!(debug.data, restored);
    }
}
