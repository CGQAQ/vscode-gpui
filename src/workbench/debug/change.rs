//! Changes to the breakpoints of files. The window decides what else has to
//! change with a breakpoint, and the debuggers get the result.
use super::*;
use std::{
    cmp::Ordering,
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

static NEXT: AtomicU64 = AtomicU64::new(1);
const PREFIX: &str = "native-point-";

/// Another breakpoint has this ID from now on.
pub(super) fn know(id: &str) {
    let number = id.strip_prefix(PREFIX).and_then(|n| n.parse::<u64>().ok());
    if let Some(number) = number.filter(|n| *n < u64::MAX) {
        NEXT.fetch_max(number + 1, Relaxed);
    }
}

/// Names count every kind of breakpoint, not only the ones of files.
#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    pub added: Vec<Breakpoint>,
    pub changed: Vec<Breakpoint>,
    pub removed: Vec<String>,
    pub enable: Vec<String>,
    pub disable: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activated: Option<bool>,
}

impl Change {
    /// A new breakpoint is meant to work, so the others work again too.
    pub(super) fn add(point: Breakpoint) -> Self {
        Self {
            added: vec![point],
            activated: Some(true),
            ..Self::default()
        }
    }

    pub(super) fn update(point: Breakpoint) -> Self {
        Self {
            changed: vec![point],
            ..Self::default()
        }
    }

    pub(super) fn remove(removed: Vec<String>) -> Self {
        Self {
            removed,
            ..Self::default()
        }
    }

    pub(super) fn event(&self) -> Value {
        let mut event = json!(self);
        event["type"] = json!("debug");
        event["action"] = json!("points");
        event
    }
}

impl Breakpoint {
    pub(super) fn new(path: PathBuf, line: usize) -> Self {
        Self {
            id: format!("{PREFIX}{}", NEXT.fetch_add(1, Relaxed)),
            path,
            binding: SourceBinding {
                line,
                enabled: true,
                ..Default::default()
            },
            ..Self::default()
        }
    }

    /// Whether removing it loses more than a place.
    pub(super) fn has_text(&self) -> bool {
        self.condition.is_some()
            || self.hit_condition.is_some()
            || self.log_message.is_some()
            || self.triggered_by.is_some()
    }

    pub(in crate::workbench) fn pos(&self) -> Pos {
        Pos {
            line: self.line.saturating_sub(1),
            character: self.column.unwrap_or(1).saturating_sub(1),
        }
    }
}

impl Debugger {
    /// Which file comes first. Cells have the order of their page.
    fn compare(&self, a: &Path, b: &Path) -> Ordering {
        match (self.spot(a), self.spot(b)) {
            (Some(a), Some(b)) if a.file == b.file => a.number.cmp(&b.number),
            _ => a.cmp(b),
        }
    }

    /// The order of the list: by file name, then by place.
    fn order(&self, a: &Breakpoint, b: &Breakpoint) -> Ordering {
        let file = |point: &Breakpoint| {
            let cell = self.spot(&point.path);
            name(cell.as_ref().map_or(&point.path, |cell| &cell.file)).to_lowercase()
        };
        file(a)
            .cmp(&file(b))
            .then_with(|| self.compare(&a.path, &b.path))
            .then(a.line.cmp(&b.line))
            .then(a.column.cmp(&b.column))
    }

    /// Every breakpoint that has an identity, and whether it is on.
    fn switches(&self) -> impl Iterator<Item = (&str, bool)> {
        let points = self.points.iter().map(|p| (p.id.as_str(), p.enabled));
        let generated = self.generated.iter();
        let functions = self.functions.iter();
        points
            .chain(generated.map(|p| (p.id.as_str(), p.binding.enabled)))
            .chain(functions.map(|p| (p.id.as_str(), p.enabled)))
            .chain(self.data.iter().map(|p| (p.id.as_str(), p.enabled)))
            .chain(self.instructions.iter().map(|p| (p.id.as_str(), p.enabled)))
    }

    pub(in crate::workbench) fn point(&self, id: &str) -> Option<&Breakpoint> {
        self.points.iter().find(|point| point.id == id)
    }

    pub(in crate::workbench) fn on_line<'a>(
        &'a self,
        path: &'a Path,
        line: usize,
    ) -> impl Iterator<Item = &'a Breakpoint> {
        self.points
            .iter()
            .filter(move |point| point.path == path && point.line == line)
    }

    pub(in crate::workbench) fn has_points(&self) -> bool {
        self.switches().next().is_some()
    }

    pub(super) fn is_on(&self, id: &str) -> Option<bool> {
        let mut all = self.switches();
        all.find(|(other, _)| *other == id).map(|(_, on)| on)
    }

    /// Turn breakpoints on or off. One that is on needs the one that it waits
    /// for, and the ones that wait always do as the one they wait for.
    pub(super) fn switch(&self, ids: &[String], enable: bool) -> Change {
        let state: HashMap<&str, bool> = self.switches().collect();
        let mut found = vec![];
        let mut seen = HashSet::new();
        let mut open: Vec<&str> = ids.iter().rev().map(String::as_str).collect();
        while let Some(id) = open.pop() {
            if !seen.insert(id) {
                continue;
            }
            if state.get(id) == Some(&!enable) {
                found.push(id.to_owned());
            }
            let waits_for = self
                .point(id)
                .filter(|_| enable)
                .and_then(|p| p.triggered_by.as_deref());
            let waiting = self
                .points
                .iter()
                .filter(|point| point.triggered_by.as_deref() == Some(id))
                .map(|point| point.id.as_str());
            open.extend(
                waits_for
                    .into_iter()
                    .chain(waiting)
                    .filter(|id| state.get(id) == Some(&!enable)),
            );
        }
        if enable {
            Change {
                enable: found,
                activated: Some(true),
                ..Change::default()
            }
        } else {
            Change {
                disable: found,
                ..Change::default()
            }
        }
    }

    pub(super) fn switch_all(&self, enable: bool) -> Change {
        let ids = self
            .switches()
            .filter(|(_, on)| *on != enable)
            .map(|(id, _)| id.to_owned())
            .collect();
        if enable {
            Change {
                enable: ids,
                activated: Some(true),
                ..Change::default()
            }
        } else {
            Change {
                disable: ids,
                ..Change::default()
            }
        }
    }

    pub(super) fn remove_all(&self) -> Change {
        Change::remove(self.switches().map(|(id, _)| id.to_owned()).collect())
    }

    pub(super) fn apply(&mut self, change: &Change) {
        self.texts.take();
        if let Some(value) = change.activated {
            self.is_inactive = !value;
        }
        let gone = |id: &str| change.removed.iter().any(|other| other == id);
        self.points.retain(|point| !gone(&point.id));
        self.generated.retain(|point| !gone(&point.id));
        self.functions.retain(|point| !gone(&point.id));
        self.data.retain(|point| !gone(&point.id));
        self.instructions.retain(|point| !gone(&point.id));
        for point in &change.changed {
            if let Some(old) = self.points.iter_mut().find(|old| old.id == point.id) {
                *old = point.clone();
                old.verified = None;
                old.message = None;
            }
        }
        for point in &mut self.points {
            if point.triggered_by.as_deref().is_some_and(gone) {
                point.triggered_by = None;
            }
        }
        self.points.extend(change.added.iter().cloned());
        for (ids, enabled) in [(&change.enable, true), (&change.disable, false)] {
            let has = |id: &String| ids.contains(id);
            for point in self.points.iter_mut().filter(|p| has(&p.id)) {
                point.enabled = enabled;
            }
            for point in self.generated.iter_mut().filter(|p| has(&p.id)) {
                point.binding.enabled = enabled;
            }
            for point in self.functions.iter_mut().filter(|p| has(&p.id)) {
                point.enabled = enabled;
            }
            for point in self.data.iter_mut().filter(|p| has(&p.id)) {
                point.enabled = enabled;
            }
            for point in self.instructions.iter_mut().filter(|p| has(&p.id)) {
                point.enabled = enabled;
            }
        }
        self.sort_points();
    }

    pub(super) fn sort_points(&mut self) {
        let mut points = std::mem::take(&mut self.points);
        points.sort_by(|a, b| self.order(a, b));
        self.points = points;
    }

    /// The host has all breakpoints, but not in the order of the list.
    pub(super) fn receive_points(&mut self, points: Vec<Breakpoint>) {
        self.texts.take();
        self.points = points;
        self.sort_points();
    }

    /// The breakpoint after or before a line, in this file and then in the
    /// others. Breakpoints that are off are left out.
    pub(super) fn neighbor(&self, path: &Path, line: usize, forward: bool) -> Option<&Breakpoint> {
        if self.is_inactive {
            return None;
        }
        let all = || self.points.iter().filter(|point| point.enabled);
        if forward {
            all()
                .find(|p| p.path == path && p.line > line)
                .or_else(|| all().find(|p| self.compare(&p.path, path).is_gt()))
                .or_else(|| all().next())
        } else {
            let last = |found: &dyn Fn(&&Breakpoint) -> bool| all().filter(|p| found(p)).last();
            last(&|p| p.path == path && p.line < line)
                .or_else(|| last(&|p| self.compare(&p.path, path).is_lt()))
                .or_else(|| last(&|_| true))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(id: &str, path: &str, line: usize, column: Option<usize>) -> Breakpoint {
        Breakpoint {
            id: id.into(),
            column,
            ..Breakpoint::new(path.into(), line)
        }
    }

    fn waiting(id: &str, line: usize, other: &str) -> Breakpoint {
        Breakpoint {
            triggered_by: Some(other.into()),
            ..point(id, "a.js", line, None)
        }
    }

    fn ids(points: &[Breakpoint]) -> Vec<&str> {
        points.iter().map(|point| point.id.as_str()).collect()
    }

    fn with(points: Vec<Breakpoint>) -> Debugger {
        Debugger {
            points,
            ..Default::default()
        }
    }

    #[test]
    fn breakpoints_have_the_order_of_their_files_and_places() {
        let mut debug = Debugger::default();
        let mut change = Change::add(point("late", "x/b.js", 1, None));
        change.added.extend([
            point("third", "z/a.js", 9, Some(7)),
            point("second", "z/a.js", 9, Some(3)),
            point("first", "z/a.js", 2, None),
        ]);
        debug.is_inactive = true;
        debug.apply(&change);
        assert_eq!(ids(&debug.points), ["first", "second", "third", "late"]);
        assert!(!debug.is_inactive);
        let on_line: Vec<_> = debug.on_line(Path::new("z/a.js"), 9).collect();
        assert_eq!(on_line.len(), 2);
        assert_eq!(on_line[1].pos().character, 6);
    }

    #[test]
    fn waiting_breakpoints_do_as_the_one_they_wait_for() {
        let mut debug = with(vec![
            point("a", "a.js", 1, None),
            waiting("b", 2, "a"),
            waiting("c", 3, "b"),
            point("d", "a.js", 4, None),
        ]);
        let change = debug.switch(&["a".into()], false);
        assert_eq!(change.disable, ["a", "b", "c"]);
        assert_eq!(change.activated, None);
        debug.apply(&change);
        let change = debug.switch(&["c".into()], true);
        assert_eq!(change.enable, ["c", "b", "a"]);
        assert_eq!(change.activated, Some(true));
        debug.apply(&change);
        assert!(debug.points.iter().all(|point| point.enabled));
        debug.apply(&Change::remove(vec!["a".into()]));
        assert_eq!(ids(&debug.points), ["b", "c", "d"]);
        assert_eq!(debug.points[0].triggered_by, None);
        assert_eq!(debug.points[1].triggered_by.as_deref(), Some("b"));
    }

    #[test]
    fn a_change_of_all_reaches_functions_and_data_too() {
        let mut debug = with(vec![point("a", "a.js", 1, None)]);
        debug.functions = vec![FunctionBreakpoint {
            id: "f".into(),
            enabled: true,
            ..Default::default()
        }];
        debug.data = vec![DataBreakpoint {
            id: "d".into(),
            ..Default::default()
        }];
        let change = debug.switch_all(false);
        assert_eq!(change.disable, ["a", "f"]);
        debug.apply(&change);
        debug.is_inactive = true;
        let change = debug.switch_all(true);
        assert_eq!(change.enable, ["a", "f", "d"]);
        debug.apply(&change);
        assert!(debug.data[0].enabled && !debug.is_inactive);
        let change = debug.remove_all();
        assert_eq!(change.removed, ["a", "f", "d"]);
        debug.apply(&change);
        assert!(!debug.has_points());
    }

    #[test]
    fn an_edit_starts_over_with_the_debugger_and_sends_no_result_of_it() {
        let mut debug = with(vec![point("a", "a.js", 1, None)]);
        debug.points[0].verified = Some(true);
        debug.points[0].message = Some("bound".into());
        let mut edited = debug.points[0].clone();
        edited.condition = Some("x".into());
        let change = Change::update(edited);
        debug.apply(&change);
        assert_eq!(debug.points[0].verified, None);
        assert!(debug.points[0].message.is_none() && debug.points[0].has_text());
        let event = change.event();
        assert_eq!(event["action"], "points");
        assert_eq!(event["changed"][0]["id"], "a");
        assert_eq!(event["changed"][0]["condition"], "x");
        assert!(event["changed"][0].get("column").is_none());
        assert!(event["changed"][0].get("message").is_none());
        assert!(event.get("activated").is_none());
    }

    #[test]
    fn next_and_previous_walk_through_the_files_and_start_over() {
        let mut debug = with(vec![
            point("a", "a.js", 2, None),
            point("b", "a.js", 5, None),
            point("off", "b.js", 1, None),
            point("c", "c.js", 3, None),
        ]);
        debug.points[2].enabled = false;
        let go = |path: &str, line, forward| {
            debug
                .neighbor(Path::new(path), line, forward)
                .map(|point| point.id.as_str())
        };
        assert_eq!(go("a.js", 2, true), Some("b"));
        assert_eq!(go("a.js", 5, true), Some("c"));
        assert_eq!(go("c.js", 3, true), Some("a"));
        assert_eq!(go("a.js", 5, false), Some("a"));
        assert_eq!(go("a.js", 1, false), Some("c"));
        assert_eq!(go("c.js", 1, false), Some("b"));
        debug.is_inactive = true;
        assert!(debug.neighbor(Path::new("a.js"), 2, true).is_none());
    }
}
