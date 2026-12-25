//! The same steps with the tabs of one group in VS Code and here. The cases
//! come from `scripts/conform-parts.mjs`.
use super::{Groups, NO_EDITOR, Pane};
use serde_json::Value;

struct Model {
    groups: Groups,
    tabs: Vec<String>,
    active: usize,
}

impl Model {
    fn close(&mut self, ix: usize) {
        self.tabs.remove(ix);
        self.active = self.groups.removed(ix);
    }

    /// As the window opens a tab.
    fn open(&mut self, name: &str, preview: bool) {
        let known = self.tabs.iter().position(|tab| tab == name);
        let mut ix = known.unwrap_or(self.tabs.len());
        if known.is_none() {
            self.tabs.push(name.to_owned());
            self.groups.position_new(ix, self.tabs.len());
            self.groups.sync(self.tabs.len(), self.active);
        }
        if !preview {
            self.groups.keep(ix);
        } else if known.is_none()
            && let Some(old) = self.groups.preview_tab(ix)
        {
            self.close(old);
            ix -= usize::from(old < ix);
        }
        self.active = ix;
        self.groups.sync(self.tabs.len(), ix);
    }

    fn step(&mut self, text: &str) {
        let words: Vec<_> = text.split(' ').collect();
        let ix = self.tabs.iter().position(|tab| tab == words[1]);
        match words[0] {
            "open" => self.open(words[1], false),
            "peek" => self.open(words[1], true),
            "behind" => {
                if let Some(ix) = ix {
                    return self.groups.keep(ix);
                }
                self.tabs.push(words[1].to_owned());
                self.groups.sync(self.tabs.len(), self.active);
            }
            "close" => self.close(ix.unwrap()),
            "keep" => self.groups.keep(ix.unwrap()),
            "pin" => {
                self.groups.keep(ix.unwrap());
                self.groups.set_pinned(ix.unwrap(), true);
            }
            "unpin" => self.groups.set_pinned(ix.unwrap(), false),
            _ => {
                let slot = words[2].parse().unwrap();
                self.groups.move_tab(ix.unwrap(), 0, slot, None, true);
            }
        }
    }

    fn state(&self) -> String {
        let name = |ix: &usize| self.tabs[*ix].as_str();
        let one = |ix: Option<usize>| ix.as_ref().map_or("-", name).to_owned();
        let groups = &self.groups;
        [
            groups.indices(0).iter().map(name).collect(),
            one(groups.selected(0)),
            one(groups.preview(0)),
            groups.pinned_count(0).to_string(),
            groups.recent_editors(0).iter().map(name).collect(),
        ]
        .join(" ")
    }
}

#[test]
fn a_group_of_tabs_agrees_with_vs_code() {
    let all: Value = serde_json::from_str(include_str!("cases.json")).unwrap();
    for case in all["cases"].as_array().unwrap() {
        let mut model = Model {
            groups: Groups::default(),
            tabs: vec![],
            active: NO_EDITOR,
        };
        let position = case["position"].as_str().unwrap();
        model.groups.set_open_position(position);
        model.groups.set_focus_recent(case["recent"] == true);
        for step in case["steps"].as_array().unwrap() {
            let before = model.state();
            model.step(step[0].as_str().unwrap());
            assert_eq!(
                model.state(),
                step[1].as_str().unwrap(),
                "{position}, {before}, {step}"
            );
        }
    }
}

impl Groups {
    /// Move the tab that shows, as commands do.
    pub(super) fn move_active_to_group(&mut self, target: usize, slot: usize) -> bool {
        let Some(ix) = self.selected(self.focused) else {
            return false;
        };
        if target != self.focused {
            return self.insert_at(ix, target, slot.min(self.indices(target).len()));
        }
        self.reorder(ix, slot);
        true
    }

    /// Move a tab to the end of a group, or to a new group beside the last one.
    pub(super) fn move_to(&mut self, ix: usize, group: usize) -> bool {
        let Some((from, pos)) = self.locate(ix) else {
            return false;
        };
        let end = self.grid().end;
        if group == end && (!self.close_empty_groups || self.indices(from).len() > 1) {
            self.insert_pane(group - 1, false, Pane::default());
        }
        if from == group {
            self.select_group(group);
            self.panes[group].activate(pos);
            return true;
        }
        self.insert_at(ix, group, self.indices(group).len())
    }
}
