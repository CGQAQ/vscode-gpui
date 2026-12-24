//! Tells what is at the cursor when it goes to another place, or when
//! something appears there.
use super::*;
use gpui::{App, EntityId};
use std::{collections::BTreeSet, time::Instant};

const DEBOUNCE: &str = "accessibility.signalOptions.debouncePositionChanges";
const DELAYS: &str = "accessibility.signalOptions.experimental.delays";

/// Keys that are pressed faster than this belong together.
const TYPING: Duration = Duration::from_millis(100);
/// Extra time after typing, because errors come and go then.
const AFTER_TYPING: Duration = Duration::from_secs(1);

/// The signal for the exact place, if there is one, and that for the line.
const PROPERTIES: [(Option<Signal>, Signal); 4] = [
    (Some(Signal::ErrorHere), Signal::ErrorOnLine),
    (Some(Signal::WarningHere), Signal::WarningOnLine),
    (None, Signal::FoldedOnLine),
    (None, Signal::BreakpointOnLine),
];

/// Which properties the place and the line have.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Found {
    here: [bool; PROPERTIES.len()],
    line: [bool; PROPERTIES.len()],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    editor: EntityId,
    at: Pos,
}

/// A signal to give, unless the property is gone by then.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Due {
    property: usize,
    here: bool,
}

#[derive(Default)]
pub(super) struct Watch {
    place: Option<Place>,
    found: Found,
    /// The line whose signals were given last.
    line: Option<usize>,
    /// What the user knows about that line.
    told: BTreeSet<(usize, Way)>,
    typed: Option<Instant>,
    replayed: bool,
    timers: Vec<Task<()>>,
}

impl Watch {
    pub fn edited(&mut self, replayed: bool) {
        self.typed = Some(Instant::now());
        self.replayed |= replayed;
    }

    /// Compare with the last frame.
    fn moved(&mut self, place: Place, found: Found) -> Vec<Due> {
        let last = self.place.replace(place);
        let before = std::mem::replace(&mut self.found, found);
        let replayed = std::mem::take(&mut self.replayed);
        let due = |here, wanted: [bool; PROPERTIES.len()]| {
            let all = wanted.into_iter().enumerate();
            all.filter(|(_, wanted)| *wanted)
                .map(move |(property, _)| Due { property, here })
        };
        if last.is_none_or(|last| last.editor != place.editor) {
            *self = Self {
                place: self.place,
                found,
                ..Default::default()
            };
            return vec![];
        }
        if last == Some(place) {
            let new = |now: [bool; 4], old: [bool; 4]| std::array::from_fn(|i| now[i] && !old[i]);
            let here = due(true, new(found.here, before.here));
            return here
                .chain(due(false, new(found.line, before.line)))
                .collect();
        }
        self.timers.clear();
        if replayed {
            self.told.clear();
            return vec![];
        }
        let mut all = vec![];
        if self.line != Some(place.at.line) {
            self.line = Some(place.at.line);
            self.told.clear();
            all.extend(due(false, found.line));
        }
        all.extend(due(true, found.here));
        all
    }
}

impl Workbench {
    fn signal_place(&self, cx: &App) -> Option<Place> {
        let editor = self.tabs.get(self.active)?.editor()?;
        let state = editor.read(cx);
        Some(Place {
            editor: editor.entity_id(),
            at: Pos::at(state.text(), state.cursor()),
        })
    }

    fn signals_found(&self, at: Pos, cx: &App) -> Found {
        let mut found = Found::default();
        let Some(tab) = self.tabs.get(self.active) else {
            return found;
        };
        if let Some(path) = tab.path() {
            for problem in self.problems.iter().filter(|p| p.path == path) {
                let property = problems::filter::level(problem);
                if property > 1 {
                    continue;
                }
                let start = (problem.line, problem.character);
                let end = (problem.end_line, problem.end_character);
                let cursor = (at.line, at.character);
                found.here[property] |= (start..=end).contains(&cursor);
                found.line[property] |= (start.0..=end.0).contains(&at.line);
            }
            let mut points = self.debug.points.iter();
            found.line[3] = points.any(|point| point.path == path && point.line == at.line + 1);
        }
        if let Some(editor) = tab.editor() {
            let map = editor.read(cx).display_map();
            found.line[2] = map.folded_ranges().iter().any(|f| f.start_line == at.line);
        }
        found
    }

    /// Follow the cursor of the editor in front. Every frame calls this.
    pub(in crate::workbench) fn sync_signals(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.sync_reader(w, cx);
        self.sync_line_hints(w);
        let wanted = PROPERTIES
            .iter()
            .flat_map(|(here, line)| here.iter().chain([line]))
            .any(|signal| {
                [Way::Sound, Way::Text].map(|way| self.signal_wanted(*signal, way, false))
                    != [false; 2]
            });
        let Some(place) = self.signal_place(cx).filter(|_| wanted) else {
            self.signals.cursor = Watch::default();
            return;
        };
        let found = self.signals_found(place.at, cx);
        for due in self.signals.cursor.moved(place, found) {
            self.signal_later(due, cx);
        }
    }

    /// A user who moves on quickly wants to hear nothing on the way.
    fn signal_delay(&self, due: Due, way: Way) -> Duration {
        let typed = self.signals.cursor.typed;
        let typing = typed.is_some_and(|typed| typed.elapsed() < TYPING);
        let extra = if typing { AFTER_TYPING } else { Duration::ZERO };
        if self.settings.get(DEBOUNCE, "") != true {
            return extra;
        }
        let (name, sound) = match (due.here, due.property) {
            (true, 0) => ("errorAtPosition", 1000),
            (true, _) => ("warningAtPosition", 1000),
            _ => ("general", 400),
        };
        let usual = if way == Way::Sound { sound } else { 3000 };
        let set = self.settings.merged(None, &format!("{DELAYS}.{name}"));
        let time = set.get(way.key()).and_then(Value::as_f64);
        let time = time.map_or(usual, |time| time.clamp(0., 60_000.) as u64);
        extra + Duration::from_millis(time)
    }

    fn signal_later(&mut self, due: Due, cx: &mut Context<Self>) {
        let signal = due.signal();
        for way in [Way::Sound, Way::Text] {
            if !self.signal_wanted(signal, way, false) {
                continue;
            }
            let delay = self.signal_delay(due, way);
            let timer = cx.spawn(async move |this, cx| {
                if !delay.is_zero() {
                    cx.background_executor().timer(delay).await;
                }
                let _ = this.update(cx, |app, cx| app.give_due(due, way, cx));
            });
            self.signals.cursor.timers.push(timer);
        }
    }

    fn give_due(&mut self, due: Due, way: Way, cx: &mut Context<Self>) {
        let place = self.signal_place(cx);
        let Some(place) = place.filter(|place| Some(*place) == self.signals.cursor.place) else {
            return;
        };
        let found = self.signals_found(place.at, cx);
        let still = if due.here { found.here } else { found.line };
        if !still[due.property] {
            return;
        }
        let new = self.signals.cursor.told.insert((due.property, way));
        if due.here || new {
            self.give_signal(due.signal(), way, cx);
        }
    }
}

impl Due {
    fn signal(self) -> Signal {
        let (here, line) = PROPERTIES[self.property];
        here.filter(|_| self.here).unwrap_or(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(editor: u64, line: usize, character: usize) -> Place {
        Place {
            editor: EntityId::from(editor),
            at: Pos { line, character },
        }
    }

    fn found(here: usize, line: usize) -> Found {
        let bits = |set: usize| std::array::from_fn(|i| set & (1 << i) != 0);
        Found {
            here: bits(here),
            line: bits(line),
        }
    }

    fn names(due: Vec<Due>) -> Vec<Signal> {
        due.into_iter().map(Due::signal).collect()
    }

    #[test]
    fn a_line_tells_once_and_a_place_each_time() {
        let mut watch = Watch::default();
        // Another editor alone is no move of the cursor.
        assert_eq!(watch.moved(place(1, 0, 0), found(0, 1)), []);
        let due = watch.moved(place(1, 0, 1), found(1, 0b1001));
        let expected = [
            Signal::ErrorOnLine,
            Signal::BreakpointOnLine,
            Signal::ErrorHere,
        ];
        assert_eq!(names(due), expected);
        assert_eq!(watch.moved(place(1, 0, 1), found(1, 0b1001)), []);
        let due = watch.moved(place(1, 0, 2), found(1, 0b1001));
        assert_eq!(names(due), [Signal::ErrorHere]);
        let due = watch.moved(place(1, 3, 0), found(0, 0b110));
        assert_eq!(names(due), [Signal::WarningOnLine, Signal::FoldedOnLine]);
        assert_eq!(watch.moved(place(2, 3, 0), found(0, 0b110)), []);
        assert_eq!(watch.line, None);
    }

    #[test]
    fn what_appears_at_the_cursor_is_told_and_what_goes_is_not() {
        let mut watch = Watch::default();
        watch.moved(place(1, 0, 0), found(0, 0));
        let due = watch.moved(place(1, 0, 0), found(0b10, 0b10));
        assert_eq!(names(due), [Signal::WarningHere, Signal::WarningOnLine]);
        assert_eq!(watch.moved(place(1, 0, 0), found(0, 0)), []);
    }

    #[test]
    fn an_undone_change_moves_the_cursor_quietly() {
        let mut watch = Watch::default();
        watch.moved(place(1, 0, 0), found(0, 0));
        watch.edited(true);
        assert_eq!(watch.moved(place(1, 5, 0), found(1, 1)), []);
        let due = watch.moved(place(1, 5, 1), found(0, 1));
        assert_eq!(names(due), [Signal::ErrorOnLine]);
    }
}
