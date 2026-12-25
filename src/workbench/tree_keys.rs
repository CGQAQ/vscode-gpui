//! The keyboard and the mouse in the trees of extensions. The focus moves at
//! once. The extension host keeps what is selected and open, and answers.
use super::*;
use gpui::{ClickEvent, KeyDownEvent, Modifiers};
use host::Tree;
use list_commands::List;
use tree_find::Query;

#[derive(Default)]
pub(super) struct TreeKeys {
    serial: u64,
}

#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Focus(usize),
    Fold(bool),
}

/// Right opens a row and then goes inside. Left does the opposite. A row is
/// its depth and whether it is open.
pub(super) fn sideways(rows: &[(usize, Option<bool>)], at: usize, right: bool) -> Option<Step> {
    let (depth, open) = *rows.get(at)?;
    if open == Some(!right) {
        return Some(Step::Fold(right));
    }
    let next = if right {
        let inside = |next: &(usize, _)| next.0 > depth;
        rows.get(at + 1).is_some_and(inside).then_some(at + 1)
    } else {
        rows[..at].iter().rposition(|above| above.0 < depth)
    };
    next.map(Step::Focus)
}

impl Tree {
    pub(super) fn row(&self, handle: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.handle == handle)
    }

    fn lines(&self) -> Vec<(usize, Option<bool>)> {
        let line = |row: &host::TreeRow| {
            let open = row.branch.then_some(row.expanded);
            (row.depth as usize, open)
        };
        self.rows.iter().map(line).collect()
    }

    /// Show the rows that a search finds, or all of them.
    pub(super) fn look_for(&mut self, wanted: Option<&Query>) {
        if wanted.is_none() && self.hidden.is_empty() {
            return;
        }
        let mut hidden = std::mem::take(&mut self.hidden).into_iter().peekable();
        let mut shown = std::mem::take(&mut self.rows).into_iter();
        let mut rows = vec![];
        while let Some(row) = match hidden.next_if(|(at, _)| *at == rows.len()) {
            Some((_, row)) => Some(row),
            None => shown.next(),
        } {
            rows.push(row);
        }
        let Some(query) = wanted else {
            self.rows = rows;
            return;
        };
        let depth = |row: &host::TreeRow| row.depth as usize;
        let kept = tree_find::kept(&rows, depth, |row| query.hits(&row.label).is_some());
        for (at, (row, kept)) in rows.into_iter().zip(kept).enumerate() {
            match kept {
                true => self.rows.push(row),
                false => self.hidden.push((at, row)),
            }
        }
    }

    /// The row with the focus.
    pub(super) fn at(&self) -> Option<usize> {
        self.row(self.focused.as_deref()?)
    }

    /// The host may still answer the last key while the next one is on its
    /// way. The focus must not jump back.
    pub(super) fn follow(&mut self, earlier: &mut Self) {
        if self.serial < earlier.serial {
            self.serial = earlier.serial;
            if earlier.at().is_some_and(|row| {
                let handle = &earlier.rows[row].handle;
                self.row(handle).is_some()
            }) {
                self.focused = earlier.focused.take();
            }
        }
    }
}

impl Workbench {
    /// The tree of an extension that has the keyboard.
    pub(super) fn focused_tree(&self, w: &Window) -> Option<usize> {
        let panes = &self.view_locations.panes;
        self.trees.iter().position(|(tree, _)| {
            let focus = panes.focus(&tree.id);
            focus.is_some_and(|focus| focus.body.is_focused(w)) && self.on_screen(&tree.id)
        })
    }

    /// Tell the host what to do with a row or with the whole tree.
    pub(super) fn act_on_tree(
        &mut self,
        ix: usize,
        row: Option<usize>,
        action: &str,
        options: Value,
    ) {
        let tree = &self.trees[ix].0;
        let mut event = json!({
            "type":"treeAction", "action":action, "id":tree.id, "version":tree.version,
        });
        if let Some(row) = row.and_then(|row| tree.rows.get(row)) {
            event["handle"] = json!(row.handle);
        }
        self.send_to_tree(event, options);
    }

    fn send_to_tree(&mut self, mut event: Value, options: Value) {
        self.tree_keys.serial += 1;
        let serial = self.tree_keys.serial;
        event["serial"] = json!(serial);
        if let (Some(event), Value::Object(options)) = (event.as_object_mut(), options) {
            event.extend(options);
        }
        let id = event["id"].as_str();
        if let Some((tree, _)) = self
            .trees
            .iter_mut()
            .find(|(tree, _)| Some(&*tree.id) == id)
        {
            tree.serial = serial;
            // Several rows at once are only the ones that a search shows.
            if !tree.hidden.is_empty() {
                let hidden = tree.hidden.iter().map(|(_, row)| row.handle.clone());
                event["hidden"] = hidden.collect();
            }
            if let Some(handle) = event["handle"].as_str().filter(|h| tree.row(h).is_some()) {
                tree.focused = Some(handle.to_owned());
            }
        }
        self.send(event);
    }

    pub(super) fn go_in_tree(&mut self, ix: usize, row: usize, extend: bool) {
        self.act_on_tree(ix, Some(row), "focus", json!({"extend":extend}));
        let scroll = &self.trees[ix].1;
        scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    pub(super) fn click_tree_item(
        &mut self,
        action: Value,
        event: &ClickEvent,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers();
        let options = json!({
            "toggle":self.click_adds(modifiers, cx), "range":modifiers.shift,
            "expand":self.click_expands(event), "run":self.click_opens(event),
            "all":self.click_takes_all(event, cx),
            "how":{
                "preserveFocus":event.click_count() < 2,
                "pinned":view::clicks::keeps(event),
                "side":modifiers.alt || modifiers.secondary(cx),
            },
        });
        self.send_to_tree(action, options);
        cx.notify();
    }

    pub(super) fn tree_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() {
            return false;
        }
        let Some(ix) = self.focused_tree(w) else {
            return false;
        };
        let mods = event.keystroke.modifiers;
        let primary = mods == Modifiers::secondary_key(cx);
        let shift = mods == Modifiers::shift();
        let typing = self.seeks_in(List::Tree(ix));
        let tree = &self.trees[ix].0;
        let at = tree.at();
        let key = match event.keystroke.key.as_str() {
            "a" if primary && tree.many => {
                self.act_on_tree(ix, None, "selectAll", json!({}));
                return true;
            }
            "up" if primary && cfg!(target_os = "macos") => "left",
            "down" if primary && cfg!(target_os = "macos") => "enter",
            _ if mods.modified() && !shift => return false,
            key => key,
        };
        match key {
            "up" | "down" | "home" | "end" | "pageup" | "pagedown" => {
                if shift && !(tree.many && matches!(key, "up" | "down")) {
                    return false;
                }
                let stops = self.stops(List::Tree(ix));
                if let Some(row) = tree_find::step(stops, tree.rows.len(), at, key) {
                    self.go_in_tree(ix, row, shift);
                }
                // The next space is not a part of a name.
                self.stop_typing();
            }
            "left" | "right" if !shift => {
                let Some(row) = at else {
                    return true;
                };
                match sideways(&tree.lines(), row, key == "right") {
                    Some(Step::Focus(row)) => self.go_in_tree(ix, row, false),
                    Some(Step::Fold(open)) => {
                        self.act_on_tree(ix, at, "fold", json!({"open":open}))
                    }
                    None => {}
                }
            }
            "enter" if !shift => {
                if at.is_some() {
                    let how = json!({"how":{"preserveFocus":false, "pinned":true}});
                    self.act_on_tree(ix, at, "open", how);
                }
            }
            "space" if !shift && !typing => match at {
                Some(row) if tree.rows[row].branch => {
                    let open = !tree.rows[row].expanded;
                    self.act_on_tree(ix, at, "fold", json!({"open":open}));
                }
                Some(_) => {
                    let how = json!({"how":{"preserveFocus":true, "pinned":false}});
                    self.act_on_tree(ix, at, "open", how);
                }
                None => {}
            },
            "escape" if tree.selection.len() > 1 => {
                self.act_on_tree(ix, None, "clear", json!({}));
            }
            "escape" => self.focus_editor(w, cx),
            _ => return self.type_to(List::Tree(ix), event, cx),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(serial: u64, focused: &str, rows: &[(&str, u32, Option<bool>)]) -> Tree {
        let rows: Vec<_> = (rows.iter())
            .map(|(name, depth, open)| {
                json!({
                    "menu":0, "handle":name, "label":name, "depth":depth,
                    "branch":open.is_some(), "expanded":*open == Some(true),
                })
            })
            .collect();
        serde_json::from_value(json!({
            "id":"sample", "version":1, "title":"Tree", "dragTypes":[], "dropTypes":[],
            "serial":serial, "focused":focused, "rows":rows,
        }))
        .unwrap()
    }

    #[test]
    fn arrows_open_rows_before_they_go_inside() {
        let rows = [
            ("a", 0, Some(true)),
            ("b", 1, Some(false)),
            ("c", 1, None),
            ("d", 0, Some(true)),
        ];
        let rows = tree(0, "a", &rows).lines();
        for (at, right, step) in [
            (0, true, Some(Step::Focus(1))),
            (0, false, Some(Step::Fold(false))),
            (1, true, Some(Step::Fold(true))),
            (1, false, Some(Step::Focus(0))),
            (2, true, None),
            (2, false, Some(Step::Focus(0))),
            (3, true, None),
        ] {
            assert_eq!(sideways(&rows, at, right), step, "{at} {right}");
        }
    }

    #[test]
    fn a_search_hides_rows_and_brings_them_back() {
        let rows = [
            ("src", 0, Some(true)),
            ("main", 1, None),
            ("test", 1, None),
            ("docs", 0, Some(true)),
            ("maintain", 1, None),
            ("end", 0, None),
        ];
        let mut tree = tree(0, "test", &rows);
        let names = |tree: &Tree| -> Vec<_> { tree.rows.iter().map(|r| r.label.clone()).collect() };
        let query = |text| Query::new(text, false, true);
        tree.look_for(query("main").as_ref());
        assert_eq!(names(&tree), ["src", "main", "docs", "maintain"]);
        assert_eq!((tree.at(), tree.hidden.len()), (None, 2));
        tree.look_for(query("test").as_ref());
        assert_eq!(names(&tree), ["src", "test"]);
        assert_eq!(tree.at(), Some(1));
        tree.look_for(query("nothing").as_ref());
        assert!(tree.rows.is_empty());
        tree.look_for(None);
        assert_eq!(names(&tree), rows.map(|row| row.0));
        assert!(tree.hidden.is_empty());
    }

    #[test]
    fn a_late_answer_does_not_take_the_focus_back() {
        let rows = [("a", 0, None), ("b", 0, None)];
        let mut shown = tree(5, "b", &rows);
        let mut late = tree(4, "a", &rows);
        late.follow(&mut shown);
        assert_eq!((late.at(), late.serial), (Some(1), 5));
        let mut answer = tree(5, "a", &rows);
        answer.follow(&mut late);
        assert_eq!(answer.at(), Some(0));
        // The row is gone in the meantime.
        let mut fewer = tree(3, "a", &rows[..1]);
        fewer.follow(&mut tree(5, "b", &rows));
        assert_eq!(fewer.at(), Some(0));
    }
}
