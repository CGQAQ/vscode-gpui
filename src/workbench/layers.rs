//! GPUI owns inline layout, wrapping and caret hit testing. It debounces
//! provider calls for each editor independently, including split editors.
mod semantic;
use super::*;
use crate::host::colors::Found;
use gpui::{App, EntityId, WeakEntity};
use gpui_kit::component::input::{DocumentColorProvider, InlayHintProvider, Rope, RopeExt};
use lsp_types::{ColorInformation, InlayHint, Position};
pub(super) use semantic::{Spans, named_style};
use std::{collections::HashMap, ops::Range, rc::Rc};

struct Request<T> {
    session: u64,
    about: About,
    tx: async_channel::Sender<T>,
}

/// What an answer depends on.
#[derive(Clone, Debug, PartialEq)]
struct About {
    version: u64,
    range: Option<(Pos, Pos)>,
    debug_context: Option<String>,
    /// Whether keys are held down that show or hide hints.
    pressed: bool,
}

pub(super) struct Queries<T> {
    request: &'static str,
    dismiss: &'static str,
    pub(super) enabled: bool,
    /// Counts how often everything has to be asked again.
    pub(super) round: usize,
    sequence: u64,
    pending: HashMap<Asker, Request<T>>,
    /// The latest answers. The editor asks for everything again when only what
    /// an extension draws between the letters has changed.
    known: HashMap<Asker, (About, T)>,
}

/// A file and one of its editors. They can change places while a question is
/// open, so none of them is the first. A question apart has no editor.
type Asker = (PathBuf, Option<EntityId>);

pub(super) struct Layers {
    #[cfg(feature = "smoke")]
    pub(super) shown_inlays: HashMap<EntityId, Vec<InlayHint>>,
    pub(super) inlays: Queries<Vec<InlayHint>>,
    /// While Ctrl and Alt are held down.
    pub(super) shows_other_hints: bool,
    pub(super) colors: Queries<Vec<Found>>,
    pub(super) tokens: Queries<(Vec<String>, Vec<u32>)>,
    /// Where brackets don't count, or none if no grammar knows.
    pub(super) brackets: Queries<Option<Vec<u32>>>,
}

#[cfg(feature = "smoke")]
impl<T> Queries<T> {
    /// What the host has last said about the text of a file.
    pub(super) fn answer(&self, path: &Path) -> Option<&T> {
        let mut known = self.known.iter();
        let (_, (_, answer)) = known.find(|((of, _), _)| of == path)?;
        Some(answer)
    }
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            #[cfg(feature = "smoke")]
            shown_inlays: HashMap::new(),
            inlays: Queries::new("inlayHints", "dismissInlayHints"),
            shows_other_hints: false,
            colors: Queries::new("documentColors", "dismissDocumentColors"),
            tokens: Queries::new("semanticTokens", "dismissSemanticTokens"),
            brackets: Queries::new("unpairedBrackets", "dismissUnpairedBrackets"),
        }
    }
}

impl Layers {
    pub(super) fn cancel(&mut self, path: &Path, host: Option<&Host>) {
        self.inlays.cancel(path, host);
        self.colors.cancel(path, host);
        self.tokens.cancel(path, host);
        self.brackets.cancel(path, host);
    }
}

impl<T> Queries<T> {
    fn new(request: &'static str, dismiss: &'static str) -> Self {
        Self {
            request,
            dismiss,
            enabled: false,
            round: 0,
            sequence: 0,
            pending: HashMap::new(),
            known: HashMap::new(),
        }
    }

    fn cancel(&mut self, path: &Path, host: Option<&Host>) {
        self.known.retain(|asker, _| asker.0 != path);
        self.dismiss(|asker| asker.0 == path, host);
    }

    /// Everything has to be asked again.
    pub(super) fn restart(&mut self, enabled: bool, host: Option<&Host>) {
        self.enabled = enabled;
        self.round += 1;
        self.known.clear();
        self.dismiss(|_| true, host);
    }

    fn dismiss(&mut self, which: impl Fn(&Asker) -> bool, host: Option<&Host>) {
        self.pending.retain(|asker, request| {
            let is_over = which(asker);
            if is_over && let Some(host) = host {
                host.send(json!({"type":self.dismiss,"session":request.session}));
            }
            !is_over
        });
    }
}

/// Ask the extension host about the text of an editor.
fn query<T: Clone>(
    owner: &WeakEntity<Workbench>,
    editor: EntityId,
    layer: fn(&mut Layers) -> &mut Queries<T>,
    range: Option<(Pos, Pos)>,
    cx: &mut App,
) -> Option<async_channel::Receiver<T>> {
    owner
        .update(cx, |wb, _| wb.ask_layer(editor, layer, range, false))
        .ok()
        .flatten()
}

struct Provider {
    owner: WeakEntity<Workbench>,
    editor: EntityId,
    syntax: gpui_kit::component::input::TextDecorationCollection,
}

// The renderer consumes Unicode scalar offsets, unlike VS Code's UTF-16
// columns. Convert with the rope index, including for long single-line files.
pub(super) fn render_position(text: &Rope, pos: Position) -> Option<Position> {
    let row = pos.line as usize;
    if row >= text.lines_len() {
        return None;
    }
    let line = text.slice_line(row);
    let utf16 = pos.character as usize;
    if utf16 > line.byte_to_utf16_idx(line.len()) {
        return None;
    }
    let byte = line.utf16_to_byte_idx(utf16);
    if line.byte_to_utf16_idx(byte) != utf16 {
        return None;
    }
    Some(Position::new(pos.line, line.byte_to_char_idx(byte) as u32))
}

impl Provider {
    fn query<T: Clone>(
        &self,
        layer: fn(&mut Layers) -> &mut Queries<T>,
        range: Option<(Pos, Pos)>,
        cx: &mut App,
    ) -> Option<async_channel::Receiver<T>> {
        query(&self.owner, self.editor, layer, range, cx)
    }
}

// The editor would paint a color behind its text. The boxes before the colors
// are our own, so it gets none and only tells when to ask.
impl DocumentColorProvider for Provider {
    fn document_colors(
        &self,
        _: &Rope,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<ColorInformation>>> {
        let (owner, editor) = (self.owner.clone(), self.editor);
        let version = owner.update(cx, |wb, _| {
            let version = wb.colored(editor)?.version;
            (!wb.colors.knows(editor, version)).then_some(version)
        });
        let Ok(Some(version)) = version else {
            return Task::ready(Ok(vec![]));
        };
        let answer = self.query(|l| &mut l.colors, None, cx);
        cx.spawn(async move |cx| {
            let found = match answer {
                None => Some(vec![]),
                Some(rx) => rx.recv().await.ok(),
            };
            if let Some(found) = found {
                let _ = owner.update(cx, |wb, cx| wb.colors_found(editor, version, found, cx));
            }
            Ok(vec![])
        })
    }
}

impl InlayHintProvider for Provider {
    fn inlay_hints(
        &self,
        text: &Rope,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<InlayHint>>> {
        let range = Some((Pos::at(text, range.start), Pos::at(text, range.end)));
        let response = self.query(|l| &mut l.inlays, range, cx);
        let controls = control_letters::read(&self.owner, self.editor, text, cx);
        let text = text.clone();
        let (owner, editor) = (self.owner.clone(), self.editor);
        let spaces = owner.upgrade();
        let spaces = spaces.map_or(0, |wb| wb.read(cx).swatch_spaces(editor, w, cx));
        w.spawn(cx, async move |cx| {
            let mut items = match response {
                Some(rx) => rx.recv().await.unwrap_or_default(),
                None => Vec::new(),
            };
            items.retain_mut(|hint| {
                let Some(pos) = render_position(&text, hint.position) else {
                    return false;
                };
                hint.position = pos;
                true
            });
            // What follows is drawn in the same way, but nobody calls it a hint.
            let hints = items.len();
            items.extend(controls.await);
            let _ = owner.update_here(cx, |wb, w, cx| {
                wb.keep_line_hints(editor, &items[..hints]);
                items.extend(wb.swatch_rooms(editor, spaces, cx));
                items.extend(wb.point_spaces(editor, cx));
                items.extend(wb.change_room(editor, &text, cx));
                if let Some((line, label, tooltip)) = wb.blame.decoration(editor)
                    && line < text.lines_len()
                {
                    let row = text.slice_line(line);
                    items.push(InlayHint {
                        position: Position::new(
                            line as u32,
                            row.byte_to_char_idx(row.len()) as u32,
                        ),
                        label: lsp_types::InlayHintLabel::String(format!("  {label}")),
                        tooltip: tooltip.map(lsp_types::InlayHintTooltip::String),
                        padding_left: Some(true),
                        padding_right: None,
                        kind: None,
                        text_edits: None,
                        data: None,
                    });
                }
                #[cfg(feature = "smoke")]
                wb.layers.shown_inlays.insert(editor, items.clone());
                wb.decoration_hints(editor, &text, &mut items, w, cx);
            });
            Ok(items)
        })
    }
}

impl Workbench {
    /// Ask about the text of an editor. A question apart from its own ones does
    /// not take their place.
    pub(super) fn ask_layer<T: Clone>(
        &mut self,
        editor: EntityId,
        layer: fn(&mut Layers) -> &mut Queries<T>,
        range: Option<(Pos, Pos)>,
        apart: bool,
    ) -> Option<async_channel::Receiver<T>> {
        let shown = self.source_behind(editor).unwrap_or(editor);
        let host = self.host.as_ref()?;
        let pressed = self.layers.shows_other_hints;
        let input = self.more.input(editor);
        let queries = layer(&mut self.layers);
        if !queries.enabled {
            return None;
        }
        // Not a method, which would borrow the queries too.
        let mut texts = self.tabs.iter().flat_map(Tab::texts);
        let doc = texts.find(|doc| doc.editor.entity_id() == shown);
        let (path, version) = match doc {
            Some(doc) => (doc.key()?, doc.version),
            None => input?,
        };
        let asker = (path.to_owned(), (!apart).then_some(editor));
        queries.dismiss(|other| *other == asker, Some(host));
        queries.sequence += 1;
        let session = queries.sequence;
        let (tx, rx) = async_channel::bounded(1);
        let mut event =
            json!({"type":queries.request,"session":session,"path":path,"version":version});
        let debug_context = if queries.request == "inlayHints" {
            self.debug.local_frame_context(path).map(str::to_owned)
        } else {
            None
        };
        let about = About {
            version,
            range,
            debug_context,
            pressed: pressed && queries.request == "inlayHints",
        };
        if let Some((known, answer)) = queries.known.get(&asker)
            && *known == about
        {
            let _ = tx.try_send(answer.clone());
            return Some(rx);
        }
        if let Some(context) = &about.debug_context {
            event["debugContext"] = json!(context);
        }
        if about.pressed {
            event["pressed"] = json!(true);
        }
        if !apart {
            event["view"] = json!(editor.as_u64());
        }
        queries
            .pending
            .insert(asker, Request { session, about, tx });
        if let Some((start, end)) = range {
            event["start"] = json!(start);
            event["end"] = json!(end);
        }
        host.send(event);
        Some(rx)
    }

    fn provider(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) -> Rc<Provider> {
        Rc::new(Provider {
            owner: cx.weak_entity(),
            editor: editor.entity_id(),
            syntax: editor.update(cx, |state, cx| {
                state.create_decorations_collection(Vec::new(), cx)
            }),
        })
    }

    /// For texts that belong to no document. Extensions draw between their
    /// letters, too.
    pub(super) fn attach_hints(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let provider = self.provider(editor, cx);
        editor.update(cx, |state, _| {
            state.lsp_mut().inlay_hint_provider = Some(provider);
        });
    }

    pub(super) fn attach_layers(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let provider = self.provider(editor, cx);
        editor.update(cx, |state, _| {
            state.lsp_mut().semantic_tokens_provider = Some(provider.clone());
            state.lsp_mut().document_color_provider = Some(provider.clone());
            state.lsp_mut().inlay_hint_provider = Some(provider);
        });
    }

    pub(super) fn refresh_layer<T>(
        &mut self,
        layer: fn(&mut Layers) -> &mut Queries<T>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let queries = layer(&mut self.layers);
        if !enabled && !queries.enabled {
            return;
        }
        queries.enabled = enabled;
        queries.round += 1;
        queries.known.clear();
        for (_, request) in queries.pending.drain() {
            if let Some(host) = &self.host {
                host.send(json!({"type":queries.dismiss,"session":request.session}));
            }
        }
        for doc in self
            .tabs
            .iter()
            .flat_map(Tab::texts)
            .filter(|d| d.key().is_some())
        {
            doc.editor.update(cx, |state, cx| state.refresh(cx));
        }
        let views = self.linked_views().map(|view| &view.editor);
        let twins = self.twin_texts().map(|(_, doc)| &doc.editor);
        let merges = self.git_merges.values();
        let inputs = merges.flat_map(|merge| merge.inputs().map(|(.., editor)| editor));
        for editor in views.chain(twins).chain(inputs) {
            editor.update(cx, |state, cx| state.refresh(cx));
        }
    }

    pub(super) fn receive_layer<T: Clone>(
        &mut self,
        layer: fn(&mut Layers) -> &mut Queries<T>,
        session: u64,
        path: &Path,
        version: u64,
        items: T,
    ) {
        let queries = layer(&mut self.layers);
        let mut pending = queries.pending.iter();
        let asker = pending.find(|(asker, request)| {
            let is_same = request.session == session && request.about.version == version;
            asker.0 == path && is_same
        });
        if let Some(asker) = asker.map(|(asker, _)| asker.clone())
            && let Some(request) = queries.pending.remove(&asker)
            && request
                .about
                .debug_context
                .as_deref()
                .is_none_or(|context| self.debug.local_frame_context(path) == Some(context))
            && (self.text_at(path))
                .map_or_else(|| self.more.has(path), |doc| doc.version == version)
        {
            let _ = request.tx.try_send(items.clone());
            let known = &mut layer(&mut self.layers).known;
            known.insert(asker, (request.about, items));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_hints_are_translated_to_gpui_columns() {
        let text = Rope::from("a\n猫🐈b");
        let at = |n| Position::new(1, n);
        assert_eq!(render_position(&text, at(1)), Some(at(1)));
        assert_eq!(render_position(&text, at(2)), None);
        assert_eq!(render_position(&text, at(3)), Some(at(2)));
        assert_eq!(render_position(&text, at(4)), Some(at(3)));
        assert_eq!(render_position(&text, at(5)), None);
        assert_eq!(render_position(&text, Position::new(2, 0)), None);
    }
}
