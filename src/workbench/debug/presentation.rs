use super::{Debugger, Status, Workbench, host};
use host::debug::Session;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::workbench) enum Toolbar {
    Floating,
    Docked,
    CommandCenter,
    Hidden,
}

pub(in crate::workbench) struct SessionRow<'a> {
    pub depth: usize,
    pub members: Vec<&'a Session>,
}

impl Debugger {
    pub(in crate::workbench) fn active_session(&self) -> Option<&Session> {
        self.sessions
            .iter()
            .find(|s| Some(&s.id) == self.session_id.as_ref())
    }

    pub(in crate::workbench) fn toolbar(&self, location: Option<&str>) -> Toolbar {
        if self.status == Status::Idle || self.sessions.iter().all(|s| s.suppress_toolbar) {
            return Toolbar::Hidden;
        }
        match location {
            Some("hidden") => Toolbar::Hidden,
            Some("docked") => Toolbar::Docked,
            Some("commandCenter") => Toolbar::CommandCenter,
            _ => Toolbar::Floating,
        }
    }

    pub(in crate::workbench) fn color_status(&self) -> bool {
        matches!(self.status, Status::Running | Status::Paused)
            && self
                .sessions
                .iter()
                .any(|s| !s.no_debug && !s.suppress_statusbar)
    }

    // The picker treats the parent of a compact session as a group label.
    // Keep the parent addressable by ID, including for lifecycle management.
    pub(super) fn next_session(&self) -> Option<&str> {
        let current = self.session_id.as_deref()?;
        let at = self.sessions.iter().position(|s| s.id == current)?;
        self.sessions[at + 1..]
            .iter()
            .chain(&self.sessions[..at])
            .find(|s| {
                !self
                    .sessions
                    .iter()
                    .any(|child| child.compact && child.parent.as_ref() == Some(&s.id))
            })
            .map(|s| s.id.as_str())
    }

    // A launch can interleave independent groups. Walk the actual parent IDs
    // and fold only single-child chains. A surviving orphan is a root.
    pub(in crate::workbench) fn session_rows(&self) -> Vec<SessionRow<'_>> {
        let mut rows: Vec<SessionRow<'_>> = Vec::new();
        let mut stack: Vec<_> = self
            .sessions
            .iter()
            .rev()
            .filter(|s| {
                !self
                    .sessions
                    .iter()
                    .any(|p| s.parent.as_ref() == Some(&p.id))
            })
            .map(|s| (s, 0, false))
            .collect();
        while let Some((session, depth, fold)) = stack.pop() {
            if fold && let Some(row) = rows.last_mut() {
                row.members.push(session);
            } else {
                rows.push(SessionRow {
                    depth,
                    members: vec![session],
                });
            }
            let children: Vec<_> = self
                .sessions
                .iter()
                .filter(|s| s.parent.as_ref() == Some(&session.id))
                .collect();
            let single = children.len() == 1;
            for child in children.into_iter().rev() {
                let fold = single && child.compact;
                stack.push((child, depth + usize::from(!fold), fold));
            }
        }
        rows
    }
}

impl Workbench {
    pub(in crate::workbench) fn debug_toolbar_location(&self) -> Toolbar {
        self.debug
            .toolbar(self.settings.get("debug.toolBarLocation", "").as_str())
    }

    pub(in crate::workbench) fn debug_status_item(&self) -> bool {
        match self.settings.get("debug.showInStatusBar", "").as_str() {
            Some("never") => false,
            Some("always") => true,
            _ => self.debug.last_launch.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn group() -> Debugger {
        Debugger {
            status: Status::Running, session_id: Some("p".into()),
            sessions: serde_json::from_value(json!([
                {"id":"p","name":"Server","status":"running","suppressDebugToolbar":true,"suppressDebugStatusbar":true},
                {"id":"other","name":"Other","status":"running","noDebug":true,"suppressDebugToolbar":true},
                {"id":"c","name":"Child","status":"paused","parent":"p","compact":true},
                {"id":"cc","name":"Worker","status":"paused","parent":"c","compact":true}
            ])).unwrap(), ..Default::default()
        }
    }

    #[test]
    fn compact_chains_keep_identities_and_expand_on_siblings_and_orphans() {
        let mut d = group();
        let labels = |d: &Debugger| {
            d.session_rows()
                .into_iter()
                .map(|r| {
                    (
                        r.depth,
                        r.members
                            .iter()
                            .map(|s| s.id.clone())
                            .collect::<Vec<_>>()
                            .join("/"),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&d), [(0, "p/c/cc".into()), (0, "other".into())]);
        d.session_id = Some("other".into());
        assert_eq!(d.next_session(), Some("cc"));
        d.sessions[1].parent = Some("p".into());
        assert_eq!(
            labels(&d),
            [(0, "p".into()), (1, "other".into()), (1, "c/cc".into())]
        );
        d.sessions.remove(0);
        assert_eq!(labels(&d), [(0, "other".into()), (0, "c/cc".into())]);
    }

    #[test]
    fn toolbar_and_color_follow_all_live_sessions_independently() {
        let mut d = group();
        assert_eq!(d.toolbar(None), Toolbar::Floating);
        assert!(d.color_status());
        assert_eq!(d.toolbar(Some("docked")), Toolbar::Docked);
        assert_eq!(d.toolbar(Some("commandCenter")), Toolbar::CommandCenter);
        assert_eq!(d.toolbar(Some("hidden")), Toolbar::Hidden);
        d.status = Status::Starting;
        assert!(!d.color_status());
        d.status = Status::Paused;
        d.sessions.truncate(2);
        assert_eq!(d.toolbar(None), Toolbar::Hidden);
        assert!(!d.color_status());
        d.sessions[1].suppress_toolbar = false;
        assert_eq!(d.toolbar(None), Toolbar::Floating);
        assert!(!d.color_status());
    }
}
