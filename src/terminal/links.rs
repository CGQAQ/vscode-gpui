//! Links under the mouse. Extensions name some of them, and their offsets
//! count UTF-16 code units, not bytes or display columns. All others are found
//! in the output itself.
use super::{
    buffer::{Buffer, Line, Spot},
    targets::{Above, Ask, Target},
    *,
};
use crate::{
    host::terminals::Link,
    workbench::locale::{Tooltip, translated},
};
use gpui::{Task, anchored, deferred, point};
use std::time::Duration;

/// A line of output, which can go on in several rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Text {
    pub text: String,
    /// The cells of each letter, and where it is in the text.
    cells: Vec<(Spot, u16, Range<usize>)>,
    /// Parts that look different from each other.
    parts: Vec<Range<usize>>,
}

/// Of a longer line, only this many letters around the mouse can have links.
const LONGEST: usize = 4096;

impl Text {
    pub fn read(buffer: &mut Buffer, line: Line) -> Option<Self> {
        let mut whole = buffer.whole_line(line);
        let cols = whole.end.1;
        let half = LONGEST as Line / Line::from(cols.max(1)) / 2;
        whole.start.0 = whole.start.0.max(line.saturating_sub(half));
        whole.end.0 = whole.end.0.min(line + half);
        let mut this = Self::default();
        let mut look = None;
        for line in whole.start.0..=whole.end.0 {
            buffer.row(line, |screen, row| {
                for col in 0..cols {
                    let Some(cell) = screen.cell(row, col) else {
                        break;
                    };
                    if cell.is_wide_continuation() {
                        continue;
                    }
                    let start = this.text.len();
                    this.text.push_str(match cell.has_contents() {
                        true => cell.contents(),
                        false => " ",
                    });
                    let end = this.text.len();
                    let end_col = col + 1 + u16::from(cell.is_wide());
                    this.cells.push(((line, col), end_col, start..end));
                    let now = Some((
                        cell.bold(),
                        cell.dim(),
                        cell.italic(),
                        cell.underline(),
                        cell.inverse(),
                    ));
                    if look != now {
                        look = now;
                        this.parts.push(start..end);
                    } else if let Some(part) = this.parts.last_mut() {
                        part.end = end;
                    }
                }
            });
        }
        let end = this.text.trim_end_matches(' ').len();
        this.text.truncate(end);
        // Behind the last change of the look is no name, only its end.
        this.parts.pop();
        for part in &mut this.parts {
            part.end = part.end.min(end);
        }
        this.parts.retain(|part| !part.is_empty());
        (!this.text.is_empty()).then_some(this)
    }

    /// The cells of a part of the text that begins and ends with a letter.
    pub fn span(&self, part: &Range<usize>) -> Option<Range<Spot>> {
        let start = self.cells.iter().find(|cell| cell.2.start == part.start)?;
        let end = self.cells.iter().rfind(|cell| cell.2.end == part.end)?;
        (start.0 <= end.0 && !part.is_empty()).then_some(start.0..(end.0.0, end.1))
    }

    /// The part between two counts of UTF-16 code units.
    fn units(&self, start: usize, len: usize) -> Option<Range<usize>> {
        let end = start.checked_add(len)?;
        let (mut units, mut from) = (0, None);
        for (at, ch) in self.text.char_indices() {
            if units == start {
                from = Some(at);
            }
            if units == end {
                return Some(from?..at);
            }
            units += ch.len_utf16();
        }
        (units == end).then_some(from?..self.text.len())
    }
}

/// Text that a program made a link, with an address that nobody sees.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Anchor {
    pub range: Range<Spot>,
    pub address: String,
    text: String,
}

#[derive(Default)]
pub(super) struct Anchors {
    open: Option<(Spot, String)>,
    /// In the order of the output.
    done: Vec<Anchor>,
}

impl Anchors {
    /// The most that are kept.
    const MOST: usize = 5000;

    /// A row of the screen went away, and those below it moved up.
    pub fn removed(&mut self, gone: Line) {
        for Range { start, end } in self.done.iter_mut().map(|link| &mut link.range) {
            for line in [&mut start.0, &mut end.0] {
                *line -= Line::from(*line > gone);
            }
        }
    }

    /// Take a report of a program. The newest rows have to be in view.
    pub fn osc(&mut self, screen: &mut vt100::Screen, top: Line, params: &[&[u8]]) {
        let [b"8", _, address @ ..] = params else {
            return;
        };
        let (row, col) = screen.cursor_position();
        let at = (top + Line::from(row), col);
        if let Some((start, address)) = self.open.take()
            && start < at
            && at.0 - start.0 < 16
        {
            let range = tight(screen, top, start..at);
            let text = buffer::text(screen, top, range.clone(), "\n");
            self.done.retain(|old| old.range.start != range.start);
            if !text.is_empty() {
                self.done.push(Anchor {
                    range,
                    address,
                    text,
                });
            }
            if self.done.len() > Self::MOST {
                self.done.remove(0);
            }
        }
        let address = String::from_utf8_lossy(&address.join(&b';')).into_owned();
        if !address.is_empty() && !address.chars().any(char::is_control) {
            self.open = Some((at, address));
        }
    }

    pub fn trim(&mut self, oldest: Line) {
        self.done.retain(|anchor| anchor.range.start.0 >= oldest);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Windows can begin a link before it goes to the line of the text. Leave out
/// the empty rests of lines.
fn tight(screen: &mut vt100::Screen, top: Line, mut range: Range<Spot>) -> Range<Spot> {
    let cols = screen.size().1;
    let mut empty = |part| buffer::text(screen, top, part, "").is_empty();
    while range.start.0 < range.end.0 && empty(range.start..(range.start.0, cols)) {
        range.start = (range.start.0 + 1, 0);
    }
    while range.start.0 < range.end.0 && empty((range.end.0, 0)..range.end) {
        range.end = (range.end.0 - 1, cols);
    }
    range
}

impl Buffer {
    /// The links of programs on these lines, unless something else is there
    /// now.
    pub(super) fn anchors(&mut self, lines: Range<Line>) -> Vec<Anchor> {
        let top = self.top();
        let on = |anchor: &&Anchor| {
            anchor.range.start.0 < lines.end && anchor.range.end.0 >= lines.start
        };
        let found = &self.callbacks().anchors.done;
        let mut found: Vec<_> = found.iter().filter(on).cloned().collect();
        found.retain(|anchor| {
            buffer::text(self.screen_mut(), top, anchor.range.clone(), "\n") == anchor.text
        });
        found
    }
}

/// What a click on a link does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Goal {
    /// An extension knows, by the number.
    Named(u64, Option<String>),
    Target(Target),
}

impl Goal {
    /// Whether to show it before someone asks for links.
    pub fn sure(&self) -> bool {
        !matches!(self, Self::Target(target) if !target.sure())
    }

    pub fn label(&self, inside: impl Fn(&Path) -> bool) -> String {
        match self {
            Self::Named(_, Some(label)) => label.clone(),
            Self::Target(Target::File(..)) => "Open file in editor".into(),
            Self::Target(Target::Folder(path)) if inside(path) => "Focus folder in explorer".into(),
            Self::Target(Target::Folder(_)) => "Open folder in new window".into(),
            Self::Target(Target::Word(..)) => "Search workspace".into(),
            // Only here the text does not tell where it goes.
            Self::Target(Target::Anchor(address)) => address.clone(),
            _ => "Follow link".into(),
        }
    }
}

/// The name of a file above lines with numbers.
#[derive(Default)]
struct Name {
    /// It is in the first of these lines, and no other is between them.
    lines: Range<Line>,
    above: Option<Above>,
    text: Option<String>,
}

impl Name {
    /// No name is further away than this.
    const FAR: Line = 1000;

    fn find(&mut self, buffer: &mut Buffer, above: Above, line: Line) -> Option<String> {
        if self.above == Some(above) && self.lines.contains(&line) && line > self.lines.start {
            return self.text.clone();
        }
        let oldest = buffer.oldest().max(line.saturating_sub(Self::FAR));
        let mut at = line;
        self.text = None;
        while at > oldest && self.text.is_none() {
            let whole = buffer.whole_line(at - 1);
            at = whole.start.0;
            self.text = above.name(buffer.text(whole).trim_end());
        }
        self.above = Some(above);
        self.lines = at..line;
        self.text.clone()
    }
}

type Hit = (Goal, Range<Spot>);

#[derive(Default)]
pub(super) struct Links {
    /// Extensions can name links.
    pub named: bool,
    pub session: u64,
    /// Where the command of an extension started.
    pub base: Option<PathBuf>,
    pub hover: Option<Position>,
    line: Option<Text>,
    /// Those of extensions come first.
    items: Vec<Hit>,
    found: Vec<Hit>,
    find: Option<Task<()>>,
    /// The key that opens links is down.
    armed: bool,
    /// Those of the workspace.
    folders: Vec<PathBuf>,
    /// The link that the mouse is on, and whether it has been there for long.
    rested: Option<(Range<Spot>, bool)>,
    wait: Option<Task<()>>,
    /// The mouse has not moved since it was on a link.
    stays: bool,
    again: Option<Task<()>>,
}

/// The link under the mouse, if someone should see it.
pub(super) struct Shown {
    /// In the rows of the view.
    pub cells: Range<Position>,
    pub hint: Option<String>,
    /// It is time to show the hint.
    pub rested: bool,
}

/// The part of a range that is in view.
fn in_view(range: &Range<Spot>, view: Line) -> Option<Range<Position>> {
    let at = |(line, col): Spot| Some((u16::try_from(line.checked_sub(view)?).ok()?, col));
    let end = at(range.end)?;
    Some(at(range.start).unwrap_or_default()..end)
}

impl Links {
    /// Whether another line is under the mouse now.
    fn query(&mut self, buffer: &mut Buffer, at: Position) -> bool {
        self.hover = Some(at);
        let line = buffer.view() + Line::from(at.0);
        let line = Text::read(buffer, line);
        if line == self.line {
            return false;
        }
        self.items.clear();
        self.found.clear();
        self.find = None;
        self.session += 1;
        self.line = line;
        true
    }

    fn accept(&mut self, session: u64, links: Vec<Link>) {
        if self.session == session
            && let Some(line) = &self.line
        {
            let items = links.into_iter().filter_map(|link| {
                let part = line.units(link.start_index, link.length)?;
                let goal = Goal::Named(link.id, link.label);
                Some((goal, line.span(&part)?))
            });
            self.items = items.collect();
        }
    }

    pub fn at(&self, buffer: &mut Buffer, at: Position) -> Option<&Hit> {
        let line = buffer.view() + Line::from(at.0);
        let all = self.items.iter().chain(&self.found);
        let mut all = all.filter(|(_, span)| span.contains(&(line, at.1)));
        let hit = all.next()?;
        // The PTY may have scrolled or redrawn since the line was read.
        (self.line == Text::read(buffer, line)).then_some(hit)
    }
}

/// Wait this long before looking at the disk, so that a mouse on its way
/// across the terminal does nothing.
const REST: Duration = Duration::from_millis(40);
/// And this long before telling what a click does.
const HINT: Duration = Duration::from_millis(500);

impl Terminal {
    /// How many lines above the newest one can be in the list.
    const SEARCHED: Line = 3000;

    pub fn enable_links(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.links = Links {
            named: enabled,
            session: self.links.session + 1,
            base: self.links.base.take(),
            folders: std::mem::take(&mut self.links.folders),
            ..Default::default()
        };
        cx.notify();
    }

    pub fn set_folders(&mut self, folders: Vec<PathBuf>) {
        self.links.folders = folders;
    }

    pub(super) fn shown_link(&self, buffer: &mut Buffer, cx: &App) -> Option<Shown> {
        let (goal, range) = self.links.at(buffer, self.links.hover?)?;
        if !goal.sure() && !self.links.armed {
            return None;
        }
        let inside = |path: &Path| self.links.folders.iter().any(|dir| path.starts_with(dir));
        let key = self.options.link_key(cx).1;
        let hint = || format!("{} ({})", translated(goal.label(inside)), translated(key));
        Some(Shown {
            cells: in_view(range, buffer.view())?,
            hint: (goal.sure() && self.options.link_hints).then(hint),
            rested: matches!(&self.links.rested, Some((on, true)) if on == range),
        })
    }

    /// Start to wait when the mouse comes to another link. The hint is not a
    /// tooltip of the terminal, because that would keep the text of the first
    /// link on the way to the next one.
    fn rest_on_link(&mut self, cx: &mut Context<Self>) {
        let mut buffer = self.session.parser.lock().unwrap();
        let hover = self.links.hover;
        let hit = hover.and_then(|at| self.links.at(&mut buffer, at));
        let range = hit.map(|(_, range)| range.clone());
        drop(buffer);
        self.links.stays |= range.is_some();
        if self.links.rested.as_ref().map(|(range, _)| range) == range.as_ref() {
            return;
        }
        self.links.wait = range.is_some().then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HINT).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some((_, long)) = &mut this.links.rested {
                        *long = true;
                        cx.notify();
                    }
                });
            })
        });
        self.links.rested = range.map(|range| (range, false));
    }

    /// What a click on the link does, above the link.
    pub(super) fn link_hint_view(
        &self,
        shown: &Shown,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<impl IntoElement + use<>> {
        let hint = shown.hint.clone().filter(|_| shown.rested)?;
        let (row, col) = shown.cells.start;
        let cell = self.look.cell;
        let at = point(cell.width * f32::from(col), cell.height * f32::from(row));
        let text = Tooltip::new(hint).build(w, cx);
        let place = anchored().anchor(gpui::Anchor::BottomLeft);
        let place = place.position(self.bounds.origin + at);
        Some(deferred(place.snap_to_window().child(text)).with_priority(1))
    }

    /// The text in view that programs made links.
    pub(super) fn anchors_in_view(&self, buffer: &mut Buffer) -> Vec<Range<Position>> {
        let (view, rows) = (buffer.view(), Line::from(buffer.screen().size().0));
        let anchors = buffer.anchors(view..view + rows).into_iter();
        let cells = anchors.filter_map(|anchor| in_view(&anchor.range, view));
        cells.collect()
    }

    pub fn accept_links(&mut self, session: u64, links: Vec<Link>, cx: &mut Context<Self>) {
        self.links.accept(session, links);
        self.rest_on_link(cx);
        cx.notify();
    }

    pub(super) fn link_position(&self, point: Point<Pixels>) -> Option<Position> {
        if !self.place.contains(&point) {
            return None;
        }
        let local = point - self.bounds.origin;
        Some((
            (local.y / self.look.cell.height) as u16,
            (local.x / self.look.cell.width) as u16,
        ))
    }

    /// The mouse moved.
    pub(super) fn hover_links(&mut self, at: Option<Position>, cx: &mut Context<Self>) {
        self.links.stays = false;
        self.look_for_links(at, cx);
    }

    /// Output can take a link away from below the mouse. It can also bring it
    /// back, because programs write a line in more than one step.
    pub(super) fn refresh_links(&mut self, cx: &mut Context<Self>) {
        if !self.links.stays || self.links.again.is_some() {
            return;
        }
        self.links.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| {
                this.links.again = None;
                this.look_for_links(this.links.hover, cx);
            });
        }));
    }

    fn look_for_links(&mut self, at: Option<Position>, cx: &mut Context<Self>) {
        let old = self.links.hover;
        if let Some(at) = at {
            let mut buffer = self.session.parser.lock().unwrap();
            if self.links.query(&mut buffer, at) {
                drop(buffer);
                self.find_links(cx);
            }
        } else {
            self.links.hover = None;
        }
        self.rest_on_link(cx);
        if old != self.links.hover {
            cx.notify();
        }
    }

    /// The links of the line under the mouse.
    fn find_links(&mut self, cx: &mut Context<Self>) {
        let Some(line) = self.links.line.clone() else {
            return;
        };
        let session = self.links.session;
        if self.links.named {
            cx.emit(TerminalEvent::Links {
                session,
                line: line.text.clone(),
            });
        }
        let first = line.cells[0].0.0;
        let last = line.cells[line.cells.len() - 1].0.0;
        let mut buffer = self.buffer();
        let anchors = buffer.anchors(first..last + 1).into_iter();
        let anchors = anchors.map(|anchor| {
            let goal = Goal::Target(Target::Anchor(anchor.address));
            (goal, anchor.range)
        });
        let found = anchors.collect();
        let ask = self.ask(&mut buffer, &line, first, &mut Name::default());
        drop(buffer);
        self.links.found = found;
        let rest = cx.background_executor().timer(REST);
        self.links.find = Some(cx.spawn(async move |this, cx| {
            rest.await;
            let find = cx.background_spawn(async move { ask.find() });
            let found = find.await;
            let _ = this.update(cx, |this, cx| {
                if this.links.session != session {
                    return;
                }
                let spans = found
                    .into_iter()
                    .filter_map(|(part, target)| Some((Goal::Target(target), line.span(&part)?)));
                this.links.found.extend(spans);
                this.rest_on_link(cx);
                cx.notify();
            });
        }));
    }

    /// Everything that tells where the links of a line lead. The lines come
    /// from the last one up, and `name` keeps what one of them found.
    fn ask(&self, buffer: &mut Buffer, line: &Text, first: Line, name: &mut Name) -> Ask {
        let marks = buffer.marks();
        let now = marks.now().filter(|now| first >= now.prompt());
        let command = marks.around(first).or(now);
        let folder = command.and_then(|command| command.folder.clone());
        let there = self.far_place();
        let whole = |folder: &String| {
            folder.starts_with('/') || Path::new(folder).is_absolute() || there.is_some()
        };
        let start = self.links.base.as_ref().or(self.restart_dir.as_ref());
        Ask {
            text: line.text.clone(),
            parts: line.parts.clone(),
            above: Above::of(&line.text).and_then(|above| name.find(buffer, above, first)),
            folder: folder.filter(whole),
            start: start.map(|start| match there {
                Some(_) => crate::remote::label(start).into(),
                None => start.clone(),
            }),
            home: match &there {
                Some(place) => place.home.clone(),
                None => std::env::home_dir(),
            },
            files: self.options.file_links,
            separators: self.options.separators.clone(),
            windows: self.on_windows(),
            there: there.clone(),
        }
    }

    pub(super) fn arm_links(&mut self, modifiers: gpui::Modifiers, cx: &mut Context<Self>) {
        let armed = modifiers == self.options.link_key(cx).0;
        if self.links.armed != armed {
            self.links.armed = armed;
            cx.notify();
        }
    }

    pub(super) fn activate_link(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if event.modifiers != self.options.link_key(cx).0 {
            return false;
        }
        let Some(at) = self.link_position(event.position) else {
            return false;
        };
        let mut buffer = self.session.parser.lock().unwrap();
        let Some((goal, _)) = self.links.at(&mut buffer, at).cloned() else {
            return false;
        };
        drop(buffer);
        // The hint has done its work until the mouse comes back.
        self.links.wait = None;
        if let Some((_, long)) = &mut self.links.rested {
            *long = false;
        }
        match goal {
            Goal::Named(link, _) => cx.emit(TerminalEvent::ActivateLink {
                session: self.links.session,
                link,
            }),
            Goal::Target(target) => cx.emit(Wish::Open(target)),
        }
        cx.stop_propagation();
        true
    }

    /// All links of the terminal, those in view first and lower ones before
    /// upper ones. Of long output only the newest lines count.
    pub fn all_links(&self, cx: &App) -> Task<Vec<Listed>> {
        let mut buffer = self.buffer();
        let (oldest, view, newest) = (buffer.oldest(), buffer.view(), buffer.newest());
        let below = view + Line::from(buffer.screen().size().0);
        // Each look at another computer takes its time.
        let (oldest, newest) = match self.is_far() {
            true => (view, newest.min(below - 1)),
            false => (
                oldest.max(newest.saturating_sub(Self::SEARCHED)).min(view),
                newest,
            ),
        };
        let mut asks = vec![];
        for part in [view..below, below..newest + 1, oldest..view] {
            let mut line = part.end;
            let mut name = Name::default();
            while line > part.start {
                let whole = buffer.whole_line(line - 1);
                line = whole.start.0;
                // A line that begins above the view is in the last part.
                if (part.contains(&line) || part.start == oldest)
                    && let Some(text) = Text::read(&mut buffer, line)
                {
                    asks.push((self.ask(&mut buffer, &text, line, &mut name), text));
                }
            }
        }
        let anchors = buffer.anchors(oldest..newest + 1);
        drop(buffer);
        cx.background_spawn(async move {
            let anchors = anchors.into_iter().rev().map(|anchor| Listed {
                text: anchor.text,
                target: Target::Anchor(anchor.address),
                range: anchor.range,
            });
            let mut all: Vec<_> = anchors.collect();
            for (ask, text) in asks {
                let links = ask.find().into_iter().rev();
                all.extend(links.filter_map(|(part, target)| {
                    Some(Listed {
                        range: text.span(&part)?,
                        text: text.text[part].to_owned(),
                        target,
                    })
                }));
            }
            all
        })
    }

    /// The first line in view.
    pub fn place(&self) -> u64 {
        self.buffer().view()
    }

    /// Scroll back to such a line, and select nothing.
    pub fn return_to(&mut self, line: u64, cx: &mut Context<Self>) {
        let mut buffer = self.buffer();
        buffer.scroll_to(line);
        buffer.clear_selection();
        drop(buffer);
        cx.notify();
    }

    /// Scroll to a link and select it.
    pub fn show_link(&mut self, range: Range<(u64, u16)>, cx: &mut Context<Self>) {
        let mut buffer = self.buffer();
        let (view, rows) = (buffer.view(), Line::from(buffer.screen().size().0));
        if range.start.0 < view || range.end.0 >= view + rows {
            buffer.scroll_to(range.start.0.saturating_sub(rows / 2));
        }
        buffer.select(range);
        drop(buffer);
        cx.notify();
    }
}

/// A link of the whole output.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub text: String,
    pub target: Target,
    pub range: Range<(u64, u16)>,
}

#[cfg(feature = "smoke")]
impl Terminal {
    /// What the link under the mouse says, if there is one to see.
    pub fn link_hint(&self, cx: &App) -> Option<Option<String>> {
        let mut buffer = self.buffer();
        Some(self.shown_link(&mut buffer, cx)?.hint)
    }

    pub fn shows_link_hint(&self, cx: &App) -> bool {
        let shown = self.shown_link(&mut self.buffer(), cx);
        shown.is_some_and(|link| link.rested)
    }

    /// Where a text begins in the view.
    pub fn cell_of(&self, text: &str) -> Option<Position> {
        let buffer = self.buffer();
        let screen = buffer.screen();
        let (rows, cols) = screen.size();
        (0..rows).find_map(|row| {
            let at = screen.contents_between(row, 0, row, cols).find(text)?;
            Some((row, at as u16))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(rows: u16, cols: u16, text: &str) -> Buffer {
        let mut buffer = Buffer::new(rows, cols, 100, mpsc::channel().0);
        buffer.process(text.as_bytes());
        buffer
    }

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
        let mut buffer = buffer(3, 6, "🎯中e\u{301} abc");
        let line = Text::read(&mut buffer, 1).unwrap();
        assert_eq!(line.text, "🎯中e\u{301} abc");
        let span = |start, len| line.span(&line.units(start, len)?);
        assert_eq!(span(0, 2), Some((0, 0)..(0, 2)));
        assert_eq!(span(2, 6), Some((0, 2)..(1, 2)));
        assert_eq!(span(1, 1), None);
        assert_eq!(span(3, 1), None);
        assert_eq!(span(0, 9), Some((0, 0)..(1, 3)));
        assert_eq!(span(0, 10), None);
    }

    #[test]
    fn ignore_stale_results_and_changed_output() {
        let mut buffer = buffer(3, 20, "one\r\ntwo");
        let mut links = Links::default();
        assert!(links.query(&mut buffer, (0, 0)));
        assert!(!links.query(&mut buffer, (0, 1)));
        assert!(links.query(&mut buffer, (1, 0)));
        links.accept(1, vec![link(0, 3)]);
        assert!(links.at(&mut buffer, (1, 1)).is_none());
        links.accept(2, vec![link(0, 3)]);
        assert!(links.at(&mut buffer, (1, 1)).is_some());
        assert!(links.at(&mut buffer, (1, 3)).is_none());
        buffer.process(b"\rnew");
        assert!(links.at(&mut buffer, (1, 1)).is_none());
    }

    #[test]
    fn parts_of_a_line_look_different() {
        let mut buffer = buffer(2, 20, "a \x1b[4mb c\x1b[m d");
        let line = Text::read(&mut buffer, 0).unwrap();
        let parts: Vec<_> = line
            .parts
            .iter()
            .map(|part| &line.text[part.clone()])
            .collect();
        assert_eq!(parts, ["a ", "b c"]);
        assert_eq!(Text::read(&mut buffer, 1), None);
    }

    #[test]
    fn programs_hide_addresses_behind_text() {
        let mut buffer = buffer(
            2,
            20,
            "see \x1b]8;id=1;https://a.b/?x;y\x1b\\here\x1b]8;;\x1b\\ now\r\n",
        );
        let found = buffer.anchors(0..2);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].range, (0, 4)..(0, 8));
        assert_eq!(found[0].address, "https://a.b/?x;y");
        // It stays with its line until something else is there.
        buffer.process(b"\r\n\r\n");
        assert_eq!(buffer.anchors(0..1).len(), 1);
        assert_eq!(buffer.anchors(1..9), []);
        buffer.process(b"\x1b]8;;x:y\x07z\x1b]8;;\x07\rb");
        assert_eq!(buffer.anchors(0..9).len(), 1);
    }

    #[test]
    fn a_link_begins_and_ends_with_its_text() {
        let mut buffer = buffer(5, 10, "one\x1b]8;;x:y\x07\r\n\r\ntwo\r\n");
        buffer.process(b"\x1b]8;;\x07three\x1b]8;;x:z\x07\r\n\x1b]8;;\x07");
        let found = buffer.anchors(0..9);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].range.clone(), &*found[0].text),
            ((2, 0)..(2, 10), "two")
        );
    }

    #[test]
    fn the_file_above_numbers_is_looked_for_once() {
        let mut buffer = buffer(20, 20, "a.rs\r\n1:x\r\n2:y\r\n3:z\r\nb.rs\r\n4:x");
        let mut name = Name::default();
        let mut find = |line| {
            let found = name.find(&mut buffer, Above::Heading, line);
            (found.unwrap(), name.lines.clone())
        };
        assert_eq!(find(5), ("b.rs".into(), 4..5));
        assert_eq!(find(3), ("a.rs".into(), 0..3));
        assert_eq!(find(2), ("a.rs".into(), 0..3));
        assert_eq!(find(1), ("a.rs".into(), 0..3));
        assert_eq!(name.find(&mut buffer, Above::Heading, 0), None);
        assert_eq!(name.find(&mut buffer, Above::Diff, 5), None);
    }

    #[test]
    fn a_link_can_begin_above_the_view() {
        assert_eq!(in_view(&((3, 4)..(3, 9)), 2), Some((1, 4)..(1, 9)));
        assert_eq!(in_view(&((1, 4)..(3, 9)), 2), Some((0, 0)..(1, 9)));
        assert_eq!(in_view(&((0, 4)..(1, 9)), 2), None);
    }

    #[test]
    fn a_link_tells_what_a_click_does() {
        let inside = |path: &Path| path == Path::new("in");
        let label = |target| Goal::Target(target).label(inside);
        assert_eq!(
            label(Target::Folder("in".into())),
            "Focus folder in explorer"
        );
        assert_eq!(
            label(Target::Folder("out".into())),
            "Open folder in new window"
        );
        assert_eq!(label(Target::Anchor("x:y".into())), "x:y");
        assert_eq!(Goal::Named(1, None).label(inside), "Follow link");
        assert_eq!(Goal::Named(1, Some("Go".into())).label(inside), "Go");
    }
}
