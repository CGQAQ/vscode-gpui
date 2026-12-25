//! The output of a terminal, which can grow while the user reads it.
use super::*;
use crate::terminal::{Plain, Terminal};
use gpui::{EntityId, WeakEntity};
use std::collections::{HashMap, HashSet};

const PRESERVE: &str = "terminal.integrated.accessibleViewPreserveCursorPosition";
const FOCUS: &str = "terminal.integrated.accessibleViewFocusOnCommandExecution";

/// New output is not shown more often than this.
const PAUSE: Duration = Duration::from_millis(300);

pub(super) struct Source {
    pub terminal: WeakEntity<Terminal>,
    pub plain: Plain,
    stale: bool,
    pause: Option<Task<()>>,
}

/// Where the user was in the output, and where that ended.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    row: u64,
    column: usize,
    end: Option<(u64, usize)>,
}

#[derive(Default)]
pub(super) struct Memory {
    places: HashMap<EntityId, Place>,
    /// Terminals with a command that runs.
    running: HashSet<EntityId>,
    /// A command has started in it.
    wanted: Option<WeakEntity<Terminal>>,
}

fn end(plain: &Plain) -> Option<(u64, usize)> {
    let last = plain.text.lines().next_back().map_or(0, str::len);
    plain.rows.last().map(|row| (*row, last))
}

/// The line and column to go back to. Output that has come since then counts
/// only if the user wants to stay in any case.
fn kept(setting: &Value, place: Option<Place>, plain: &Plain) -> Option<(usize, usize)> {
    let always = setting == "always";
    let place = place.filter(|place| always || *setting == true && place.end == end(plain))?;
    let line = plain.line_of(place.row);
    // The line can be gone from the terminal.
    let there = plain.rows.get(line) == Some(&place.row);
    Some((line, if there { place.column } else { 0 }))
}

/// The line of the next or the previous command.
fn neighbor(commands: &[(usize, String)], line: usize, next: bool) -> Option<&(usize, String)> {
    match next {
        true => commands.iter().find(|(at, _)| *at > line),
        false => commands.iter().rev().find(|(at, _)| *at < line),
    }
}

impl Shown {
    fn place(&self, plain: &Plain, cx: &App) -> Option<Place> {
        let state = self.editor.read(cx);
        let at = state.text().offset_to_point(state.cursor());
        Some(Place {
            row: *plain.rows.get(at.row)?,
            column: at.column,
            end: end(plain),
        })
    }

    fn go_to_column(&self, (line, column): (usize, usize), cx: &mut App) {
        self.editor.update(cx, |state, cx| {
            let text = state.text();
            let start = text.line_start_offset(line);
            let at = start + column.min(text.slice_line(line).len());
            state.set_selected_range(at..at, cx);
        });
    }
}

impl Workbench {
    pub(super) fn show_accessible_terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let term = self.focused_terminal(w, cx);
        if let Some(term) = term.or_else(|| self.active_terminal()).cloned() {
            self.read_terminal(term, w, cx);
        }
    }

    /// Show what this terminal says as a text.
    pub(in crate::workbench) fn read_terminal(
        &mut self,
        term: Entity<Terminal>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plain = term.read(cx).plain();
        let found = Found {
            topic: Topic::Terminal,
            pages: vec![Page {
                title: Topic::Terminal.name().into(),
                text: plain.text.clone(),
                at_end: true,
                code: vec![],
            }],
            page: 0,
        };
        self.open_accessible(found, false, w, cx);
        let place = self.accessible.terminals.places.get(&term.entity_id());
        let kept = kept(self.settings.get(PRESERVE, ""), place.copied(), &plain);
        if let Some(shown) = &mut self.accessible.shown {
            shown.terminal = Some(Source {
                terminal: term.downgrade(),
                plain,
                stale: false,
                pause: None,
            });
            if let Some(place) = kept {
                shown.go_to_column(place, cx);
            }
        }
    }

    pub(super) fn remember_place(&mut self, shown: &Shown, cx: &App) {
        let Some(source) = &shown.terminal else {
            return;
        };
        if let Some(place) = shown.place(&source.plain, cx) {
            let places = &mut self.accessible.terminals.places;
            places.insert(source.terminal.entity_id(), place);
        }
    }

    pub(super) fn go_to_command(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(shown) = &self.accessible.shown else {
            return;
        };
        let Some(source) = &shown.terminal else {
            return;
        };
        let found = neighbor(&source.plain.commands, shown.line(cx), next);
        let text = match found {
            Some((line, text)) => {
                shown.go_to(*line, cx);
                text.clone()
            }
            None if next => "There is no command below.".into(),
            None => "There is no command above.".into(),
        };
        self.announce(text, cx);
        cx.notify();
    }

    /// A terminal has new output, or a command of it has ended.
    pub(in crate::workbench) fn terminal_wrote(
        &mut self,
        term: &Entity<Terminal>,
        ended: bool,
        cx: &mut Context<Self>,
    ) {
        let id = term.entity_id();
        let text = self.accessible.text_mut();
        let source = text.and_then(|text| text.terminal.as_mut());
        if let Some(source) = source.filter(|source| source.terminal.entity_id() == id)
            && source.pause.is_none()
        {
            source.pause = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                let _ = this.update(cx, |app, cx| {
                    let text = app.accessible.text_mut();
                    if let Some(source) = text.and_then(|text| text.terminal.as_mut()) {
                        source.stale = true;
                        source.pause = None;
                        cx.notify();
                    }
                });
            }));
        }
        if self.settings.get(FOCUS, "") != true {
            return;
        }
        let memory = &mut self.accessible.terminals;
        let runs = term.read(cx).running().is_some();
        let ran = match runs {
            true => !memory.running.insert(id),
            false => memory.running.remove(&id),
        };
        if !ran && (runs || ended) {
            memory.wanted = Some(term.downgrade());
            cx.notify();
        }
    }

    pub(super) fn sync_read_terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.accessible.terminals.wanted.take();
        if let Some(term) = wanted.and_then(|term| term.upgrade())
            && self.accessible.shown.is_none()
            && self.picker.is_none()
            && self.focused_terminal(w, cx) == Some(&term)
        {
            self.show_accessible_terminal(w, cx);
        }
        let Some(shown) = &mut self.accessible.shown else {
            return;
        };
        let Some(source) = shown.terminal.as_mut().filter(|source| source.stale) else {
            return;
        };
        source.stale = false;
        let Some(term) = source.terminal.upgrade() else {
            return;
        };
        let plain = term.read(cx).plain();
        if plain == source.plain {
            return;
        }
        let last = std::mem::replace(&mut source.plain, plain);
        let state = shown.editor.read(cx);
        let (range, y) = (state.selected_range(), state.scroll_y_f64());
        let follows = range.is_empty() && range.end == state.text().len();
        let place = shown.place(&last, cx);
        let plain = &shown.terminal.as_ref().unwrap().plain;
        shown.pages[0].text = plain.text.clone();
        let line = place.map(|place| (plain.line_of(place.row), place.column));
        // The first lines go when the terminal is full.
        let same_start = plain.rows.first() == last.rows.first();
        shown.editor.update(cx, |state, cx| {
            state.set_value(plain.text.clone(), w, cx);
            if follows {
                let end = state.text().len();
                state.set_selected_range(end..end, cx);
            } else if same_start {
                state.set_selected_range(range, cx);
                state.set_scroll_y_f64(y, cx);
            }
        });
        if !follows
            && !same_start
            && let Some(line) = line
        {
            shown.go_to_column(line, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(rows: &[u64], text: &str) -> Plain {
        Plain {
            text: text.into(),
            rows: rows.to_vec(),
            commands: vec![],
        }
    }

    #[test]
    fn a_place_is_kept_until_there_is_new_output() {
        let old = plain(&[4, 5, 7], "a\nbb\nccc");
        let place = Place {
            row: 5,
            column: 1,
            end: end(&old),
        };
        assert_eq!(place.end, Some((7, 3)));
        let all = |plain: &Plain| {
            let settings = [json!(false), json!(true), json!("always")];
            settings.map(|setting| kept(&setting, Some(place), plain))
        };
        assert_eq!(all(&old), [None, Some((1, 1)), Some((1, 1))]);
        let new = plain(&[4, 5, 7, 8], "a\nbb\nccc\nd");
        assert_eq!(all(&new), [None, None, Some((1, 1))]);
        // The terminal has forgotten the line.
        let later = plain(&[8, 9], "d\ne");
        assert_eq!(all(&later), [None, None, Some((0, 0))]);
        assert_eq!(kept(&json!("always"), None, &old), None);
    }

    #[test]
    fn commands_are_above_and_below_a_line() {
        let commands = [(0, "make".to_owned()), (4, "ls".to_owned())];
        let at = |line, next| neighbor(&commands, line, next).map(|(line, _)| *line);
        assert_eq!([at(0, true), at(4, true)], [Some(4), None]);
        assert_eq!(
            [at(9, false), at(4, false), at(0, false)],
            [Some(4), Some(0), None]
        );
    }
}
