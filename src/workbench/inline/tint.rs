//! The colors of a suggested text, as it would have them in its file. The
//! editor finds them itself, and the host adds those of an extension's grammar.
use super::*;
use crate::workbench::{
    diff::colors::{Colored, Colors},
    fonts,
    layers::Spans,
};
use gpui::Font;
use gpui_kit::component::{ActiveTheme, input::Rope};

const SETTING: &str = "editor.inlineSuggest.syntaxHighlightingEnabled";
const FONT: &str = "editor.inlineSuggest.fontFamily";

/// The fonts of a setting, or none if the text looks like the one around it.
fn own_font(setting: &Value) -> Option<&str> {
    let list = setting.as_str()?.trim();
    (!matches!(list, "" | "default")).then_some(list)
}

#[derive(Default)]
pub(in crate::workbench) struct Tint {
    /// The session and the number of its suggestion.
    of: Option<(u64, usize)>,
    text: Rope,
    first: usize,
    colors: RefCell<Colors>,
    /// All of it is grey.
    is_plain: bool,
    /// Instead of that of the text around it.
    font: Option<Font>,
}

impl Tint {
    pub fn is_plain(&self) -> bool {
        self.is_plain
    }

    pub fn font(&self) -> Option<&Font> {
        self.font.as_ref()
    }

    /// The styles of a line of the suggestion.
    pub fn line(&self, ix: usize, cx: &App) -> Rc<[Colored]> {
        self.row(self.first + ix, cx)
    }

    /// The styles of a line of the whole text.
    pub fn row(&self, row: usize, cx: &App) -> Rc<[Colored]> {
        if self.of.is_none() || self.is_plain || row >= self.text.lines_len() {
            return Rc::from([]);
        }
        let range = self.text.line_start_offset(row)..self.text.line_end_offset(row);
        let mut colors = self.colors.borrow_mut();
        colors.line(row, range, &cx.theme().highlight_theme)
    }

    fn is_of(&self, r: &Request) -> bool {
        self.of == Some((r.id, r.index))
    }
}

impl Inline {
    /// The lines that grey text in this editor makes, if it has colors or a
    /// font of its own.
    pub(in crate::workbench) fn tinted_lines(
        &self,
        editor: &Entity<EditorState>,
    ) -> Option<Vec<String>> {
        let r = (self.current.as_ref()).filter(|r| r.editor == *editor && r.accepting.is_none())?;
        let last = r.items.get(r.index)?.text.split('\n').count() - 1;
        let text = &self.tint.text;
        self.tint.is_of(r).then(|| {
            let lines = self.tint.first..=self.tint.first + last;
            lines
                .map(|row| {
                    text.slice(text.line_start_offset(row)..text.line_end_offset(row))
                        .to_string()
                })
                .collect()
        })
    }

    pub(in crate::workbench) fn is_tinted(&self) -> bool {
        self.current.as_ref().is_some_and(|r| self.tint.is_of(r))
    }
}

impl Workbench {
    /// The colors of the grey text that is chosen.
    pub(super) fn tint_current(&mut self, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(Tab::open_text);
        let Some((r, doc)) = self.inline.current.as_ref().zip(doc) else {
            return;
        };
        let Some(item) = r.items.get(r.index).filter(|_| r.editor == doc.editor) else {
            return;
        };
        let mut text = r.editor.read(cx).text().clone();
        let first = text.offset_to_point(r.offset).row;
        text.replace(r.offset..r.offset, &item.text);
        let of = (r.id, r.index);
        let (path, language) = (doc.path.clone(), doc.language().to_owned());
        let font = own_font(self.settings.at(path.as_deref(), FONT, &language));
        let font = font.map(|list| fonts::find(list, cx));
        self.tint_inline(of, text, first, (path.as_deref(), &language), font, cx);
    }

    /// Find the colors for a whole text with a suggestion in it.
    pub(super) fn tint_inline(
        &mut self,
        of: (u64, usize),
        text: Rope,
        first: usize,
        (path, language): (Option<&Path>, &str),
        font: Option<Font>,
        cx: &mut Context<Self>,
    ) {
        self.inline.tint = Default::default();
        let is_plain = self.settings.at(path, SETTING, language) == false;
        if is_plain && font.is_none() {
            return;
        }
        let mut colors = Colors::default();
        let rest = (!is_plain).then(|| colors.parse(language, &text)).flatten();
        let (of, colors) = (Some(of), RefCell::new(colors));
        self.inline.tint = Rc::new(Tint {
            of,
            text,
            first,
            colors,
            is_plain,
            font,
        });
        let Some(rest) = rest else {
            return;
        };
        let work = cx.background_spawn(async move { rest.run() });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |app, cx| {
                if app.inline.tint.of == of {
                    app.inline.tint.colors.borrow_mut().parsed(done);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The grammar of an extension has read the text too.
    pub(in crate::workbench) fn inline_colors(
        &mut self,
        of: (u64, usize),
        lines: &[Vec<(usize, String)>],
        cx: &mut Context<Self>,
    ) {
        let tint = &self.inline.tint;
        if tint.of == Some(of) {
            let spans = Spans::of_lines(&tint.text, tint.first, lines);
            tint.colors.borrow_mut().set_spans(spans);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_of_its_own_has_a_name() {
        for same in [
            json!("default"),
            json!(" "),
            json!(""),
            json!(4),
            Value::Null,
        ] {
            assert_eq!(own_font(&same), None);
        }
        assert_eq!(
            own_font(&json!(" 'Fira Code', serif")),
            Some("'Fira Code', serif")
        );
    }
}
