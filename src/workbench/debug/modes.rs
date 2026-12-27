//! How a debugger carries out a breakpoint, such as in hardware. The user can
//! choose if a debugger offers more than one way.
use super::*;
use host::debug::Mode;
use list::Row;

/// What a debugger calls the kind of a breakpoint.
fn target(row: &Row) -> Option<&'static str> {
    match row {
        Row::Source(_) | Row::Generated(_) => Some("source"),
        Row::Exception(_) => Some("exception"),
        Row::Instruction(_) => Some("instruction"),
        _ => None,
    }
}

impl Debugger {
    fn modes_for(&self, target: &'static str) -> impl Iterator<Item = &Mode> {
        let modes = self.modes.iter();
        modes.filter(move |mode| mode.applies_to.iter().any(|other| other == target))
    }

    pub(super) fn source_modes(&self) -> impl Iterator<Item = &Mode> {
        self.modes_for("source")
    }

    /// Whether there is something to choose from.
    pub(in crate::workbench) fn has_modes(&self, row: &Row) -> bool {
        target(row).is_some_and(|target| self.modes_for(target).count() > 1)
    }

    pub(in crate::workbench) fn mode_label<'a>(&'a self, mode: Option<&'a str>) -> Option<&'a str> {
        let mode = mode?;
        let known = self.modes.iter().find(|other| other.mode == mode);
        Some(known.map_or(mode, |known| known.label.as_str()))
    }
}

impl Workbench {
    pub(super) fn edit_mode(&mut self, row: &Row, cx: &mut Context<Self>) {
        if !self.debug.has_modes(row) || !self.require_trust_in_folder(cx) {
            return;
        }
        match row {
            Row::Source(id) | Row::Generated(id) | Row::Instruction(id) => {
                self.send(json!({"type":"debug","action":"mode","id":id}));
            }
            Row::Exception(filter) => self.send(json!({
                "type":"debug","action":"exceptionMode","filter":filter,
                "session":self.debug.exception_owner,"revision":self.debug.exception_revision,
            })),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_are_a_choice_only_for_the_kinds_with_more_than_one() {
        let mode = |mode: &str, targets: &[&str]| Mode {
            mode: mode.into(),
            label: mode.to_uppercase(),
            applies_to: targets.iter().map(|target| (*target).to_owned()).collect(),
        };
        let debug = Debugger {
            modes: vec![
                mode("soft", &["source", "exception"]),
                mode("hard", &["source"]),
            ],
            ..Default::default()
        };
        assert!(debug.has_modes(&Row::Source("a".into())));
        assert!(!debug.has_modes(&Row::Exception("a".into())));
        assert!(!debug.has_modes(&Row::Function("a".into())));
        assert_eq!(debug.mode_label(Some("hard")), Some("HARD"));
        assert_eq!(debug.mode_label(Some("gone")), Some("gone"));
        assert_eq!(debug.mode_label(None), None);
    }
}
