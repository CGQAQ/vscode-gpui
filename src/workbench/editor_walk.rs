//! Open another editor by its place in the tab strip or by how recently it
//! was used.
use super::*;

pub(super) const NEXT: &str = "workbench.action.nextEditorInGroup";
pub(super) const PREVIOUS: &str = "workbench.action.previousEditorInGroup";
pub(super) const FIRST: &str = "workbench.action.firstEditorInGroup";
pub(super) const LAST: &str = "workbench.action.lastEditorInGroup";
/// Tabs 1 to 9 each have a command that ends in their number.
pub(super) const AT: &str = "workbench.action.openEditorAtIndex";
pub(super) const NEWER: &str = "workbench.action.openNextRecentlyUsedEditor";
pub(super) const OLDER: &str = "workbench.action.openPreviousRecentlyUsedEditor";
pub(super) const NEWER_IN_GROUP: &str = "workbench.action.openNextRecentlyUsedEditorInGroup";
pub(super) const OLDER_IN_GROUP: &str = "workbench.action.openPreviousRecentlyUsedEditorInGroup";

/// The order of recent editors as it was before the first step. Without it,
/// each step would put the previous editor on top again.
pub(super) struct Walk {
    group: Option<usize>,
    ids: Vec<String>,
    at: usize,
}

/// The command for one tab names its place, counting from one.
fn place(id: &str, arg: &Value) -> Option<usize> {
    let digits = id.strip_prefix(AT)?;
    if digits.is_empty() {
        return arg.as_u64().and_then(|n| usize::try_from(n).ok());
    }
    digits.parse::<usize>().ok()?.checked_sub(1)
}

pub(super) fn handles(id: &str) -> bool {
    id.starts_with(AT)
        || matches!(
            id,
            NEXT | PREVIOUS | FIRST | LAST | NEWER | OLDER | NEWER_IN_GROUP | OLDER_IN_GROUP
        )
}

/// Move through one strip, then on to the next one that has editors.
fn beside(strips: &[&[usize]], group: usize, active: usize, forward: bool) -> Option<usize> {
    let count = strips.len();
    let at = strips[group].iter().position(|&ix| ix == active);
    let near = at.and_then(|at| {
        if forward {
            strips[group].get(at + 1)
        } else {
            strips[group][..at].last()
        }
    });
    near.or_else(|| {
        (1..=count).find_map(|step| {
            if forward {
                strips[(group + step) % count].first()
            } else {
                strips[(group + count - step) % count].last()
            }
        })
    })
    .copied()
}

impl Workbench {
    /// Open Next Editor and Open Previous Editor go through every group.
    pub(super) fn open_beside(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        let strips = (0..self.groups.len())
            .map(|group| self.groups.indices(group))
            .collect::<Vec<_>>();
        if let Some(ix) = beside(&strips, self.groups.focused(), self.active, forward) {
            self.activate(ix, true, w, cx);
        }
    }

    pub(super) fn walk_editors(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let strip = self.groups.indices(self.groups.focused());
        let at = strip.iter().position(|&ix| ix == self.active);
        let target = match id {
            NEXT => at.and_then(|at| strip.get(at + 1)).or(strip.first()),
            PREVIOUS => at.and_then(|at| strip[..at].last()).or(strip.last()),
            FIRST => strip.first(),
            LAST => strip.last(),
            NEWER | OLDER | NEWER_IN_GROUP | OLDER_IN_GROUP => {
                return self.walk_recent(
                    matches!(id, OLDER | OLDER_IN_GROUP),
                    matches!(id, NEWER_IN_GROUP | OLDER_IN_GROUP),
                    w,
                    cx,
                );
            }
            _ => place(id, arg).and_then(|slot| strip.get(slot)),
        };
        if let Some(&ix) = target {
            self.activate(ix, true, w, cx);
        }
    }

    fn walk_recent(&mut self, older: bool, inside: bool, w: &mut Window, cx: &mut Context<Self>) {
        let group = inside.then(|| self.groups.focused());
        let mut walk = self
            .walk
            .take()
            .filter(|walk| walk.group == group)
            .unwrap_or_else(|| {
                let order = if inside {
                    editor_switch::Order::Group
                } else {
                    editor_switch::Order::Recent
                };
                Walk {
                    group,
                    ids: self
                        .groups
                        .editor_order(order)
                        .into_iter()
                        .map(|ix| self.tabs[ix].tab_id())
                        .collect(),
                    at: 0,
                }
            });
        // Stop at either end, and skip editors that were closed meanwhile.
        let mut at = walk.at;
        while let Some(next) = if older {
            Some(at + 1).filter(|&at| at < walk.ids.len())
        } else {
            at.checked_sub(1)
        } {
            at = next;
            if let Some(ix) = self
                .tabs
                .iter()
                .position(|tab| tab.tab_id() == walk.ids[at])
            {
                walk.at = at;
                // Opening any editor ends a walk, so put this one back.
                self.activate(ix, true, w, cx);
                break;
            }
        }
        self.walk = Some(walk);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepping_leaves_a_strip_only_at_its_end() {
        let strips: [&[usize]; 3] = [&[0, 1], &[], &[2, 3]];
        let step = |group, active, forward| beside(&strips, group, active, forward);
        assert_eq!(step(0, 0, true), Some(1));
        assert_eq!(step(0, 1, true), Some(2));
        assert_eq!(step(2, 3, true), Some(0));
        assert_eq!(step(0, 0, false), Some(3));
        assert_eq!(step(2, 2, false), Some(1));
        // An empty group has no place of its own.
        assert_eq!(step(1, NO_EDITOR, true), Some(2));
        assert_eq!(step(1, NO_EDITOR, false), Some(1));
        assert_eq!(beside(&[&[4]], 0, 4, true), Some(4));
        assert_eq!(beside(&[&[]], 0, NO_EDITOR, true), None);
    }

    #[test]
    fn numbered_commands_count_from_one_and_the_plain_one_from_zero() {
        assert_eq!(
            place("workbench.action.openEditorAtIndex1", &Value::Null),
            Some(0)
        );
        assert_eq!(
            place("workbench.action.openEditorAtIndex9", &Value::Null),
            Some(8)
        );
        assert_eq!(place(AT, &json!(2)), Some(2));
        assert_eq!(place(AT, &json!(-1)), None);
        assert_eq!(place(AT, &Value::Null), None);
    }
}
