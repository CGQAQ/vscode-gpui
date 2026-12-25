//! VS Code cursor commands run synchronously. Publish the final selections
//! before acknowledging executeCommand, even for read-only provider text.
pub(super) mod column_select;
pub(super) mod columns;
pub(super) mod locale_words;
mod rows;
pub(super) mod stops;
pub(super) mod words;

use super::*;
use gpui_kit::component::input::RopeExt;
use locale_words::Rules;
use rows::Rows;
use std::ops::Range;

type Selection = (Range<usize>, bool);

fn byte_of(text: &str, character: usize) -> usize {
    let mut units = 0;
    for (at, ch) in text.char_indices() {
        if units >= character {
            return at;
        }
        units += ch.len_utf16();
    }
    text.len()
}

/// The column that is shown for a UTF-16 character of a line.
pub(super) fn column_of(text: &str, character: usize, tab: usize) -> usize {
    columns::visible(&text[..byte_of(text, character)], tab)
}

/// The UTF-16 character nearest to a shown column.
pub(super) fn column_at(text: &str, column: usize, tab: usize) -> usize {
    let (byte, _) = columns::offset(text, column, tab);
    text[..byte].encode_utf16().count()
}

#[derive(Clone, Copy, Debug, Default)]
struct Goal {
    // Retain only the columns lost to short lines and tab/grapheme snapping.
    // The same offset can have different logical and wrapped columns.
    leftover: isize,
    sticky: bool,
    // A soft wrap has two caret positions at the same document offset.
    trailing: bool,
}

impl Goal {
    fn target(self, visible: usize) -> usize {
        if self.sticky {
            usize::MAX
        } else {
            visible.saturating_add_signed(self.leftover)
        }
    }

    fn remember(&mut self, column: usize, actual: usize) {
        self.sticky = column == usize::MAX;
        if !self.sticky {
            self.leftover = column as isize - actual as isize;
        }
    }
}

pub(super) struct Memory {
    /// Another one after the cursor went to another cell.
    editor: gpui::EntityId,
    version: u64,
    selections: Vec<Selection>,
    goals: Vec<Goal>,
}

/// Moves the cursors of a text that nobody can change and no editor shows.
#[derive(Default)]
pub(super) struct Reader {
    selections: Vec<Selection>,
    goals: Vec<Goal>,
}

impl Reader {
    /// The selections after a command, if it moves cursors.
    pub(super) fn go(
        &mut self,
        state: &EditorState,
        (id, args): (&str, &Value),
        page: usize,
        separators: &str,
        tab_size: usize,
    ) -> Option<Vec<Selection>> {
        let motion = Motion::parse(id, args, page)?;
        let text = state.value();
        let rows = Rows::new(state, &text, tab_size);
        let selections = state.selections();
        if self.selections != selections {
            self.goals.clear();
        }
        // The host does not look for the words of these texts.
        let words = locale_words::Rules {
            separators,
            segments: None,
        };
        let goals = self.goals.iter().copied().map(Some);
        let goals = goals.chain(std::iter::repeat(None));
        let (next, goals) = (selections.iter().zip(goals))
            .map(|(selection, goal)| {
                let goal = goal.unwrap_or_default();
                motion.apply(&rows, selection, goal, words, selections.len() > 1)
            })
            .unzip();
        (self.selections, self.goals) = (next, goals);
        Some(self.selections.clone())
    }
}

#[derive(Debug, PartialEq)]
enum Unit {
    Logical,
    Wrapped,
    Folded,
}

#[derive(Debug, PartialEq)]
enum Destination {
    Word(words::Word),
    Horizontal { right: bool, half: bool },
    Vertical { down: bool, unit: Unit },
    Blank { down: bool, wrapped: bool },
    Home,
    End { sticky: bool },
    LineStart,
    LineEnd,
    Top,
    Bottom,
    WrapStart,
    WrapEnd,
    WrapFirst,
    WrapLast,
    WrapCenter,
    ViewTop,
    ViewBottom,
    ViewCenter,
    ViewOutside,
}

struct Motion {
    to: Destination,
    count: usize,
    select: bool,
}

fn direction(id: &str) -> Option<&str> {
    let name = id.strip_prefix("cursor")?;
    let name = name.strip_suffix("Select").unwrap_or(name);
    matches!(
        name,
        "Left"
            | "Right"
            | "Up"
            | "Down"
            | "PageUp"
            | "PageDown"
            | "Home"
            | "End"
            | "LineStart"
            | "LineEnd"
            | "Top"
            | "Bottom"
    )
    .then_some(name)
}

pub(super) fn handles(id: &str) -> bool {
    id == "cursorMove" || direction(id).is_some() || words::Word::parse(id).is_some()
}

impl Motion {
    fn parse(id: &str, args: &Value, page: usize) -> Option<Self> {
        use Destination::*;
        let count = |key: &str, default| match &args[key] {
            Value::Null => Some(default),
            value => value
                .as_u64()
                .filter(|&n| n <= i32::MAX as u64)
                .map(|n| if n == 0 { default } else { n as usize }),
        };
        if id == "cursorMove" {
            let name = args["to"].as_str()?;
            let by = args["by"].as_str().unwrap_or("");
            let to = match name {
                "left" | "right" => Horizontal {
                    right: name == "right",
                    half: by == "halfLine",
                },
                "up" | "down" => Vertical {
                    down: name == "down",
                    unit: match by {
                        "wrappedLine" => Unit::Wrapped,
                        "foldedLine" => Unit::Folded,
                        _ => Unit::Logical,
                    },
                },
                "prevBlankLine" | "nextBlankLine" => Blank {
                    down: name == "nextBlankLine",
                    wrapped: by == "wrappedLine",
                },
                "wrappedLineStart" => WrapStart,
                "wrappedLineEnd" => WrapEnd,
                "wrappedLineFirstNonWhitespaceCharacter" => WrapFirst,
                "wrappedLineLastNonWhitespaceCharacter" => WrapLast,
                "wrappedLineColumnCenter" => WrapCenter,
                "viewPortTop" => ViewTop,
                "viewPortBottom" => ViewBottom,
                "viewPortCenter" => ViewCenter,
                "viewPortIfOutside" => ViewOutside,
                _ => return None,
            };
            return Some(Self {
                to,
                count: count("value", 1)?,
                select: args["select"] == true,
            });
        }
        if let Some(word) = words::Word::parse(id) {
            return Some(Self {
                to: Word(word),
                count: 1,
                select: id.ends_with("Select"),
            });
        }
        let name = direction(id)?;
        let to = match name {
            "Left" | "Right" => Horizontal {
                right: name == "Right",
                half: false,
            },
            "Up" | "PageUp" | "Down" | "PageDown" => Vertical {
                down: name.ends_with("Down"),
                unit: Unit::Wrapped,
            },
            "Home" => Home,
            "End" => End {
                sticky: args["sticky"] == true,
            },
            "LineStart" => LineStart,
            "LineEnd" => LineEnd,
            "Top" => Top,
            "Bottom" => Bottom,
            _ => return None,
        };
        let count = if name.starts_with("Page") {
            count("pageSize", page)?
        } else {
            1
        };
        Some(Self {
            to,
            count,
            select: id.ends_with("Select"),
        })
    }

    fn apply(
        &self,
        rows: &Rows,
        selection: &Selection,
        previous: Goal,
        rules: Rules,
        multiple: bool,
    ) -> (Selection, Goal) {
        use Destination::*;
        let (range, reversed) = selection;
        let (anchor, head) = if *reversed {
            (range.end, range.start)
        } else {
            (range.start, range.end)
        };
        let mut goal = Goal::default();
        let line = rows.line(head);
        let wrap = rows.wrap(head, previous.trailing);
        let at = match self.to {
            Word(word) => word.among(rows.text, head, rules, multiple),
            Horizontal { right, half } => {
                if !self.select && !range.is_empty() {
                    if right { range.end } else { range.start }
                } else {
                    rows.horizontal(wrap, head, right, self.count, half)
                }
            }
            Vertical { down, ref unit } => {
                let origin = if self.select {
                    head
                } else if down {
                    range.end
                } else {
                    range.start
                };
                let start = if origin == head {
                    previous
                } else {
                    Goal::default()
                };
                let Some(at) = rows.vertical(origin, start, down, self.count, unit, &mut goal)
                else {
                    return (selection.clone(), previous);
                };
                at
            }
            Blank { down, wrapped } => rows.blank(head, previous.trailing, down, wrapped),
            Home => {
                let first = rows.first(&wrap);
                let indent = rows.first(&line);
                if wrap.start != line.start && head != first {
                    first
                } else if head == indent {
                    line.start
                } else {
                    indent
                }
            }
            End { sticky } => {
                goal.sticky = sticky;
                goal.trailing = true;
                if head == wrap.end { line.end } else { wrap.end }
            }
            LineStart => line.start,
            LineEnd => line.end,
            Top => 0,
            Bottom => rows.text.len(),
            WrapStart => wrap.start,
            WrapEnd => {
                goal.trailing = true;
                wrap.end
            }
            WrapFirst => rows.first(&wrap),
            WrapLast => {
                let end = wrap.start + rows.text[wrap.clone()].trim_end_matches([' ', '\t']).len();
                goal.trailing = end == wrap.end;
                end
            }
            WrapCenter => wrap.start + columns::center(&rows.text[wrap]),
            ViewTop | ViewBottom | ViewCenter => rows.view_line(&self.to, self.count),
            ViewOutside => {
                let Some(at) = rows.clamp_to_view(head, previous, &mut goal) else {
                    return (selection.clone(), previous);
                };
                at
            }
        };
        let anchor = if self.select { anchor } else { at };
        ((at.min(anchor)..at.max(anchor), at < anchor), goal)
    }
}

/// Lines in one page, leaving two lines of context as Code OSS does.
fn page(state: &EditorState) -> usize {
    state
        .line_height()
        .filter(|h| *h > gpui::px(0.))
        .map_or(1, |height| {
            ((state.input_bounds().size.height / height) as usize)
                .saturating_sub(2)
                .max(1)
        })
}

impl Workbench {
    pub(super) fn move_cursor(
        &mut self,
        id: &str,
        args: &Value,
        from_host: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // An editor inside of a comparison has cursors of its own.
        let types = self.groups.is_inner(self.active) && self.diff_viewer_focus().is_none();
        if self.compares_in_front() && !types {
            return self.read_comparison(id, args, window, cx);
        }
        if words::Word::parse(id).is_some() && self.waits_for_words(id, args, from_host, window, cx)
        {
            return true;
        }
        let page = self
            .tabs
            .get(self.active)
            .and_then(Tab::editor)
            .map_or(1, |editor| page(editor.read(cx)));
        Motion::parse(id, args, page)
            .is_some_and(|motion| self.apply_motion(motion, None, from_host, window, cx))
    }

    /// Bring the active cursor into display rows that are about to be shown.
    pub(super) fn clamp_cursor(
        &mut self,
        rows: Range<usize>,
        select: bool,
        from_host: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let motion = Motion {
            to: Destination::ViewOutside,
            count: 1,
            select,
        };
        self.apply_motion(motion, Some(rows), from_host, window, cx)
    }

    fn apply_motion(
        &mut self,
        motion: Motion,
        shown: Option<Range<usize>>,
        from_host: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let (editor, text, version, tab_size, path, language) = match (tab, tab.placed_text()) {
            (Tab::Doc(_) | Tab::Notebook(_) | Tab::Search(_), Some((doc, path))) => (
                &doc.editor,
                doc.text.as_ref(),
                doc.version,
                doc.indent.tab_size,
                path,
                doc.language(),
            ),
            (Tab::Virtual(doc), _) => (
                &doc.editor,
                doc.text.as_ref(),
                doc.version,
                self.settings.tab_size(None, &doc.language).tab_size,
                None,
                doc.language.as_str(),
            ),
            _ => return false,
        };
        let state = editor.read(cx);
        if state.is_composing() || state.text().len() != text.len() {
            return false;
        }
        let separators = if matches!(motion.to, Destination::Word(_)) {
            self.settings
                .at(path, "editor.wordSeparators", language)
                .as_str()
        } else {
            None
        }
        .unwrap_or(words::DEFAULT_SEPARATORS);
        let rules = Rules {
            separators,
            segments: self.word_segments(),
        };
        let tab_id = tab.tab_id();
        let selections = state.selections();
        let memory = self.cursor_goals.get(&tab_id).filter(|memory| {
            memory.editor == editor.entity_id()
                && memory.version == version
                && memory.selections == selections
        });
        let primary_only = shown.is_some()
            || matches!(
                motion.to,
                Destination::ViewTop | Destination::ViewBottom | Destination::ViewCenter
            );
        let stops = self.settings.tab_stops(path, language, tab_size);
        let rows = Rows::new(state, text, tab_size)
            .showing(shown)
            .below(self.hides_first_line(editor))
            .stopping(stops.is_some());
        let (next, goals): (Vec<_>, Vec<_>) = selections
            .iter()
            .take(if primary_only { 1 } else { selections.len() })
            .enumerate()
            .map(|(i, selection)| {
                motion.apply(
                    &rows,
                    selection,
                    memory
                        .and_then(|m| m.goals.get(i))
                        .copied()
                        .unwrap_or_default(),
                    rules,
                    selections.len() > 1,
                )
            })
            .unzip();
        if from_host {
            self.selection_input.command(editor);
        }
        let moved = next != selections;
        if moved {
            editor.update(cx, |state, cx| {
                for (range, reversed) in &next {
                    let head = if *reversed { range.start } else { range.end };
                    let point = state.text().offset_to_point(head);
                    if state.display_map().is_buffer_line_hidden(point.row) {
                        state.unfold_at(lsp_types::Position::new(point.row as u32, 0), cx);
                    }
                }
                state.set_selections(next.clone(), cx);
            });
        }
        let editor = editor.entity_id();
        if let Tab::Virtual(_) = self.tabs[self.active] {
            self.virtual_selection(self.active, cx);
        } else if let Some(doc) = self.tabs[self.active].text_mut()
            && doc.capture_selections(cx)
        {
            self.send_selection(self.active);
        }
        // Only reuse these goals if GPUI kept all selections in this order.
        // Merging overlaps invalidates the saved list on the next command.
        self.cursor_goals.insert(
            tab_id,
            Memory {
                editor,
                version,
                selections: next,
                goals,
            },
        );
        if moved {
            if let Some(doc) = self.tabs[self.active].text() {
                self.check_smart_select(doc.selection);
            }
            self.refresh_signature(None, window, cx);
            self.refresh_highlights(false, cx);
            self.follow_names(cx);
            self.leave_inline(cx);
            self.cancel_completion(cx);
        }
        cx.notify();
        true
    }
}
