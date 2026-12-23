//! Shows characters that mean something for a device or for the direction of
//! text but have no shape, such as those before a color in a log.
use super::*;
use gpui::{App, EntityId, WeakEntity};
use gpui_kit::component::input::{InlayHintProvider, Rope};
use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Position};
use std::{collections::HashMap, ops::Range, rc::Rc};

pub(super) const TOGGLE: &str = "editor.action.toggleRenderControlCharacter";
pub(super) const KEY: &str = "editor.renderControlCharacters";

/// Those after them have no label. A text with so many is hardly one.
const MOST: usize = 10_000;

/// What stands for a character without a shape.
pub fn label(c: char) -> Option<String> {
    Some(match c {
        '\t' | '\n' | '\r' => return None,
        // Unicode has a picture for each of them.
        '\0'..='\x1f' => char::from_u32(0x2400 + u32::from(c))?.into(),
        '\x7f' => '\u{2421}'.into(),
        '\u{200e}' | '\u{200f}' | '\u{61c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {
            format!("[U+{:04X}]", u32::from(c))
        }
        _ => return None,
    })
}

/// The first byte of characters that could have a label.
fn could_start(byte: u8) -> bool {
    matches!(byte, 0xd8 | 0xe2 | 0x7f) || byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r')
}

/// Labels for the space behind each of these characters. There, a character
/// that turns the direction has no text to turn.
fn labels(text: &Rope) -> Vec<InlayHint> {
    let mut labels = vec![];
    if !text.chunks().any(|chunk| chunk.bytes().any(could_start)) {
        return labels;
    }
    let (mut line, mut column) = (0, 0);
    for c in text.chars() {
        if c == '\n' {
            line += 1;
            column = 0;
            continue;
        }
        column += 1;
        let Some(label) = label(c) else {
            continue;
        };
        labels.push(InlayHint {
            position: Position::new(line, column),
            label: InlayHintLabel::String(label),
            // The cursor goes behind the label.
            kind: Some(InlayHintKind::PARAMETER),
            text_edits: None,
            tooltip: None,
            padding_left: None,
            padding_right: None,
            data: None,
        });
        if labels.len() == MOST {
            break;
        }
    }
    labels
}

/// The labels of an editor, if it shows them.
pub(super) fn read(
    owner: &WeakEntity<Workbench>,
    editor: EntityId,
    text: &Rope,
    cx: &mut App,
) -> Task<Vec<InlayHint>> {
    let is_on = owner.read_with(cx, |app, _| app.control_letters.is_on(editor));
    let is_on = is_on.unwrap_or_default();
    let (owner, text) = (owner.clone(), text.clone());
    cx.spawn(async move |cx| {
        let work = async move { if is_on { labels(&text) } else { vec![] } };
        let work = cx.background_spawn(work);
        let labels = work.await;
        let _ = owner.update(cx, |app, cx| {
            let editors = &mut app.control_letters.editors;
            let state = editors.entry(editor).or_default();
            #[cfg(feature = "smoke")]
            state.labels.clone_from(&names(&labels));
            if state.has_any == labels.is_empty() {
                state.has_any = !labels.is_empty();
                cx.notify();
            }
        });
        labels
    })
}

/// Labels for an editor that has no hints of extensions.
struct Provider {
    owner: WeakEntity<Workbench>,
    editor: EntityId,
}

impl InlayHintProvider for Provider {
    fn inlay_hints(
        &self,
        text: &Rope,
        _: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<InlayHint>>> {
        let labels = read(&self.owner, self.editor, text, cx);
        cx.spawn(async move |_| Ok(labels.await))
    }
}

struct State {
    editor: Option<WeakEntity<EditorState>>,
    is_on: bool,
    has_any: bool,
    #[cfg(feature = "smoke")]
    labels: Vec<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            editor: None,
            is_on: true,
            has_any: false,
            #[cfg(feature = "smoke")]
            labels: vec![],
        }
    }
}

#[derive(Default)]
pub(super) struct Store {
    editors: HashMap<EntityId, State>,
}

#[cfg(feature = "smoke")]
fn names(labels: &[InlayHint]) -> Vec<String> {
    let name = |hint: &InlayHint| match &hint.label {
        InlayHintLabel::String(label) => label.clone(),
        InlayHintLabel::LabelParts(_) => unreachable!(),
    };
    labels.iter().map(name).collect()
}

impl Store {
    #[cfg(feature = "smoke")]
    pub fn labels(&self, editor: EntityId) -> &[String] {
        self.editors.get(&editor).map_or(&[], |state| &state.labels)
    }

    fn is_on(&self, editor: EntityId) -> bool {
        self.editors.get(&editor).is_none_or(|state| state.is_on)
    }

    /// Whether an editor has labels to color.
    pub fn is_shown(&self, editor: EntityId) -> bool {
        let state = self.editors.get(&editor);
        state.is_some_and(|state| state.is_on && state.has_any)
    }
}

impl Workbench {
    pub(super) fn toggle_control_letters(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let is_on = self.settings.get(KEY, "") != false;
        self.write_preference(
            self.settings.workspace.get(KEY).is_some(),
            KEY,
            json!(!is_on),
            cx,
        )
    }

    pub(super) fn sync_control_letters(&mut self, cx: &mut Context<Self>) {
        let is_open = |state: &State| {
            let editor = state.editor.as_ref();
            editor.is_none_or(|editor| editor.upgrade().is_some())
        };
        self.control_letters.editors.retain(|_, item| is_open(item));
        let owner = cx.weak_entity();
        for (editor, path, language) in self.shown_editors() {
            self.show_control_letters(&editor, path.as_deref(), &language, &owner, cx);
        }
    }

    /// Bring an editor in line with the settings before it draws.
    pub(super) fn show_control_letters(
        &mut self,
        editor: &Entity<EditorState>,
        path: Option<&Path>,
        language: &str,
        owner: &WeakEntity<Self>,
        cx: &mut App,
    ) {
        let id = editor.entity_id();
        let is_on = self.settings.at(path, KEY, language) != false;
        let state = self.control_letters.editors.entry(id).or_default();
        state.editor.get_or_insert_with(|| editor.downgrade());
        let is_new = std::mem::replace(&mut state.is_on, is_on) != is_on;
        let has_hints = editor.read(cx).lsp().inlay_hint_provider.is_some();
        if has_hints && !is_new {
            return;
        }
        let owner = owner.clone();
        editor.update(cx, |state, cx| {
            if !has_hints {
                let provider = Provider { owner, editor: id };
                state.lsp_mut().inlay_hint_provider = Some(Rc::new(provider));
            }
            state.refresh(cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_without_a_shape_have_a_label() {
        for (c, name) in [
            ('\0', "␀"),
            ('\x1b', "␛"),
            ('\x1f', "␟"),
            ('\x7f', "␡"),
            ('\u{202e}', "[U+202E]"),
            ('\u{61c}', "[U+061C]"),
        ] {
            assert_eq!(label(c).as_deref(), Some(name));
            let mut bytes = [0; 4];
            assert!(could_start(c.encode_utf8(&mut bytes).as_bytes()[0]));
        }
        for c in ['\t', '\n', '\r', ' ', 'a', '\u{a0}', '\u{200b}', '\u{85}'] {
            assert_eq!(label(c), None, "{c:?}");
        }
    }

    #[test]
    fn labels_follow_their_characters() {
        let text = Rope::from("a\tb\n\u{1b}[1m🔵\u{202e}x\u{0}\n\u{7f}");
        let labels = labels(&text).into_iter().map(|hint| match hint.label {
            InlayHintLabel::String(label) => (hint.position.line, hint.position.character, label),
            InlayHintLabel::LabelParts(_) => unreachable!(),
        });
        let labels: Vec<_> = labels.collect();
        let shown = [(1, 1, "␛"), (1, 6, "[U+202E]"), (1, 8, "␀"), (2, 1, "␡")];
        assert_eq!(
            labels,
            shown.map(|(line, column, label)| (line, column, label.to_owned()))
        );
        assert!(super::labels(&Rope::from("“quoted”\r\n")).is_empty());
        let many = Rope::from("\u{1b}".repeat(MOST + 5).as_str());
        assert_eq!(super::labels(&many).len(), MOST);
    }
}
