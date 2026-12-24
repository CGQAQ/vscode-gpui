//! The colors of copied code, for programs that can show them. The text is on
//! the clipboard at once, and its colors follow as soon as they are known.
use super::*;
use crate::workbench::{
    diff::colors::{self, Colored},
    layers::Spans,
};
use gpui::{
    Focusable as _, FontStyle, FontWeight, FutureExt as _, HighlightStyle, Rgba, Task, rgb,
};
use gpui_kit::component::{
    ActiveTheme,
    highlighter::SyntaxHighlighter,
    input::{Rope, RopeExt},
};
use std::fmt::Write as _;

pub(in crate::workbench) const COPY: &str =
    "editor.action.clipboardCopyWithSyntaxHighlightingAction";
/// Longer texts only get colors if the user asks for them.
const LONG: usize = 65536;
/// The editor has no colors above that either.
const LARGEST: usize = 2 * 1024 * 1024;
/// So long can a language server take for its part.
const PATIENCE: Duration = Duration::from_secs(1);

#[cfg(windows)]
const FONTS: &str = "Consolas, 'Courier New', monospace";
#[cfg(target_os = "macos")]
const FONTS: &str = "Menlo, Monaco, 'Courier New', monospace";
#[cfg(not(any(windows, target_os = "macos")))]
const FONTS: &str = "'Droid Sans Mono', 'monospace', monospace";

struct Look {
    ink: u32,
    paper: u32,
    fonts: String,
    weight: f32,
    size: f32,
    height: f32,
    tab: usize,
}

/// The fonts of a page. Names that would need more care count as no choice.
fn fonts(list: &str) -> String {
    if list.trim().is_empty() || list == FONTS || list.contains([':', ';', '\\', '/', '<', '>']) {
        return FONTS.to_owned();
    }
    let mut list = list.replace('"', "'").replace('&', "&amp;");
    if !list.contains([',', '\'']) && list.contains(['+', ' ']) {
        list = format!("'{list}'");
    }
    format!("{list}, {FONTS}")
}

fn css(style: &HighlightStyle, look: &Look) -> String {
    let ink = style.color.map_or(look.ink, |color| {
        u32::from(rgb(look.paper).blend(Rgba::from(color))) >> 8
    });
    let mut out = format!("color: #{ink:06x};");
    if style.font_style == Some(FontStyle::Italic) {
        out.push_str("font-style: italic;");
    }
    if style
        .font_weight
        .is_some_and(|weight| weight >= FontWeight::BOLD)
    {
        out.push_str("font-weight: bold;");
    }
    let lines = [
        (style.underline.is_some(), " underline"),
        (style.strikethrough.is_some(), " line-through"),
    ];
    if lines.iter().any(|(on, _)| *on) {
        let lines = lines.iter().filter(|(on, _)| *on).map(|(_, name)| *name);
        let _ = write!(out, "text-decoration:{};", lines.collect::<String>());
    }
    out
}

/// Writes one line after the other as VS Code does it: tabs become spaces, and
/// Windows programs keep spaces only if they can't break a line there.
struct Pen {
    tab: usize,
    width: usize,
    after_space: bool,
}

impl Pen {
    fn space(&mut self, out: &mut String) {
        let fixed = cfg!(windows) && self.after_space;
        out.push_str(if fixed { "&#160;" } else { " " });
        self.after_space = !fixed;
    }

    fn put(&mut self, letter: char, out: Option<&mut String>) {
        let is_wide =
            matches!(u32::from(letter), 0x2e80..=0xd7af | 0xf900..=0xfaff | 0xff01..=0xff5e);
        let mut spaces = 0;
        if letter == '\t' {
            spaces = self.tab - self.width % self.tab;
            self.width += spaces;
        } else {
            self.width += if is_wide { 2 } else { letter.len_utf16() };
        }
        let Some(out) = out else { return };
        match letter {
            '\t' => return (0..spaces).for_each(|_| self.space(out)),
            ' ' => return self.space(out),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\0' => out.push_str("&#00;"),
            '\u{feff}' | '\u{2028}' | '\u{2029}' | '\u{85}' => out.push('\u{fffd}'),
            // It would end the line.
            '\r' => out.push_str("&#8203;"),
            letter => out.push(letter),
        }
        self.after_space = false;
    }
}

/// Every byte of a line with its style, also where the theme has none.
fn pieces(styles: Vec<Colored>, length: usize) -> Vec<Colored> {
    let mut all = Vec::new();
    let mut at = 0;
    for (range, style) in styles {
        if at < range.start {
            all.push((at..range.start, HighlightStyle::default()));
        }
        at = range.end;
        all.push((range, style));
    }
    if at < length {
        all.push((at..length, HighlightStyle::default()));
    }
    all
}

fn page(
    text: &Rope,
    range: &Range<usize>,
    look: &Look,
    styles: impl Fn(&Range<usize>) -> Vec<Colored>,
) -> String {
    let weight = match look.weight {
        400. => "normal".to_owned(),
        weight => weight.to_string(),
    };
    let mut out = format!(
        "<div style=\"color: #{:06x};background-color: #{:06x};font-family: {};font-weight: {weight};font-size: {}px;line-height: {}px;white-space: pre;\">",
        look.ink, look.paper, look.fonts, look.size, look.height
    );
    let row = |at| text.offset_to_position(at).line as usize;
    for row in row(range.start)..=row(range.end) {
        let Some(line) = colors::line_range(text, row) else {
            break;
        };
        if line.is_empty() {
            out.push_str("<br>");
            continue;
        }
        let words = text.slice(line.clone()).to_string();
        let inside = |at: usize| at.clamp(line.start, line.end) - line.start;
        let part = inside(range.start)..inside(range.end);
        let mut pen = Pen {
            tab: look.tab.max(1),
            width: 0,
            after_space: true,
        };
        out.push_str("<div>");
        for (piece, style) in pieces(styles(&line), words.len()) {
            if piece.start >= part.end {
                break;
            }
            let mut own = String::new();
            for (at, letter) in words[piece.clone()].char_indices() {
                let at = piece.start + at;
                if at < part.end {
                    pen.put(letter, (at >= part.start).then_some(&mut own));
                }
            }
            if piece.end > part.start {
                let _ = write!(out, "<span style=\"{}\">{own}</span>", css(&style, look));
            }
        }
        out.push_str("</div>");
    }
    out + "</div>"
}

/// The one selection, or the line of the cursor without its end.
fn part(text: &Rope, ranges: &Ranges, lines: bool) -> Option<Range<usize>> {
    let [(range, _)] = ranges.as_slice() else {
        return None;
    };
    if !range.is_empty() {
        return Some(range.clone());
    }
    let row = text.offset_to_position(range.start).line as usize;
    lines.then(|| colors::line_range(text, row)).flatten()
}

/// A text that somebody copied from.
pub(in crate::workbench) struct Source<'a> {
    pub text: Rope,
    pub path: Option<&'a Path>,
    pub language: &'a str,
    pub tab: usize,
}

impl Workbench {
    /// Copy from the editor in front with colors, whatever the settings say.
    pub(in crate::workbench) fn copy_with_colors(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.colors_copy.set(true);
        let own = self.tabs.get(self.active).and_then(Tab::editor);
        let editor = self.defaults_in_front(self.active).or(own);
        if let Some(editor) = editor.cloned() {
            self.copy_editor(&editor, false, w, cx);
        } else if !self.read_comparison("editor.action.clipboardCopyAction", &Value::Null, w, cx) {
            let mut cells = self.tabs.get(self.active).into_iter().flat_map(Tab::texts);
            let cell = cells.find(|doc| doc.editor.focus_handle(cx).is_focused(w));
            if let Some(focus) = cell.map(|doc| doc.editor.focus_handle(cx)) {
                let owner = cx.weak_entity();
                return w.defer(cx, move |w, cx| {
                    focus.dispatch_action(&Copy, w, cx);
                    let _ = owner.update(cx, |app, _| app.colors_copy.set(false));
                });
            }
        }
        self.colors_copy.set(false);
    }

    /// Give what was just copied in an editor its colors too.
    pub(in crate::workbench) fn color_copied(
        &mut self,
        editor: &Entity<EditorState>,
        ranges: &Ranges,
        cx: &mut App,
    ) {
        let peeked = self.peek.as_ref().and_then(|peek| peek.preview.as_ref());
        let peeked = peeked.filter(|preview| preview.editor == *editor);
        let own = self.tabs.iter().find(|tab| tab.editor() == Some(editor));
        let (path, language, tab) = match (self.text_behind(editor.entity_id()), own) {
            (Some(doc), _) => (doc.path.clone(), doc.language(), doc.indent.tab_size),
            (None, Some(Tab::Virtual(doc))) => (None, doc.language.as_str(), 4),
            _ => match peeked {
                Some(preview) => (Some(preview.path.clone()), preview.language.as_str(), 4),
                None => return,
            },
        };
        let language = language.to_owned();
        let spans = Spans::ask_apart(self, editor, cx);
        let source = Source {
            text: editor.read(cx).text().clone(),
            path: path.as_deref(),
            language: &language,
            tab,
        };
        self.color_copy(source, ranges, spans, cx);
    }

    /// The colors of a text that is on the clipboard now.
    pub(in crate::workbench) fn color_copy(
        &self,
        source: Source,
        ranges: &Ranges,
        spans: Option<Task<Option<Spans>>>,
        cx: &mut App,
    ) {
        let forced = self.colors_copy.get();
        let Source {
            text,
            path,
            language,
            tab,
        } = source;
        let get = |key| self.settings.at(path, key, language);
        let wanted = forced || get("editor.copyWithSyntaxHighlighting") != false;
        let lines = get("editor.emptySelectionClipboard") != false;
        let Some(since) = html::stamp(cx).filter(|_| wanted && language != "plaintext") else {
            return;
        };
        let Some(range) = part(&text, ranges, lines) else {
            return;
        };
        if !forced
            && text
                .slice(range.clone())
                .chars()
                .map(char::len_utf16)
                .sum::<usize>()
                >= LONG
        {
            return;
        }
        let palette = theme::palette(cx);
        let metrics = self.metrics(path, language);
        let look = Look {
            ink: palette.editor_text,
            paper: palette.editor,
            fonts: fonts(get("editor.fontFamily").as_str().unwrap_or("")),
            weight: self.settings.editor_font(path, language, cx).weight.0,
            size: metrics.font,
            height: metrics.height,
            tab,
        };
        let theme = cx.theme().highlight_theme.clone();
        let name = document::highlighter(language).to_owned();
        let executor = cx.background_executor().clone();
        let work = executor.clone().spawn(async move {
            let spans = match spans {
                Some(spans) => spans.with_timeout(PATIENCE, &executor).await.ok().flatten(),
                None => None,
            }
            .unwrap_or_default();
            let mut grammar = (text.len() <= LARGEST).then(|| SyntaxHighlighter::new(&name));
            if let Some(grammar) = &mut grammar {
                grammar.update(None, &text, None);
            }
            page(&text, &range, &look, |line| {
                let own = grammar
                    .as_ref()
                    .map(|grammar| grammar.styles(line, &*theme));
                let more = spans.styles(line, &theme).collect();
                colors::merge(&[
                    colors::within(own.unwrap_or_default(), line),
                    colors::within(more, line),
                ])
            })
        });
        cx.spawn(async move |cx| html::add(work.await, since, cx).await)
            .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{UnderlineStyle, red};

    const LOOK: Look = Look {
        ink: 0xd4d4d4,
        paper: 0x1e1e1e,
        fonts: String::new(),
        weight: 400.,
        size: 14.,
        height: 21.,
        tab: 4,
    };

    fn plain(text: &str, range: Range<usize>) -> String {
        let page = page(&Rope::from(text), &range, &LOOK, |_| vec![]);
        let (_, rest) = page.split_once("pre;\">").unwrap();
        let rest = rest.strip_suffix("</div>").unwrap();
        rest.replace("<span style=\"color: #d4d4d4;\">", "[")
            .replace("</span>", "]")
            .replace("&#160;", "_")
    }

    #[test]
    fn lines_keep_their_width_and_their_letters() {
        let all = |text: &str| plain(text, 0..text.len());
        assert_eq!(
            all("a<b>&c\n\nd"),
            "<div>[a&lt;b&gt;&amp;c]</div><br><div>[d]</div>"
        );
        let (tab, tail) = match cfg!(windows) {
            true => ("_ _ ", " _ "),
            false => ("    ", "   "),
        };
        assert_eq!(all("\tx"), format!("<div>[{tab}x]</div>"));
        // The letters before the selection count for the width of a tab.
        assert_eq!(
            plain("a\tx", 1..3),
            format!(
                "<div>[{}x]</div>",
                if cfg!(windows) { "_ _" } else { "   " }
            )
        );
        assert_eq!(all("x   y"), format!("<div>[x{tail}y]</div>"));
    }

    #[test]
    fn only_what_was_selected_is_there() {
        assert_eq!(
            plain("one two\nthree", 4..10),
            "<div>[two]</div><div>[th]</div>"
        );
        // The selection ends before the first letter of the next line.
        assert_eq!(plain("one\ntwo", 0..4), "<div>[one]</div><div></div>");
        let text = Rope::from("one\r\ntwo");
        let caret = vec![(6..6, false)];
        assert_eq!(part(&text, &caret, true), Some(5..8));
        assert_eq!(part(&text, &caret, false), None);
        assert_eq!(part(&text, &vec![(0..1, false), (5..6, false)], true), None);
    }

    #[test]
    fn each_piece_has_its_style() {
        let strong = HighlightStyle {
            color: Some(red()),
            font_weight: Some(FontWeight::BOLD),
            font_style: Some(FontStyle::Italic),
            underline: Some(UnderlineStyle::default()),
            ..Default::default()
        };
        let page = page(&Rope::from("let a"), &(1..5), &LOOK, |_| {
            vec![(0..3, strong)]
        });
        assert!(page.contains("font-weight: normal;font-size: 14px;line-height: 21px;"));
        assert!(page.ends_with(
            "<div><span style=\"color: #ff0000;font-style: italic;font-weight: bold;text-decoration: underline;\">et</span><span style=\"color: #d4d4d4;\"> a</span></div></div>"
        ));
    }

    #[test]
    fn fonts_stay_inside_their_quotes() {
        assert_eq!(fonts(""), FONTS);
        assert_eq!(fonts("a\"; color: red"), FONTS);
        assert_eq!(fonts("Fira Code"), format!("'Fira Code', {FONTS}"));
        assert_eq!(
            fonts("\"Fira Code\", Mono"),
            format!("'Fira Code', Mono, {FONTS}")
        );
    }
}
