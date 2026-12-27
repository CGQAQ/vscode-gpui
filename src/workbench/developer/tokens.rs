//! Developer: Inspect Editor Tokens and Scopes. A card at the cursor says why
//! the text there has its color.
use super::*;
use gpui::{FontStyle, FontWeight, HighlightStyle, ScrollHandle, Task};
use gpui_kit::component::{ActiveTheme, input::RopeExt};
use host::TokenInfo;
use syntax_tokens::Found;

/// What the card is about. It starts again when any of it changes.
#[derive(Clone, PartialEq)]
struct Subject {
    editor: gpui::EntityId,
    at: usize,
    language: String,
    theme: String,
    version: u64,
    length: usize,
}

pub struct Inspector {
    subject: Subject,
    pub editor: Entity<EditorState>,
    pub at: usize,
    session: u64,
    line: String,
    parsed: Option<Found>,
    info: Option<TokenInfo>,
    /// What still has to answer: the parser and the extension host.
    waits: [bool; 2],
    pub scroll: ScrollHandle,
    _work: Task<()>,
}

/// The parts of the card, and the names and values in each.
pub type Sections = Vec<Vec<(String, String)>>;

struct Facts<'a> {
    language: &'a str,
    line: &'a str,
    parsed: Option<&'a Found>,
    info: Option<&'a TokenInfo>,
    /// The visible color as RGBA, and that of the editor as RGB.
    foreground: u32,
    background: u32,
    style: HighlightStyle,
}

/// Text of a token with visible tabs and spaces.
fn shown(text: &str) -> String {
    let mut chars: Vec<_> = text.chars().collect();
    if chars.len() > 40 {
        let end = chars.split_off(chars.len() - 20);
        chars.truncate(20);
        chars.push('…');
        chars.extend(end);
    }
    let visible = chars.into_iter().map(|c| match c {
        '\t' => '→',
        ' ' => '·',
        c => c,
    });
    visible.collect()
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The text between two UTF-16 columns.
fn columns(line: &str, start: usize, end: usize) -> &str {
    let byte = |column: usize| {
        let mut seen = 0;
        (line.char_indices())
            .find(|(_, c)| {
                let here = seen >= column;
                seen += c.len_utf16();
                here
            })
            .map_or(line.len(), |(at, _)| at)
    };
    &line[byte(start)..byte(end).max(byte(start))]
}

fn hex(rgba: u32) -> String {
    match rgba & 255 {
        255 => format!("#{:06x}", rgba >> 8),
        _ => format!("#{rgba:08x}"),
    }
}

/// The contrast of two colors by the rules for accessible pages.
fn contrast(a: u32, b: u32) -> f64 {
    let light = |color: u32| {
        let part = |shift: u32| {
            let value = f64::from(color >> shift & 255) / 255.;
            match value <= 0.03928 {
                true => value / 12.92,
                false => ((value + 0.055) / 1.055).powf(2.4),
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Facts<'_> {
    /// The token in the title, as the most exact of the sources sees it.
    fn token(&self) -> Option<&str> {
        let info = self.info;
        let semantic = info.and_then(|info| info.semantic.as_ref());
        let grammar = info.and_then(|info| info.grammar.as_ref());
        (semantic.map(|token| columns(self.line, token.start, token.end)))
            .or_else(|| {
                let parsed = self.parsed.filter(|parsed| !parsed.range.is_empty())?;
                self.line.get(parsed.range.clone())
            })
            .or_else(|| grammar.map(|token| columns(self.line, token.start, token.end)))
    }

    fn sections(&self) -> Sections {
        let row = |name: &str, value: String| (name.to_owned(), value);
        let grammar = self.info.and_then(|info| info.grammar.as_ref());
        let semantic = self.info.and_then(|info| info.semantic.as_ref());
        if self.parsed.is_none() && grammar.is_none() && semantic.is_none() {
            return vec![];
        }
        let kind = match self.parsed {
            Some(parsed) if !parsed.name.is_empty() => parsed.kind,
            _ => grammar.map_or(0, |token| token.kind),
        };
        let kind = ["Other", "Comment", "String", "RegEx"][usize::from(kind).min(3)];
        let mut first = vec![
            row("language", self.language.into()),
            row("standard token type", kind.into()),
            row("foreground", hex(self.foreground)),
            row("background", hex(self.background << 8 | 255)),
            row(
                "contrast ratio",
                format!(
                    "{:.2}",
                    contrast(
                        theme::over(self.foreground, self.background),
                        self.background
                    )
                ),
            ),
        ];
        let style = &self.style;
        let styles = [
            (
                style.font_weight.is_some_and(|w| w >= FontWeight::BOLD),
                "bold",
            ),
            (style.font_style == Some(FontStyle::Italic), "italic"),
            (style.underline.is_some(), "underline"),
            (style.strikethrough.is_some(), "strikethrough"),
        ];
        let styles: Vec<_> = (styles.iter()).filter(|(on, _)| *on).collect();
        if !styles.is_empty() {
            let names: Vec<_> = styles.iter().map(|(_, name)| *name).collect();
            first.push(row("font style", names.join(" ")));
        }
        let mut all = vec![first];
        let color = self.info.and_then(|info| info.color.as_deref());
        if let Some(token) = semantic {
            let mut part = vec![row("semantic token type", token.kind.clone())];
            if !token.modifiers.is_empty() {
                part.push(row("modifiers", token.modifiers.join(" ")));
            }
            if let Some(color) = color.filter(|name| !name.starts_with('@')) {
                part.push(row("foreground", color.into()));
            }
            all.push(part);
        }
        if let Some(token) = grammar {
            let mut part = vec![];
            let text = columns(self.line, token.start, token.end);
            if self.token() != Some(text) && !text.is_empty() {
                part.push(row(
                    "textmate token",
                    format!("{} ({})", shown(text), utf16(text)),
                ));
            }
            let scopes: Vec<_> = token.scopes.iter().rev().map(String::as_str).collect();
            part.push(row("textmate scopes", scopes.join("\n")));
            match &token.rule {
                Some(rule) => part.push(row(
                    "foreground",
                    format!("{}\n{:#}", rule.scope, rule.settings),
                )),
                None if semantic.is_none() => {
                    part.push(row("foreground", "No theme selector".into()));
                }
                None => {}
            }
            all.push(part);
        }
        if let Some(parsed) = self.parsed {
            let mut part = vec![
                row("tree-sitter token", shown(&parsed.text)),
                row("tree-sitter tree", parsed.nodes.join("\n")),
            ];
            if !parsed.name.is_empty() {
                let name = theme::roles::name(&parsed.name);
                part.push(row("foreground", name.unwrap_or(&parsed.name).into()));
            }
            all.push(part);
        }
        all
    }
}

impl Inspector {
    /// The title with the count of its characters, and the rest. Nothing while
    /// nobody has answered yet.
    pub fn content(&self, cx: &App) -> Option<(String, String, Sections)> {
        let known = self.parsed.is_some() || self.info.is_some();
        if !known && self.waits.contains(&true) {
            return None;
        }
        let syntax = &cx.theme().highlight_theme.style.syntax;
        let color = self.info.as_ref().and_then(|info| info.color.as_deref());
        let style = (color.and_then(|name| layers::named_style(name, |name| syntax.style(name))))
            .or_else(|| syntax.style(&self.parsed.as_ref()?.name))
            .unwrap_or_default();
        let colors = theme::palette(cx);
        let facts = Facts {
            language: &self.subject.language,
            line: &self.line,
            parsed: self.parsed.as_ref(),
            info: self.info.as_ref(),
            foreground: (style.color).map_or(colors.editor_text << 8 | 255, |color| {
                u32::from(gpui::Rgba::from(color))
            }),
            background: colors.editor,
            style,
        };
        let token = facts.token().unwrap_or_default();
        let count = utf16(token);
        let unit = if count == 1 { "char" } else { "chars" };
        Some((shown(token), format!("{count} {unit}"), facts.sections()))
    }
}

impl Workbench {
    fn token_subject(&self, cx: &App) -> Option<(Subject, Entity<EditorState>)> {
        let tab = self.tabs.get(self.active)?;
        let editor = tab.editor()?.clone();
        let model = self.model_index(self.active);
        let doc = model.and_then(|ix| self.tabs[ix].doc());
        let (language, version) = match (doc, tab) {
            (Some(doc), _) => (doc.language().to_owned(), doc.version),
            (None, Tab::Virtual(doc)) => (doc.language.clone(), doc.version),
            _ => return None,
        };
        let state = editor.read(cx);
        let subject = Subject {
            editor: editor.entity_id(),
            at: state.cursor(),
            language,
            theme: cx.global::<theme::Active>().id.clone(),
            version,
            length: state.text().len(),
        };
        Some((subject, editor))
    }

    pub(super) fn toggle_token_inspector(&mut self, cx: &mut Context<Self>) {
        if self.developer.tokens.take().is_none() {
            match self.token_subject(cx) {
                Some((subject, editor)) => self.inspect_token(subject, editor, cx),
                None => self.message("info", "Open a text editor first.", cx),
            }
        }
        cx.notify();
    }

    /// The card follows the cursor and closes with its editor or its language.
    pub(super) fn sync_token_inspector(&mut self, cx: &mut Context<Self>) {
        let Some(old) = &self.developer.tokens else {
            return;
        };
        match self.token_subject(cx) {
            Some((subject, _)) if subject == old.subject => {}
            Some((subject, editor))
                if (subject.editor, &subject.language)
                    == (old.subject.editor, &old.subject.language) =>
            {
                self.inspect_token(subject, editor, cx);
            }
            _ => self.developer.tokens = None,
        }
    }

    fn inspect_token(
        &mut self,
        subject: Subject,
        editor: Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        self.developer.session += 1;
        let session = self.developer.session;
        let text = editor.read(cx).text().clone();
        let place = Pos::at(&text, subject.at);
        let line = text.slice_line(place.line).to_string();
        let model = self.model_index(self.active);
        let path = model.and_then(|ix| self.tabs[ix].doc()?.path.clone());
        let asks = self.host.is_some();
        let (language, at) = (subject.language.clone(), subject.at);
        let version = subject.version;
        let work = cx.spawn(async move |this, cx| {
            let work = cx.background_spawn(async move {
                let source = text.to_string();
                let parsed = syntax_tokens::inspect(&language, &source, at);
                (parsed, language, source)
            });
            let (parsed, language, source) = work.await;
            let _ = this.update(cx, |app, cx| {
                let Some(card) = &mut app.developer.tokens else {
                    return;
                };
                card.parsed = parsed;
                card.waits[0] = false;
                cx.notify();
                // The host reads a file as its editor shows it.
                let source = path.is_none().then_some(source);
                app.send(
                    json!({"type":"inspectTokens", "session":session, "path":path,
                    "version":version, "language":language, "source":source,
                    "line":place.line, "character":place.character}),
                );
            });
        });
        self.developer.tokens = Some(Inspector {
            at: subject.at,
            subject,
            editor,
            session,
            line: line.trim_end_matches(['\r', '\n']).to_owned(),
            parsed: None,
            info: None,
            waits: [true, asks],
            scroll: ScrollHandle::new(),
            _work: work,
        });
        cx.notify();
    }

    pub(in crate::workbench) fn receive_token_info(
        &mut self,
        info: TokenInfo,
        cx: &mut Context<Self>,
    ) {
        if let Some(card) = &mut self.developer.tokens
            && card.session == info.session
        {
            card.info = Some(info);
            card.waits[1] = false;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use host::{GrammarToken, SemanticToken, TokenRule};

    fn facts<'a>(
        line: &'a str,
        parsed: Option<&'a Found>,
        info: Option<&'a TokenInfo>,
    ) -> Facts<'a> {
        Facts {
            language: "javascript",
            line,
            parsed,
            info,
            foreground: 0x569cd6ff,
            background: 0x1e1e1e,
            style: HighlightStyle {
                font_weight: Some(FontWeight::BOLD),
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            },
        }
    }

    fn text(sections: &Sections) -> String {
        let part = |rows: &Vec<(String, String)>| {
            (rows.iter())
                .map(|(name, value)| format!("{name}: {}", value.replace('\n', "|")))
                .collect::<Vec<_>>()
                .join("\n")
        };
        sections.iter().map(part).collect::<Vec<_>>().join("\n--\n")
    }

    #[test]
    fn the_parser_alone_explains_a_token() {
        crate::document::grammars::adapt();
        let line = "const a = 1;";
        let parsed = syntax_tokens::inspect("javascript", line, 1).unwrap();
        let facts = facts(line, Some(&parsed), None);
        assert_eq!(facts.token(), Some("const"));
        assert_eq!(
            text(&facts.sections()),
            "language: javascript\nstandard token type: Other\nforeground: #569cd6\n\
             background: #1e1e1e\ncontrast ratio: 5.65\nfont style: bold italic\n--\n\
             tree-sitter token: const\ntree-sitter tree: const|lexical_declaration|program\n\
             foreground: storage"
        );
    }

    #[test]
    fn scopes_and_semantic_tokens_have_their_own_parts() {
        let line = "\"😀\" total";
        let mut info = TokenInfo {
            color: Some("variable".into()),
            grammar: Some(GrammarToken {
                scopes: vec!["source.js".into(), "variable.other.js".into()],
                start: 4,
                end: 10,
                kind: 0,
                rule: Some(TokenRule {
                    scope: "variable".into(),
                    settings: json!({"foreground":"#fff"}),
                }),
            }),
            semantic: Some(SemanticToken {
                start: 5,
                end: 10,
                kind: "parameter".into(),
                modifiers: vec!["readonly".into(), "local".into()],
            }),
            ..Default::default()
        };
        let sections = facts(line, None, Some(&info)).sections();
        let parts = text(&sections);
        let (_, parts) = parts.split_once("--\n").unwrap();
        assert_eq!(
            parts,
            "semantic token type: parameter\nmodifiers: readonly local\nforeground: variable\n--\n\
             textmate token: ·total (6)\ntextmate scopes: variable.other.js|source.js\n\
             foreground: variable|{|  \"foreground\": \"#fff\"|}"
        );
        info.semantic = None;
        info.grammar.as_mut().unwrap().rule = None;
        let facts = facts(line, None, Some(&info));
        assert_eq!(facts.token(), Some(" total"));
        assert!(text(&facts.sections()).ends_with("foreground: No theme selector"));
    }

    #[test]
    fn nothing_is_known_about_plain_text() {
        assert!(facts("a", None, None).sections().is_empty());
        assert!(
            facts("a", None, Some(&TokenInfo::default()))
                .sections()
                .is_empty()
        );
    }

    #[test]
    fn long_tokens_get_shorter_and_blanks_visible() {
        assert_eq!(shown("a\tb c"), "a→b·c");
        let long: String = ('a'..='z').chain('A'..='Z').collect();
        assert_eq!(shown(&long), "abcdefghijklmnopqrst…GHIJKLMNOPQRSTUVWXYZ");
        assert_eq!(columns("x😀y", 1, 3), "😀");
        assert_eq!(columns("x😀y", 3, 99), "y");
    }

    #[test]
    fn contrast_follows_the_rules_for_pages() {
        assert_eq!(format!("{:.2}", contrast(0, 0xffffff)), "21.00");
        assert_eq!(format!("{:.2}", contrast(0x777777, 0x777777)), "1.00");
        assert_eq!(hex(0x11223344), "#11223344");
    }
}
