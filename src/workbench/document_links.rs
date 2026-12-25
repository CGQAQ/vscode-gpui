//! Each visible file has an independent, versioned set of links. Only opaque
//! indices cross the bridge on click, so lazy targets remain in the host.
use super::*;
use gpui::EntityId;
use gpui::{App, HighlightStyle, MouseButton, MouseDownEvent, Pixels, Point, UnderlineStyle, px};
use gpui_kit::component::input::{InputHitArea, TextDecoration, TextDecorationCollection};
use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
};

#[derive(Default)]
pub(super) struct DocumentLinks {
    sequence: u64,
    visible: Vec<Session>,
    /// The lines below links in the other editors of a text.
    others: HashMap<EntityId, TextDecorationCollection>,
}

struct Session {
    id: u64,
    path: PathBuf,
    version: u64,
    language: String,
    editor: Entity<EditorState>,
    layer: TextDecorationCollection,
    /// The other editors with the same text, here and in other windows.
    others: Vec<EntityId>,
    ranges: Vec<Range<usize>>,
    _timer: Task<()>,
}

impl Session {
    fn decorate(
        &mut self,
        ranges: Vec<Range<usize>>,
        others: &HashMap<EntityId, TextDecorationCollection>,
        cx: &mut App,
    ) {
        self.ranges = ranges;
        self.layer.set(self.lines(), cx);
        for layer in self.others.iter().filter_map(|id| others.get(id)) {
            layer.set(self.lines(), cx);
        }
    }

    fn lines(&self) -> Vec<TextDecoration> {
        let style = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                color: None,
                wavy: false,
            }),
            ..Default::default()
        };
        self.ranges
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| TextDecoration::new(r.clone(), style))
            .collect()
    }

    fn matches(&self, doc: &Document) -> bool {
        self.editor == doc.editor
            && self.version == doc.version
            && self.language == doc.language()
            && Some(self.path.as_path()) == doc.key()
    }

    fn clear(
        &self,
        host: Option<&Host>,
        others: &HashMap<EntityId, TextDecorationCollection>,
        cx: &mut App,
    ) {
        if let Some(host) = host {
            host.send(json!({"type":"dismissDocumentLinks","session":self.id,"path":self.path}));
        }
        self.layer.clear(cx);
        for layer in self.others.iter().filter_map(|id| others.get(id)) {
            layer.clear(cx);
        }
    }
}

impl Workbench {
    pub(super) fn refresh_document_links(&mut self, cx: &mut Context<Self>) {
        for s in self.links.visible.drain(..) {
            s.clear(self.host.as_ref(), &self.links.others, cx);
        }
        cx.notify();
    }

    pub(super) fn sync_document_links(&mut self, cx: &mut Context<Self>) {
        let mut fresh = Vec::new();
        let mut kept = BTreeSet::new();
        let windows = self.window_texts().map(|(doc, _)| doc);
        let views = self.shown_views().map(|(doc, _)| doc);
        let views = views.chain(self.shown_twin_texts());
        let shown = self.shown_texts().chain(self.compared_on_screen());
        for doc in shown.chain(views).chain(windows) {
            let path = doc.path.as_deref();
            if doc.key().is_none()
                || self.settings.at(path, "editor.links", doc.language()) == false
            {
                continue;
            }
            match self.links.visible.iter().find(|s| s.matches(doc)) {
                Some(session) => drop(kept.insert(session.id)),
                None if fresh.contains(&doc.editor) => {}
                None => fresh.push(doc.editor.clone()),
            }
        }
        self.links.visible.retain(|session| {
            if kept.contains(&session.id) {
                return true;
            }
            session.clear(self.host.as_ref(), &self.links.others, cx);
            false
        });
        for editor in fresh {
            self.in_text_of(&editor, |app| app.ask_links(&editor, cx));
        }
        self.share_links(cx);
    }

    /// Show the links in the other editors of a text, too.
    fn share_links(&mut self, cx: &mut Context<Self>) {
        let views = self.linked_views().map(|view| (&view.owner, &view.editor));
        let twins = self.twin_texts().map(|(owner, doc)| (owner, &doc.editor));
        let views = views.chain(twins);
        let views = Vec::from_iter(views.map(|(owner, editor)| (owner.clone(), editor.clone())));
        let inputs = Vec::from_iter(self.detached.inputs().cloned());
        let links = &mut self.links;
        let editors = Vec::from_iter(views.iter().map(|(_, editor)| editor).chain(&inputs));
        let is_open = |id: &EntityId| editors.iter().any(|editor| editor.entity_id() == *id);
        links.others.retain(|id, _| is_open(id));
        for editor in &editors {
            links.others.entry(editor.entity_id()).or_insert_with(|| {
                editor.update(cx, |state, cx| {
                    state.create_decorations_collection(vec![], cx)
                })
            });
        }
        for session in &mut links.visible {
            let here = (views.iter()).filter(|(owner, _)| *owner == session.editor);
            let here = here.map(|(_, editor)| editor);
            let here = here.chain(self.detached.inputs_of(&session.editor));
            let here = Vec::from_iter(here.map(Entity::entity_id));
            if session.others != here {
                session.others = here;
                session.decorate(session.ranges.clone(), &links.others, cx);
            }
        }
    }

    fn ask_links(&mut self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let index = self.text_editor_index(editor);
        if let Some(doc) = index.and_then(|ix| self.tabs[ix].text_of_mut(editor)) {
            let Some(path) = doc.key().map(Path::to_owned) else {
                return;
            };
            self.links.sequence += 1;
            let id = self.links.sequence;
            let native = self.host.is_none().then(|| doc.text.clone());
            let timer = cx.spawn(async move |owner, cx| {
                cx.background_executor().timer(Duration::from_millis(180)).await;
                if let Some(text) = native {
                    let ranges = cx.background_spawn(async move { local_ranges(&text) }).await;
                    let _ = owner.update(cx, |wb, cx| {
                        if wb.host.is_none() && let Some(s) = wb.links.visible.iter_mut().find(|s| s.id == id) {
                            s.decorate(ranges, &wb.links.others, cx);
                        }
                    });
                } else {
                    let _ = owner.update(cx, |wb, _| {
                        if let Some(s) = wb.links.visible.iter().find(|s| s.id == id) {
                            wb.send(json!({"type":"documentLinks","session":id,"path":s.path,"version":s.version}));
                        }
                    });
                }
            });
            let layer = doc
                .link_layer
                .get_or_insert_with(|| {
                    doc.editor.update(cx, |state, cx| {
                        state.create_decorations_collection(vec![], cx)
                    })
                })
                .clone();
            self.links.visible.push(Session {
                id,
                editor: doc.editor.clone(),
                version: doc.version,
                path,
                language: doc.language().to_owned(),
                layer,
                others: Vec::new(),
                ranges: Vec::new(),
                _timer: timer,
            });
        }
    }

    pub(super) fn receive_document_links(
        &mut self,
        id: u64,
        path: &Path,
        version: u64,
        items: Vec<host::TextRange>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self
            .links
            .visible
            .iter_mut()
            .find(|s| s.id == id && s.path == path && s.version == version)
        else {
            return;
        };
        let mut texts = self.tabs.iter().flat_map(Tab::texts);
        if !texts.any(|doc| session.matches(doc)) {
            return;
        }
        let text = session.editor.read(cx).text();
        let ranges = items
            .into_iter()
            .map(|r| r.start.byte(text)..r.end.byte(text))
            .collect();
        session.decorate(ranges, &self.links.others, cx);
        // No editor paints the texts of comparisons.
        cx.notify();
    }

    /// The links in a text, as far as they are known.
    pub(super) fn links_of(&self, doc: &Document) -> &[Range<usize>] {
        let session = self.links.visible.iter().find(|s| s.matches(doc));
        session.map_or(&[], |session| &session.ranges)
    }

    /// Open the link at a place, if there is one.
    pub(super) fn open_link_at(
        &mut self,
        editor: &Entity<EditorState>,
        offset: usize,
        beside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let doc = self.text_in(editor.entity_id());
        let link = doc.and_then(|doc| self.link_at(doc, offset));
        let Some((id, index)) = link.map(|(session, index)| (session.id, index)) else {
            return false;
        };
        self.follow_link(id, index, beside, w, cx);
        true
    }

    fn link_at(&self, doc: &Document, offset: usize) -> Option<(&Session, usize)> {
        let session = self.links.visible.iter().find(|s| s.matches(doc))?;
        let index = session
            .ranges
            .iter()
            .position(|range| range.contains(&offset))?;
        Some((session, index))
    }

    /// Whether a click in this editor could open a link.
    pub(super) fn has_link(&self, editor: EntityId, offset: usize) -> bool {
        self.text_behind(editor)
            .is_some_and(|doc| self.link_at(doc, offset).is_some())
    }

    pub(super) fn link_at_cursor(&self, cx: &App) -> bool {
        self.cursor_link(cx).is_some()
    }

    fn cursor_link(&self, cx: &App) -> Option<(&Session, usize)> {
        let tab = self.tabs.get(self.active)?;
        let doc = match tab {
            Tab::Diff(..) => tab.read_text()?,
            tab => tab.open_text()?,
        };
        let state = doc.editor.read(cx);
        let selection = state.selected_range();
        self.link_at(doc, selection.start)
    }

    pub(super) fn open_document_link(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((s, index)) = self.cursor_link(cx) {
            self.follow_link(s.id, index, false, w, cx);
        } else {
            self.message("info", "No link at the cursor.", cx);
        }
    }

    fn follow_link(
        &mut self,
        id: u64,
        index: usize,
        beside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.links.visible.iter().find(|s| s.id == id) else {
            return;
        };
        if self.host.is_some() {
            self.send(json!({"type":"runDocumentLink","session":id,"path":s.path,"index":index,"beside":beside}));
            return;
        }
        let doc = self.text_in(s.editor.entity_id());
        let Some(doc) = doc.filter(|doc| s.matches(doc)) else {
            return;
        };
        let Some(raw) = s.ranges.get(index).and_then(|r| doc.text.get(r.clone())) else {
            return;
        };
        let page = crate::registry::details::https_link(raw);
        if let Some(url) = page.or_else(|| browsers::local_page(raw)) {
            self.open_page(&url, sites::From::Workspace, beside, w, cx);
        } else if let Some((path, range)) = local_target(raw) {
            let placement = host::Placement {
                column: beside.then_some(-2),
                preview: Some(true),
                ..Default::default()
            };
            if self.open_text(&path, placement, w, cx)
                && let Some((a, b)) = range
            {
                self.set_selection(self.active, a, b, cx);
            }
        }
    }

    pub(super) fn editor_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_on_quick_diff(event.position)
            || self.is_on_peek(event.position)
            || self.is_on_exception(event.position)
            || self.is_on_point_widget(event.position)
        {
            return;
        }
        if event.button == MouseButton::Left
            && event.modifiers.secondary(cx)
            && !event.modifiers.shift
            && let Some(doc) = self.tabs.get(self.active).and_then(Tab::open_text)
            && (event.modifiers.alt || self.pointer.is_replaying() || {
                let (path, language) = (doc.path.as_deref(), doc.language());
                !self.settings.adds_with_secondary(path, language)
            })
            && let Some(byte) = letter(doc.editor.read(cx), event.position)
        {
            if let Some((s, index)) = self.link_at(doc, byte) {
                self.follow_link(s.id, index, event.modifiers.alt, window, cx);
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            // GPUI follows a name only after it has been underlined. A quick
            // click comes before that.
            let (at, side) = (event.position, event.modifiers.alt);
            cx.defer_here(window, move |app, _, cx| app.go_to_click(at, side, cx));
        }
        self.gutter_down(event, window, cx);
    }
}

/// Where the letter under the mouse starts.
pub(super) fn letter(state: &EditorState, at: Point<Pixels>) -> Option<usize> {
    let hit = state.hit_test(at).filter(|hit| !hit.spacer)?;
    let InputHitArea::Text { offset, .. } = hit.area else {
        return None;
    };
    let bounds = state.range_to_bounds(&(offset..offset))?;
    if at.y < bounds.top() || bounds.bottom() <= at.y {
        return None;
    }
    // A caret is rounded to the nearest boundary. Use the actual character
    // under the pointer, including its trailing half.
    Some(if at.x < bounds.left() {
        state.text().floor_char_boundary(offset.saturating_sub(1))
    } else {
        offset
    })
}

// Restricted Mode and plain text workspaces can run entirely without Node.
fn local_ranges(text: &str) -> Vec<Range<usize>> {
    static URL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?i)\b(?:https?|file)://[^\s<>"'`]+"#).unwrap()
    });
    URL.find_iter(text)
        .filter_map(|m| {
            let mut value = m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?']);
            if value.len() > 8192 {
                return None;
            }
            for (a, b) in [('(', ')'), ('[', ']'), ('{', '}')] {
                let extra = value
                    .matches(b)
                    .count()
                    .saturating_sub(value.matches(a).count());
                for _ in 0..extra {
                    value = value.strip_suffix(b).unwrap_or(value);
                }
            }
            (crate::registry::details::https_link(value).is_some()
                || browsers::local_page(value).is_some()
                || local_target(value).is_some())
            .then_some(m.start()..m.start() + value.len())
        })
        .take(5000)
        .collect()
}

pub(super) fn local_target(raw: &str) -> Option<(PathBuf, Option<(Pos, Pos)>)> {
    // The URL parser can normalize extra slashes before we see the path.
    let (scheme, suffix) = raw.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file")
        || !suffix.starts_with("///")
        || suffix.starts_with("////")
        || suffix.contains('\\')
    {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    if url.scheme() != "file" || url.host().is_some() || url.path().starts_with("//") {
        return None;
    }
    let path = url.to_file_path().ok()?;
    if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") {
        return None;
    }
    let pos = |s: &str| {
        let s = s.strip_prefix('L').unwrap_or(s);
        let (line, col) = s.split_once(',').unwrap_or((s, "1"));
        Some(Pos {
            line: line.parse::<usize>().ok()?.checked_sub(1)?,
            character: col.parse::<usize>().ok()?.checked_sub(1)?,
        })
    };
    let range = url.fragment().and_then(|s| {
        let (start, end) = s.split_once('-').unwrap_or((s, s));
        Some((pos(start)?, pos(end)?))
    });
    Some((path, range))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_without_a_certificate_lead_to_this_computer_only() {
        let text = "At http://localhost:3000/a, not http://example.org or http://me@localhost/";
        let ranges = local_ranges(text);
        assert_eq!(ranges.len(), 1);
        assert_eq!(&text[ranges[0].clone()], "http://localhost:3000/a");
    }

    #[test]
    fn local_links_exclude_commands_and_remote_paths_and_honor_positions() {
        let path = std::env::temp_dir().join("notes #1.txt");
        let uri = format!("{}#L2,3-L4,5", url::Url::from_file_path(&path).unwrap());
        let text = format!(
            "😀 ({uri}) <https://example.org/a(b)>. command:example file://other/folder.txt file:////remote/file"
        );
        let ranges = local_ranges(&text);
        assert_eq!(ranges.len(), 2);
        assert_eq!(&text[ranges[0].clone()], uri);
        assert_eq!(&text[ranges[1].clone()], "https://example.org/a(b)");
        assert_eq!(
            local_target(&uri),
            Some((
                path,
                Some((
                    Pos {
                        line: 1,
                        character: 2
                    },
                    Pos {
                        line: 3,
                        character: 4
                    }
                ))
            ))
        );
    }
}
