//! What a screen reader says while somebody debugs: that a program starts,
//! stops at a line or ends, and which breakpoints come and go.
use super::*;
use crate::{host::debug::Session, workbench::view::roles};

/// Up to so many breakpoints have a text each. More of them would push
/// each other out before anybody hears them.
const MANY: usize = 3;

fn added(debug: &Debugger, point: &Breakpoint) -> String {
    let file = debug.source_label(&point.path, crate::remote::label);
    let line = point.line;
    format!("Added breakpoint, line {line}, file {file}")
}

fn removed(debug: &Debugger, point: &Breakpoint) -> String {
    let file = debug.source_label(&point.path, crate::remote::label);
    let line = point.line;
    format!("Removed breakpoint, line {line}, file {file}")
}

/// Call it before the change.
fn points(debug: &Debugger, change: &Change) -> Vec<String> {
    let old = change.removed.iter().filter_map(|id| debug.point(id));
    let old: Vec<_> = old.map(|point| removed(debug, point)).collect();
    match old.len() {
        count if count > MANY => vec![format!("Removed {count} breakpoints")],
        _ => {
            let new = change.added.iter().map(|point| added(debug, point));
            new.chain(old).collect()
        }
    }
}

/// Programs that the user has started, once their debugger is ready.
fn running(sessions: &[Session]) -> impl Iterator<Item = &Session> {
    let own = |session: &&Session| session.parent.is_none() && session.status != Status::Starting;
    sessions.iter().filter(own)
}

fn sessions(before: &[Session], after: &[Session]) -> Vec<&'static str> {
    let has = |all, id: &str| running(all).any(|session| session.id == id);
    let ended = running(before).filter(|session| !has(after, &session.id));
    let ended = ended.map(|_| "Debugging stopped.");
    let started = running(after).filter(|session| !has(before, &session.id));
    let started = started.map(|session| match session.no_debug {
        true => "Started running without debugging.",
        false => "Debugging started.",
    });
    ended.chain(started).collect()
}

/// The line where the program is, and why it has stopped there.
fn stop(line: &str, reason: Option<&str>, file: &str, number: usize) -> String {
    let reason = reason.map(|reason| format!("reason {reason}"));
    let place = format!("{file}:{number}");
    let reason = reason.as_deref().unwrap_or_default();
    roles::words([line, "debugging paused", reason, &*place])
}

impl Workbench {
    pub(super) fn say_points(&mut self, change: &Change, cx: &mut Context<Self>) {
        if self.reader_optimized() {
            for text in points(&self.debug, change) {
                self.speak(&text, cx);
            }
        }
    }

    pub(super) fn say_sessions(&mut self, after: &[Session], cx: &mut Context<Self>) {
        for text in sessions(&self.debug.sessions, after) {
            self.speak(text, cx);
        }
    }

    pub(super) fn say_stop(&mut self, cx: &mut Context<Self>) {
        if !self.reader_optimized() {
            return;
        }
        let selected = self.debug.selected;
        let mut frames = self.debug.frames.iter();
        let Some(frame) = frames.find(|frame| Some(frame.id) == selected) else {
            return;
        };
        let path = frame.path.as_deref();
        let doc = path.and_then(|path| self.text_at(path));
        let line = doc.and_then(|doc| doc.text.lines().nth(frame.line.checked_sub(1)?));
        let file = match (&frame.source_name, path) {
            (_, Some(path)) if texts::is_cell(path) => self.debug.source_name(path),
            (Some(name), _) => name.clone(),
            (None, Some(path)) => name(path),
            (None, None) => frame.name.clone(),
        };
        let line = line.unwrap_or_default();
        let text = stop(line, self.debug.reason.as_deref(), &file, frame.line);
        self.announce(text, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoints_say_where_they_come_and_go() {
        let mut debug = Debugger::default();
        let new = |line| Breakpoint::new("main.js".into(), line);
        let add = Change::add(new(3));
        assert_eq!(
            points(&debug, &add),
            ["Added breakpoint, line 3, file main.js"]
        );
        debug.points = (1..=7).map(new).collect();
        let ids = |count| {
            let points = debug.points.iter().take(count);
            Change::remove(points.map(|point| point.id.clone()).collect())
        };
        assert_eq!(
            points(&debug, &ids(1)),
            ["Removed breakpoint, line 1, file main.js"]
        );
        assert_eq!(points(&debug, &ids(2)).len(), 2);
        assert_eq!(points(&debug, &ids(7)), ["Removed 7 breakpoints"]);
    }

    #[test]
    fn programs_say_that_they_start_and_end() {
        let session = |value: Value| -> Session { serde_json::from_value(value).unwrap() };
        let main = |status| session(json!({"id":"a","name":"Main","status":status}));
        let child = session(json!({"id":"b","name":"Worker","status":"running","parent":"a"}));
        let run = session(json!({"id":"c","name":"Run","status":"running","noDebug":true}));
        assert!(sessions(&[], &[main("starting")]).is_empty());
        let all = [main("running"), child];
        assert_eq!(sessions(&[main("starting")], &all), ["Debugging started."]);
        assert!(sessions(&all, &[main("paused")]).is_empty());
        assert_eq!(
            sessions(&all, &[run]),
            ["Debugging stopped.", "Started running without debugging."]
        );
    }

    #[test]
    fn a_stop_starts_with_its_line() {
        assert_eq!(
            stop("  count += 1;", Some("breakpoint"), "main.js", 4),
            "count += 1;, debugging paused, reason breakpoint, main.js:4"
        );
        assert_eq!(stop("", None, "main.js", 4), "debugging paused, main.js:4");
    }
}
