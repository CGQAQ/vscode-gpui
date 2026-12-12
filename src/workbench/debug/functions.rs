//! Function breakpoints have no source location and can share a symbol name.
//! Address edits by identity so a delayed picker cannot edit a different row.
use super::*;
use gpui_kit::component::native_menu::NativeMenu;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum FunctionField {
    FunctionName,
    Condition,
    HitCondition,
    Enabled,
    Remove,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct FunctionEdit {
    id: Option<String>,
    field: FunctionField,
}

impl FunctionEdit {
    pub(super) fn add() -> Self {
        Self {
            id: None,
            field: FunctionField::FunctionName,
        }
    }

    pub(in crate::workbench) fn at(id: &str, field: FunctionField) -> Self {
        Self {
            id: Some(id.to_owned()),
            field,
        }
    }

    pub(super) fn title(&self) -> String {
        match self.field {
            FunctionField::FunctionName if self.id.is_none() => "Add Function Breakpoint",
            FunctionField::FunctionName => "Edit Function Breakpoint",
            FunctionField::Condition => "Breakpoint Condition — Leave empty to clear",
            FunctionField::HitCondition => "Hit Count — Leave empty to clear",
            FunctionField::Enabled | FunctionField::Remove => unreachable!(),
        }
        .into()
    }

    pub(super) fn prompt(&self) -> &'static str {
        match self.field {
            FunctionField::FunctionName => "Enter the name of the function to break on",
            FunctionField::Condition => "Expression that must evaluate to true",
            FunctionField::HitCondition => "Hit count or expression supported by your debugger",
            FunctionField::Enabled | FunctionField::Remove => unreachable!(),
        }
    }

    fn apply(&self, functions: &mut Vec<FunctionBreakpoint>, value: &str) {
        let value = value.trim();
        if self.field == FunctionField::FunctionName && value.is_empty() {
            return;
        }
        let Some(id) = &self.id else {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let id = loop {
                let id = format!("native-function-{}", NEXT.fetch_add(1, Ordering::Relaxed));
                if !functions.iter().any(|point| point.id == id) {
                    break id;
                }
            };
            functions.push(FunctionBreakpoint {
                id,
                function_name: value.to_owned(),
                enabled: true,
                ..Default::default()
            });
            return;
        };
        let Some(index) = functions.iter().position(|point| &point.id == id) else {
            return;
        };
        let point = &mut functions[index];
        let optional = || (!value.is_empty()).then(|| value.to_owned());
        match self.field {
            FunctionField::FunctionName => point.function_name = value.to_owned(),
            FunctionField::Condition => point.condition = optional(),
            FunctionField::HitCondition => point.hit_condition = optional(),
            FunctionField::Enabled => point.enabled = !point.enabled,
            FunctionField::Remove => {
                functions.remove(index);
                return;
            }
        }
        point.verified = None;
        point.message = None;
    }
}

pub(in crate::workbench) fn function_menu(id: &str) -> NativeMenu {
    let mut menu = NativeMenu::new();
    for (field, title) in [
        (FunctionField::FunctionName, "Edit Function Name…"),
        (FunctionField::Condition, "Breakpoint Condition…"),
        (FunctionField::HitCondition, "Hit Count…"),
    ] {
        menu = menu.menu(title, Box::new(FunctionEdit::at(id, field)));
    }
    menu
}

impl Debugger {
    pub(in crate::workbench) fn restore_functions(&mut self, mut items: Vec<FunctionBreakpoint>) {
        let mut ids = std::collections::HashSet::new();
        items.retain_mut(|item| {
            item.verified = None;
            item.message = None;
            !item.id.is_empty()
                && !item.function_name.trim().is_empty()
                && ids.insert(item.id.clone())
        });
        self.functions = items;
    }
}

impl Workbench {
    pub(in crate::workbench) fn edit_function(
        &mut self,
        action: &FunctionEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) {
            return;
        }
        let mut query = String::new();
        if let Some(id) = &action.id {
            let Some(bp) = self.debug.functions.iter().find(|bp| &bp.id == id) else {
                return;
            };
            query = match action.field {
                FunctionField::FunctionName => bp.function_name.clone(),
                FunctionField::Condition => bp.condition.clone().unwrap_or_default(),
                FunctionField::HitCondition => bp.hit_condition.clone().unwrap_or_default(),
                FunctionField::Enabled | FunctionField::Remove => {
                    self.change_function(action, "", cx);
                    return;
                }
            };
        }
        self.show_side(Sidebar::Debug, window, cx);
        self.debug.collapsed[2] = false;
        self.pick_with_query(
            Picker::Debug(DebugInput::Function(action.clone())),
            &query,
            window,
            cx,
        );
        self.query
            .update(cx, |q, cx| q.set_selected_range(0..query.len(), cx));
    }

    pub(super) fn change_function(
        &mut self,
        action: &FunctionEdit,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_some() {
            self.send(json!({"type":"debug","action":"function","id":action.id,"field":action.field,"value":value}));
        } else {
            action.apply(&mut self.debug.functions, value);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FunctionField::*;

    #[test]
    fn function_edits_keep_distinct_ids_and_reject_invalid_names_and_stale_edits() {
        let mut points = vec![];
        FunctionEdit::add().apply(&mut points, "  ");
        assert!(points.is_empty());
        FunctionEdit::add().apply(&mut points, "run");
        FunctionEdit::add().apply(&mut points, "run");
        let id = points[1].id.clone();
        assert_ne!(points[0].id, id);
        let edit = |field| FunctionEdit::at(&id, field);
        edit(Condition).apply(&mut points, "x > 0");
        edit(HitCondition).apply(&mut points, "3");
        edit(Enabled).apply(&mut points, "");
        edit(FunctionName).apply(&mut points, " runAgain ");
        edit(FunctionName).apply(&mut points, "");
        assert_eq!(points[1].function_name, "runAgain");
        assert!(!points[1].enabled);
        assert_eq!(points[1].condition.as_deref(), Some("x > 0"));
        edit(Condition).apply(&mut points, " ");
        assert!(points[1].condition.is_none());
        assert_eq!(points[1].hit_condition.as_deref(), Some("3"));
        edit(Remove).apply(&mut points, "");
        edit(FunctionName).apply(&mut points, "stale");
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].function_name, "run");
    }

    #[test]
    fn persisted_functions_keep_options_and_drop_invalid_duplicates_and_session_binding() {
        let mut debug = Debugger::default();
        let bp = FunctionBreakpoint {
            id: "extension".into(),
            function_name: "f".into(),
            condition: Some("x".into()),
            hit_condition: Some("2".into()),
            enabled: false,
            verified: Some(false),
            message: Some("unbound".into()),
            ..Default::default()
        };
        let value = json!([bp, bp, FunctionBreakpoint::default()]);
        assert!(value[0].get("verified").is_none() && value[0].get("message").is_none());
        debug.restore_functions(serde_json::from_value(value).unwrap());
        assert_eq!(debug.functions.len(), 1);
        assert!(!debug.functions[0].enabled);
        assert_eq!(debug.functions[0].condition.as_deref(), Some("x"));
        assert_eq!(debug.functions[0].hit_condition.as_deref(), Some("2"));
        debug.functions[0].verified = Some(true);
        debug.reset();
        assert_eq!(debug.functions[0].verified, None);
    }
}
