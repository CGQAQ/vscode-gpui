//! Only extension-owned terminals participate in link queries. Offsets in
//! extension results count UTF-16 code units, not bytes or display columns.
use super::*;
use crate::host::terminals::Link;
use std::ops::RangeInclusive;

#[derive(PartialEq, Eq)]
struct Line {
    text: String,
    cells: Vec<(Position, Range<usize>)>,
}

impl Line {
    fn read(screen: &Screen, mut row: u16) -> Option<Self> {
        let (rows, cols) = screen.size();
        if row >= rows {
            return None;
        }
        while row > 0 && screen.row_wrapped(row - 1) {
            row -= 1;
        }
        let mut text = String::new();
        let mut cells = Vec::new();
        let mut index = 0;
        loop {
            for col in 0..cols {
                let cell = screen.cell(row, col)?;
                if cell.is_wide_continuation() {
                    if let Some((_, range)) = cells.last().cloned() {
                        cells.push(((row, col), range));
                    }
                    continue;
                }
                let part = if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                };
                let end = index + part.encode_utf16().count();
                if end > 4096 {
                    return None;
                }
                text.push_str(part);
                cells.push(((row, col), index..end));
                index = end;
            }
            if row + 1 >= rows || !screen.row_wrapped(row) {
                break;
            }
            row += 1;
        }
        text.truncate(text.trim_end_matches(' ').len());
        (!text.is_empty()).then_some(Self { text, cells })
    }

    fn span(&self, link: &Link) -> Option<RangeInclusive<Position>> {
        let end = link.start_index.checked_add(link.length)?;
        let start = self
            .cells
            .iter()
            .find(|(_, r)| r.start == link.start_index)?
            .0;
        let last = self.cells.iter().rfind(|(_, r)| r.end == end)?.0;
        (link.length > 0 && start <= last).then_some(start..=last)
    }
}

#[derive(Default)]
pub(super) struct Links {
    pub enabled: bool,
    pub session: u64,
    pub hover: Option<Position>,
    line: Option<Line>,
    items: Vec<(Link, RangeInclusive<Position>)>,
}

impl Links {
    pub fn query(&mut self, screen: &Screen, at: Position) -> Option<TerminalEvent> {
        self.hover = Some(at);
        let line = Line::read(screen, at.0);
        if line == self.line {
            return None;
        }
        self.items.clear();
        self.session += 1;
        self.line = line;
        Some(TerminalEvent::Links {
            session: self.session,
            line: self.line.as_ref()?.text.clone(),
        })
    }

    fn accept(&mut self, session: u64, links: Vec<Link>) {
        if self.session == session
            && let Some(line) = &self.line
        {
            self.items = links
                .into_iter()
                .filter_map(|link| {
                    let span = line.span(&link)?;
                    Some((link, span))
                })
                .collect();
        }
    }

    pub fn at(&self, screen: &Screen, pos: Position) -> Option<&(Link, RangeInclusive<Position>)> {
        let found = self.items.iter().find(|(_, span)| span.contains(&pos))?;
        // The PTY may have scrolled or redrawn since the provider was queried.
        (self.line == Line::read(screen, pos.0)).then_some(found)
    }
}

impl Terminal {
    pub fn enable_links(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.links = Links {
            enabled,
            session: self.links.session + 1,
            ..Default::default()
        };
        cx.notify();
    }

    pub fn accept_links(&mut self, session: u64, links: Vec<Link>, cx: &mut Context<Self>) {
        self.links.accept(session, links);
        cx.notify();
    }

    pub(super) fn link_position(&self, point: Point<Pixels>) -> Option<Position> {
        if !self.links.enabled || !self.bounds.contains(&point) {
            return None;
        }
        let local = point - self.bounds.origin;
        Some((
            (local.y / self.look.cell.height) as u16,
            (local.x / self.look.cell.width) as u16,
        ))
    }

    pub(super) fn hover_links(&mut self, at: Option<Position>, cx: &mut Context<Self>) {
        let old = self.links.hover;
        if let Some(pos) = at {
            let parser = self.session.parser.lock().unwrap();
            if let Some(event) = self.links.query(parser.screen(), pos) {
                cx.emit(event);
            }
        } else {
            self.links.hover = None;
        }
        if old != self.links.hover {
            cx.notify();
        }
    }

    pub(super) fn activate_link(&self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if event.modifiers != gpui::Modifiers::secondary_key(cx) {
            return false;
        }
        let Some(pos) = self.link_position(event.position) else {
            return false;
        };
        let parser = self.session.parser.lock().unwrap();
        let Some((link, _)) = self.links.at(parser.screen(), pos) else {
            return false;
        };
        cx.emit(TerminalEvent::ActivateLink {
            session: self.links.session,
            link: link.id,
        });
        cx.stop_propagation();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vt100::Parser;

    fn link(start_index: usize, length: usize) -> Link {
        Link {
            id: 7,
            start_index,
            length,
            label: None,
        }
    }

    #[test]
    fn wrapped_link_spans_wide_cells_and_combining_characters() {
        let mut parser = Parser::new(3, 6, 0);
        parser.process("🎯中e\u{301} abc".as_bytes());
        let line = Line::read(parser.screen(), 1).unwrap();
        assert_eq!(line.text, "🎯中e\u{301} abc");
        assert_eq!(line.span(&link(0, 2)), Some((0, 0)..=(0, 1)));
        assert_eq!(line.span(&link(2, 6)), Some((0, 2)..=(1, 1)));
        assert_eq!(line.span(&link(1, 1)), None);
        assert_eq!(line.span(&link(3, 1)), None);
    }

    #[test]
    fn ignore_stale_results_and_changed_output() {
        let mut parser = Parser::new(3, 20, 0);
        parser.process(b"one\r\ntwo");
        let mut links = Links::default();
        assert!(links.query(parser.screen(), (0, 0)).is_some());
        assert!(links.query(parser.screen(), (0, 1)).is_none());
        assert!(links.query(parser.screen(), (1, 0)).is_some());
        links.accept(1, vec![link(0, 3)]);
        assert!(links.at(parser.screen(), (1, 1)).is_none());
        links.accept(2, vec![link(0, 3)]);
        assert!(links.at(parser.screen(), (1, 1)).is_some());
        assert!(links.at(parser.screen(), (1, 3)).is_none());
        parser.process(b"\rnew");
        assert!(links.at(parser.screen(), (1, 1)).is_none());
    }
}
