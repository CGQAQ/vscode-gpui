//! The names of parts of a file, for its minimap: regions that can fold and
//! comments with a mark. The rules are those of `findSectionHeaders.ts` in
//! Code - OSS.
use super::*;
use crate::pattern::{Found, Pattern};
use brackets::text_kinds::{self, Inside};
use gpui::{Font, FontWeight, TextAlign, TextRun};

/// A mark is looked for in so many lines at a time.
const LINES: usize = 100;
/// The next lines start with the last ones of these. A header can have more
/// than one line.
const SHARED: usize = 5;
/// Typing goes on before the text is read again.
const WAIT: Duration = Duration::from_millis(250);

pub(super) const REGIONS: &str = "editor.minimap.showRegionSectionHeaders";
pub(super) const MARKS: &str = "editor.minimap.showMarkSectionHeaders";
pub(in crate::workbench) const MARK: &str = "editor.minimap.markSectionHeaderRegex";
pub(in crate::workbench) const USUAL_MARK: &str = r"\bMARK:\s*(?<separator>-?)\s*(?<label>.*)$";
pub(super) const SIZE: &str = "editor.minimap.sectionHeaderFontSize";
pub(super) const SPACING: &str = "editor.minimap.sectionHeaderLetterSpacing";

/// What a language and the settings call a header.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub region: Option<(String, String)>,
    pub mark: Option<String>,
    pub language: String,
    pub comments: Option<host::CommentSyntax>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub at: usize,
    pub text: String,
    /// It starts with a line across the map.
    pub has_line: bool,
}

impl Header {
    fn new(at: usize, text: &str, has_line: bool) -> Option<Self> {
        (has_line || !text.is_empty()).then(|| Self {
            at,
            text: text.to_owned(),
            has_line,
        })
    }
}

impl Rules {
    fn find(&self, text: &str) -> Vec<Header> {
        let mut headers = vec![];
        if self.region.is_none() && self.comments.is_none() {
            return headers;
        }
        if let Some((source, flags)) = &self.region
            && let Some(pattern) = Pattern::new(source, flags)
        {
            headers.extend(regions(text, &pattern));
        }
        if let Some(source) = &self.mark
            && let Some(pattern) =
                Pattern::new(source, if spans_lines(source) { "ms" } else { "m" })
        {
            let marks = self.marks(text, &pattern);
            let places: Vec<_> = marks.iter().map(|(at, _)| *at).collect();
            let kinds = match places.is_empty() {
                true => None,
                false => text_kinds::inside(&self.language, text, &places, self.comments.as_ref()),
            };
            let kinds = kinds.unwrap_or_default();
            let marks = marks.into_iter().zip(kinds);
            let marks = marks.filter(|(_, kind)| *kind == Inside::Comment);
            headers.extend(marks.map(|((_, header), _)| header));
        }
        headers.sort_by_key(|header| header.at);
        headers
    }

    /// Marks anywhere in a text, with the places where they start.
    fn marks(&self, text: &str, pattern: &Pattern) -> Vec<(usize, Header)> {
        let mut marks: Vec<(usize, Header)> = vec![];
        let ends = text.match_indices('\n').map(|(at, _)| at + 1);
        let starts: Vec<_> = std::iter::once(0).chain(ends).collect();
        let is_usual = self.mark.as_deref() == Some(USUAL_MARK);
        let mut next = 0;
        for first in (0..starts.len()).step_by(LINES - SHARED) {
            let from = starts[first];
            let end = starts.get(first + LINES).map_or(text.len(), |at| at - 1);
            let part = &text[from..end];
            if is_usual && !part.contains("MARK:") {
                continue;
            }
            for found in pattern.search(part, &["separator", "label"]) {
                // Two parts can have the same lines.
                if from + found.range.start < next {
                    continue;
                }
                let Some(header) = self.mark(part, &found) else {
                    continue;
                };
                let at = from + found.range.start;
                let last = from + found.range.end;
                next = text[last..]
                    .find('\n')
                    .map_or(text.len() + 1, |n| last + n + 1);
                marks.push((
                    at,
                    Header {
                        at: from + header.at,
                        ..header
                    },
                ));
            }
        }
        marks
    }

    fn mark(&self, text: &str, found: &Found) -> Option<Header> {
        let [separator, label] = [&found.groups[0], &found.groups[1]];
        let part = |group: &Option<Range<usize>>| group.clone().map_or("", |group| &text[group]);
        let (mut line, mut name) = (part(separator).to_owned(), part(label));
        let block = self
            .comments
            .as_ref()
            .and_then(|syntax| syntax.block.as_ref());
        if let Some([open, close]) = block {
            let groups = [separator, label].into_iter().flatten();
            let first = groups.map(|group| group.start).min();
            let first = first.unwrap_or(found.range.end);
            let start = text[..first].rfind('\n').map_or(0, |at| at + 1);
            if is_open(&text[start..first], open, close) {
                let touch = separator
                    .as_ref()
                    .zip(label.as_ref())
                    .is_some_and(|(a, b)| a.end == b.start);
                (name, line) = without_end(name, line, close, touch);
            }
        }
        Header::new(found.range.start, name, !line.is_empty())
    }
}

/// Whether a pattern can match a line break.
fn spans_lines(source: &str) -> bool {
    let mut chars = source.chars();
    while let Some(c) = chars.next() {
        if c == '\n' || c == '\\' && matches!(chars.next(), Some('n' | 'r' | 'W')) {
            return true;
        }
    }
    false
}

fn regions(text: &str, pattern: &Pattern) -> Vec<Header> {
    let mut start = 0;
    let headers = text.split('\n').filter_map(|line| {
        let from = start;
        start += line.len() + 1;
        let found = pattern.search(line, &["label"]).next()?;
        let label = found.groups[0].clone();
        let label = &line[label.unwrap_or(found.range.end..line.len())];
        let label = label.trim();
        Header::new(from, label.trim_matches('-'), label.starts_with('-'))
    });
    headers.collect()
}

/// Whether a comment is still open after the start of a line.
fn is_open(text: &str, open: &str, close: &str) -> bool {
    let (mut rest, mut is_open) = (text, false);
    while let Some((_, after)) = rest.split_once(if is_open { close } else { open }) {
        is_open = !is_open;
        rest = after;
    }
    is_open
}

/// The end of a comment does not belong to the name in it.
fn without_end<'a>(name: &'a str, line: String, close: &str, touch: bool) -> (&'a str, String) {
    let trimmed = name.trim_end();
    if let Some(name) = trimmed.strip_suffix(close) {
        return (name.trim_end(), line);
    }
    // An empty name leaves the first `-` of `-->` to the line.
    let all = format!("{line}{trimmed}");
    if touch
        && trimmed.len() < close.len()
        && let Some(rest) = all.strip_suffix(close)
    {
        return ("", rest.trim().to_owned());
    }
    (name, line)
}

/// How the headers look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub size: f32,
    pub spacing: f32,
}

#[cfg(feature = "smoke")]
thread_local! {
    static SHOWN: std::cell::RefCell<BTreeMap<EntityId, Vec<Header>>> = Default::default();
}

/// The headers of an editor, for checks.
#[cfg(feature = "smoke")]
pub fn shown(editor: EntityId) -> Vec<Header> {
    SHOWN.with_borrow(|shown| shown.get(&editor).cloned().unwrap_or_default())
}

/// The headers of one editor.
#[derive(Default)]
pub struct Cache {
    source: Option<(u64, usize, Rules)>,
    headers: Vec<Header>,
    reading: Option<Task<()>>,
}

impl Cache {
    /// Follow a document that has another text or other rules.
    pub fn follow(
        &mut self,
        editor: &Entity<EditorState>,
        version: u64,
        rules: Option<Rules>,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "smoke")]
        SHOWN.with_borrow_mut(|shown| shown.insert(editor.entity_id(), self.headers.clone()));
        let Some(rules) = rules else {
            *self = Self::default();
            return;
        };
        let text = editor.read(cx).text();
        let source = (version, text.len(), rules);
        if self.source.as_ref() == Some(&source) {
            return;
        }
        let is_first = self.source.is_none();
        let (text, rules) = (text.clone(), source.2.clone());
        self.source = Some(source);
        self.reading = Some(cx.spawn(async move |this, cx| {
            if !is_first {
                cx.background_executor().timer(WAIT).await;
            }
            let work = cx.background_spawn(async move { rules.find(&text.to_string()) });
            let headers = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.headers != headers {
                    this.headers = headers;
                    cx.notify();
                }
            });
        }));
    }

    /// The headers in a part of the map with this height, and how far below
    /// its top they are.
    pub fn places(&self, look: Look, height: f32, y: impl Fn(usize) -> f32) -> Vec<(f32, Header)> {
        // Names of lines that are close to each other go below one another.
        let mut free = f32::MIN;
        let mut places = vec![];
        for header in &self.headers {
            let mut top = y(header.at);
            if !header.text.is_empty() {
                top = top.max(free);
                free = top + look.size * 1.5;
            }
            if top > height {
                break;
            }
            if top + look.size * 1.5 >= 0. {
                places.push((top, header.clone()));
            }
        }
        places
    }
}

impl Look {
    pub fn paint(
        self,
        places: Vec<(f32, Header)>,
        bounds: Bounds<Pixels>,
        [ink, background]: [u32; 2],
        window: &mut Window,
        cx: &mut App,
    ) {
        let font = Font {
            weight: FontWeight::MEDIUM,
            ..window.text_style().font()
        };
        let label = Label {
            font,
            look: self,
            ink,
            room: f32::from(bounds.size.width) - EDGE,
        };
        let height = self.size * 1.5;
        for (top, header) in places {
            let origin = bounds.origin + point(px(0.), px(top));
            if !header.text.is_empty() {
                let area = Bounds::new(origin, size(bounds.size.width, px(height)));
                window.paint_quad(fill(area, rgba(background << 8 | 0xb3)));
                label.paint(&header.text, origin, height, window, cx);
            }
            if header.has_line {
                let line = Bounds::new(
                    origin + point(px(0.), px(2.)),
                    size(bounds.size.width, px(1.)),
                );
                window.paint_quad(fill(line, rgba(ink << 8 | 0x66)));
            }
        }
    }
}

impl Workbench {
    /// What the map of a file calls a header, if anything.
    pub(in crate::workbench) fn header_rules(
        &self,
        path: Option<&Path>,
        language: &str,
    ) -> Option<Rules> {
        let get = |key| self.settings.at(path, key, language);
        let mark = || get(MARK).as_str().unwrap_or(USUAL_MARK).to_owned();
        let rules = Rules {
            region: (get(REGIONS) != false)
                .then(|| self.language_rules.region(language))
                .flatten(),
            mark: (get(MARKS) != false).then(mark),
            language: language.to_owned(),
            comments: self.comments_of(language).cloned(),
        };
        let has_marks = rules.mark.is_some() && rules.comments.is_some();
        (rules.region.is_some() || has_marks).then_some(rules)
    }
}

struct Label {
    font: Font,
    look: Look,
    ink: u32,
    room: f32,
}

impl Label {
    fn paint(
        &self,
        text: &str,
        origin: gpui::Point<Pixels>,
        height: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        let system = window.text_system().clone();
        let font = system.resolve_font(&self.font);
        let width =
            |c| f32::from(system.layout_width(font, px(self.look.size), c)) + self.look.spacing;
        let mut x = EDGE;
        for c in fitted(text, self.room, width).chars() {
            let run = TextRun {
                len: c.len_utf8(),
                font: self.font.clone(),
                color: rgb(self.ink).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let size = px(self.look.size);
            let letter = system.shape_line(c.to_string().into(), size, &[run], None);
            let at = origin + point(px(x), px(0.));
            let _ = letter.paint(at, px(height), TextAlign::Left, None, window, cx);
            x += width(c);
        }
    }
}

/// A name without its middle, if it is too long.
fn fitted(text: &str, room: f32, width: impl Fn(char) -> f32) -> String {
    let letters: Vec<_> = text.chars().map(|c| (c, width(c))).collect();
    if letters.iter().map(|(_, width)| width).sum::<f32>() <= room {
        return text.to_owned();
    }
    let mut free = room - width('…');
    let (mut start, mut end) = (0, letters.len());
    // Letters from both sides in turn, as many as there is room for.
    while start < end {
        let is_start = start <= letters.len() - end;
        free -= letters[if is_start { start } else { end - 1 }].1;
        if free < 0. {
            break;
        }
        if is_start {
            start += 1;
        } else {
            end -= 1;
        }
    }
    let letters = |range: Range<usize>| -> String {
        letters[range].iter().map(|(letter, _)| letter).collect()
    };
    format!(
        "{}…{}",
        letters(0..start).trim_end(),
        letters(end..text.chars().count())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(language: &str, region: &str, block: Option<[&str; 2]>) -> Rules {
        Rules {
            region: Some((region.into(), String::new())),
            mark: Some(USUAL_MARK.into()),
            language: language.into(),
            comments: Some(host::CommentSyntax {
                line: Some("//".into()),
                block: block.map(|block| block.map(str::to_owned)),
                no_indent: false,
            }),
        }
    }

    fn found(rules: &Rules, text: &str) -> Vec<(usize, String, bool)> {
        let headers = rules.find(text).into_iter();
        let line = |at: usize| text[..at].matches('\n').count();
        let headers = headers.map(|header| (line(header.at), header.text, header.has_line));
        headers.collect()
    }

    #[test]
    fn headers_are_those_of_vs_code() {
        use crate::workbench::conform;
        type Named = (usize, String, bool, bool);
        type Row = (
            String,
            Option<String>,
            String,
            Option<[String; 2]>,
            Vec<Named>,
        );
        conform::same(conform::examples::<Row>("headers").into_iter().map(|row| {
            let (text, region, mark, block, expected) = row;
            let rules = Rules {
                region: region.clone().map(|source| (source, String::new())),
                mark: Some(mark.clone()),
                language: String::new(),
                comments: Some(host::CommentSyntax {
                    line: None,
                    block: block.clone(),
                    no_indent: false,
                }),
            };
            let line = |at: usize| text[..at].matches('\n').count();
            let region_rule = region
                .as_deref()
                .and_then(|source| Pattern::new(source, ""));
            let mut own: Vec<Named> = region_rule.map_or_else(Vec::new, |pattern| {
                let all = regions(&text, &pattern).into_iter();
                all.map(|header| (line(header.at), header.text, header.has_line, false))
                    .collect()
            });
            let flags = if spans_lines(&mark) { "ms" } else { "m" };
            let marks = Pattern::new(&mark, flags).map(|pattern| rules.marks(&text, &pattern));
            let marks = marks.into_iter().flatten().map(|(_, header)| header);
            own.extend(marks.map(|header| (line(header.at), header.text, header.has_line, true)));
            (
                format!("{text}\n{region:?} {mark} {block:?}"),
                own,
                expected,
            )
        }));
    }

    #[test]
    fn regions_and_marks_have_names() {
        let script = rules("rust", r"^\s*//\s*#?region\b", Some(["/*", "*/"]));
        let text = "// #region One two \nfn a() {}\n//region --- Three\n// region\n// MARK: - Four\nlet a = \"MARK: no\";\n/* MARK: Five */\n// MARK:\nfn b() {}";
        let expected = [
            (0, "One two", false),
            (2, " Three", true),
            (4, "Four", true),
            (6, "Five", false),
            (7, "fn b() {}", false),
        ];
        assert_eq!(
            found(&script, text),
            expected.map(|(line, name, has_line)| (line, name.to_owned(), has_line))
        );
        let only = Rules {
            mark: None,
            ..script
        };
        assert_eq!(found(&only, text).len(), 2);
    }

    #[test]
    fn comments_end_before_the_name_does() {
        let page = rules(
            "html",
            r"^\s*<!--\s*#region\b\s*(?<label>.*?)\s*-->",
            Some(["<!--", "-->"]),
        );
        let text = "<!-- #region Top -->\n<!-- MARK: Middle -->\n<!-- MARK: -->\n<!-- MARK: - -->";
        let names = found(&page, text);
        let names: Vec<_> = names
            .iter()
            .map(|(_, name, line)| (&**name, *line))
            .collect();
        assert_eq!(names, [("Top", false), ("Middle", false), ("", true)]);
        assert!(is_open("a /* b", "/*", "*/") && !is_open("/* a */ b", "/*", "*/"));
        assert!(!is_open("// ", "/*", "*/"));
    }

    #[test]
    fn long_files_name_each_mark_once() {
        let script = rules("rust", "^x$", None);
        let line = |n: usize| {
            if n.is_multiple_of(97) {
                format!("// MARK: {n}\n")
            } else {
                "a();\n".into()
            }
        };
        let text: String = (0..1000).map(line).collect();
        let names: Vec<_> = found(&script, &text)
            .into_iter()
            .map(|(at, ..)| at)
            .collect();
        let expected: Vec<_> = (0..1000).step_by(97).collect();
        assert_eq!(names, expected);
        assert!(spans_lines(r"a\nb") && spans_lines(r"\W") && !spans_lines(r"\\n \s"));
    }

    #[test]
    fn long_names_lose_their_middle() {
        let fit = |text, room| fitted(text, room, |_| 10.);
        assert_eq!(fit("abc", 30.), "abc");
        assert_eq!(fit("abcdefghij", 70.), "abc…hij");
        assert_eq!(fit("ab cdefghij", 70.), "ab…hij");
        assert_eq!(fit("abcdef", 10.), "…");
        assert_eq!(fit("abcdef", 0.), "…");
    }
}
