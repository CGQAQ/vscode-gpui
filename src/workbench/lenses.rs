//! Keep the typed command arguments in the host. Each native click identifies
//! just one lens in the current version of one visible editor.
use super::*;
use crate::workbench::locale::Tooltip;
use crate::workbench::view::roles::Spoken;
use gpui::{
    AnyElement, App, AvailableSpace, EntityId, MouseButton, Role, canvas, div, point, px, rgb, size,
};
use gpui_kit::component::input::{RopeExt, Spacer, SpacerProvider};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Lenses {
    enabled: bool,
    sequence: u64,
    visible: Vec<Session>,
    spacers: HashMap<Entity<EditorState>, Rc<EditorSpacers>>,
}

/// Lines with their lenses and the numbers of these.
pub(super) type LensRows = BTreeMap<usize, Vec<(usize, host::CodeLens)>>;

struct Session {
    id: u64,
    path: PathBuf,
    version: u64,
    language: String,
    editor: Entity<EditorState>,
    /// A comparison asked, which has a setting of its own.
    compared: bool,
    /// An extension has others now.
    outdated: bool,
    _timer: Task<()>,
    rows: Rc<LensRows>,
    lines: Option<Rc<[usize]>>,
    answered: bool,
}

impl Session {
    fn matches(&self, doc: &Document) -> bool {
        !self.outdated
            && self.editor == doc.editor
            && self.version == doc.version
            && self.language == doc.language()
            && Some(self.path.as_path()) == doc.key()
    }

    fn serves(&self, (doc, compared): &(&Document, bool)) -> bool {
        self.compared == *compared && self.matches(doc)
    }

    fn dismiss(&self, host: Option<&Host>) {
        if let Some(host) = host {
            host.send(json!({"type":"dismissCodeLenses","session": self.id}));
        }
    }
}

// GPUI has one provider per editor. Keep the geometry independent of command
// handles and comment bodies so content updates don't invalidate text layout.
#[derive(Default, PartialEq, Eq)]
struct EditorSpacers {
    /// Rows at the very top, which the find widget lies over.
    top: usize,
    above: Option<Rc<[usize]>>,
    /// How many rows a lens needs.
    height: usize,
    below: Vec<(usize, usize)>,
}

impl EditorSpacers {
    fn in_lines(&self, lines: Range<usize>) -> Vec<Spacer> {
        // Supply buffer lines. GPUI projects them before the first or after the
        // last soft wrap, skipping folded lines until they become visible again.
        let above = self.above.as_deref().unwrap_or_default();
        // Only one of them can be above a line.
        let first = usize::from(above.contains(&0)) * self.height;
        let top = (lines.contains(&0) && self.top > 0).then(|| Spacer::above(0, self.top + first));
        let is_free = |line: usize| line > 0 || self.top == 0;
        above
            .iter()
            .filter(|&&line| lines.contains(&line) && is_free(line))
            .map(|&line| Spacer::above(line, self.height))
            .chain(top)
            .chain(
                self.below
                    .iter()
                    .filter(|&&(line, rows)| rows > 0 && lines.contains(&line))
                    .map(|&(line, rows)| Spacer::below(line, rows)),
            )
            .collect()
    }
}

impl SpacerProvider for EditorSpacers {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        self.in_lines(lines)
    }
}

/// Free rows above the first line of an editor that has no lenses.
pub(super) fn rows_on_top(top: usize) -> Option<Rc<dyn SpacerProvider>> {
    let spacers = EditorSpacers {
        top,
        ..Default::default()
    };
    (top > 0).then(|| Rc::new(spacers) as _)
}

#[cfg(feature = "smoke")]
impl Lenses {
    pub(super) fn has_title(&self, title: &str) -> bool {
        self.visible.iter().any(|s| {
            s.rows
                .values()
                .flatten()
                .any(|(_, item)| item.title == title)
        })
    }

    pub(super) fn has_part(&self, text: &str) -> bool {
        let rows = self.visible.iter().flat_map(|part| part.rows.values());
        rows.flatten().any(|(_, item)| item.title.contains(text))
    }
}

/// Lists the lenses above the line of the cursor.
pub(super) const LIST: &str = "codelens.showLensesInCurrentLine";

/// One of the lenses in that list.
#[derive(Clone)]
pub(super) struct Listed {
    pub title: String,
    session: u64,
    index: usize,
}

impl Workbench {
    pub(super) fn offers_lenses(&self) -> bool {
        self.lenses.enabled
    }

    pub(super) fn list_lenses(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::text) else {
            return;
        };
        let line = doc.editor.read(cx).cursor_position().line as usize;
        let session = self.lenses.visible.iter().find(|s| s.matches(doc));
        let listed = session.into_iter().flat_map(|session| {
            let row = session.rows.get(&line).into_iter().flatten();
            let row = row.filter(|(_, item)| !item.plain);
            row.map(|(index, item)| Listed {
                title: item.title.clone(),
                session: session.id,
                index: *index,
            })
        });
        let listed: Vec<_> = listed.collect();
        if !listed.is_empty() {
            self.pick(Picker::Lenses(listed), w, cx);
        }
    }

    pub(super) fn run_listed_lens(&mut self, lens: &Listed) {
        self.send(json!({"type":"runCodeLens","session":lens.session,"index":lens.index}));
    }

    pub(super) fn refresh_lenses(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.lenses.enabled = enabled;
        for session in &mut self.lenses.visible {
            session.dismiss(self.host.as_ref());
            session.outdated = true;
        }
        // Otherwise `sync_lenses` asks again. Until then their rows stay free,
        // or the text would jump.
        if !enabled {
            self.lenses.visible.clear();
        }
        cx.notify();
    }

    // Reconcile against the visible groups so changes to path, mode, text,
    // editor identity and split layout all go through one invalidation path.
    pub(super) fn sync_lenses(&mut self, cx: &mut Context<Self>) {
        if !self.lenses.enabled || self.host.is_none() {
            return;
        }
        let own = (self.shown_texts()).filter(|doc| self.fit_of(&doc.editor).is_none());
        // Other editors of a text have the same lenses, also if its own one is
        // behind another tab.
        let views = self.shown_views().map(|(doc, _)| doc);
        let own = own.chain(views).chain(self.shown_twin_texts());
        let compared = self.compared_with_lenses().map(|doc| (doc, true));
        let texts = compared.chain(own.map(|doc| (doc, false)));
        // An editor and a comparison can show the same text.
        let mut seen = HashSet::new();
        let texts = texts.filter(|(doc, _)| {
            doc.key().is_some() && !doc.large && seen.insert(doc.editor.entity_id())
        });
        let (known, new): (Vec<_>, Vec<_>) =
            texts.partition(|text| self.lenses.visible.iter().any(|s| s.serves(text)));
        let kept: Vec<_> = (self.lenses.visible.iter())
            .map(|session| known.iter().any(|text| session.serves(text)))
            .collect();
        let new: Vec<_> = new
            .into_iter()
            .filter_map(|(doc, compared)| {
                let (editor, path) = (doc.editor.clone(), doc.key()?.to_owned());
                // The rows stay free until the answer, or the text would jump
                // while someone types, or as the editor of a comparison goes
                // to the other side.
                let last = &self.lenses.visible;
                let lines = (last.iter().find(|s| s.editor == editor))
                    .or_else(|| last.iter().find(|s| s.path == path))
                    .and_then(|s| s.lines.clone());
                let language = doc.language().to_owned();
                Some((editor, doc.version, path, language, compared, lines))
            })
            .collect();
        let mut kept = kept.into_iter();
        self.lenses.visible.retain(|session| {
            if kept.next() == Some(true) {
                return true;
            }
            session.dismiss(self.host.as_ref());
            false
        });
        for (editor, version, path, language, compared, lines) in new {
            self.lenses.sequence += 1;
            let id = self.lenses.sequence;
            let timer = cx.spawn(async move |owner, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let _ = owner.update(cx, |wb, _| {
                    if let Some(s) = wb.lenses.visible.iter().find(|s| s.id == id) {
                        wb.send(json!({
                            "type": "codeLenses", "session":id, "path":s.path, "version":s.version,
                            "compared":s.compared,
                        }));
                    }
                });
            });
            self.lenses.visible.push(Session {
                id,
                editor,
                version,
                path,
                language,
                compared,
                outdated: false,
                rows: Default::default(),
                lines,
                answered: false,
                _timer: timer,
            });
        }
    }

    pub(super) fn receive_lenses(
        &mut self,
        id: u64,
        path: &Path,
        version: u64,
        items: Vec<host::CodeLens>,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self
            .lenses
            .visible
            .iter_mut()
            .find(|s| s.id == id && s.path == path && s.version == version && !s.outdated)
        else {
            return;
        };
        let count = s.editor.read(cx).text().lines_len();
        let mut rows = LensRows::new();
        for (index, item) in items.into_iter().enumerate() {
            if item.line < count {
                rows.entry(item.line).or_default().push((index, item));
            }
        }
        s.lines = (!rows.is_empty()).then(|| rows.keys().copied().collect());
        s.rows = Rc::new(rows);
        s.answered = true;
        cx.notify();
    }

    // Reconcile even without a lens provider. Comments can outlive a lens
    // session, and each linked view has its own wrap, fold and scroll state.
    pub(super) fn sync_editor_spacers(&mut self, cx: &mut Context<Self>) {
        self.prune_insets(cx);
        let mut previous = std::mem::take(&mut self.lenses.spacers);
        // The editors with the texts that others show.
        let views = self.linked_views().map(|view| (&view.editor, &view.owner));
        let twins = self.twin_texts().map(|(owner, doc)| (&doc.editor, owner));
        let sources = views.chain(twins);
        let sources = sources.map(|(editor, owner)| (editor.entity_id(), owner.entity_id()));
        let sources = HashMap::<_, _>::from_iter(sources);
        for group in 0..self.groups.len() {
            if self.groups.hides(group) {
                continue;
            }
            let selected = self.groups.selected(group);
            let Some(tab) = selected.and_then(|ix| self.tabs.get(ix)) else {
                continue;
            };
            let other = selected.and_then(|ix| self.other_half(ix));
            let other = other.map(|(editor, ..)| editor.clone());
            let editors: Vec<_> = match tab {
                // The texts of a merge have rows of their own.
                Tab::Doc(doc) if self.merge_for(doc).is_some() => continue,
                Tab::Doc(doc) => vec![doc.editor.clone()],
                Tab::Linked(view) => vec![view.editor.clone()],
                Tab::Virtual(doc) => vec![doc.editor.clone()],
                Tab::Search(page) => vec![page.doc.editor.clone()],
                Tab::Notebook(book) | Tab::Twin(book) => {
                    book.near_texts().map(|doc| doc.editor.clone()).collect()
                }
                _ => continue,
            };
            for editor in editors.into_iter().chain(other) {
                let source = sources.get(&editor.entity_id()).copied();
                self.sync_spacers_of(editor, source, &mut previous, cx);
            }
        }
        // Editors hidden by a tab/group switch or left without any rows.
        for (editor, old) in previous {
            finder::make_room(&editor, old.top, 0, cx);
            editor.update(cx, |state, cx| state.set_spacer_provider(None, cx));
        }
    }

    fn sync_spacers_of(
        &mut self,
        editor: Entity<EditorState>,
        source: Option<EntityId>,
        previous: &mut HashMap<Entity<EditorState>, Rc<EditorSpacers>>,
        cx: &mut Context<Self>,
    ) {
        let source = source.unwrap_or(editor.entity_id());
        let session = (self.lenses.visible.iter())
            .find(|s| s.editor.entity_id() == source)
            .filter(|session| self.shows_lenses(session));
        let above = session.and_then(|s| s.lines.clone());
        let height = session.map_or(1, |s| self.lens_height(Some(&s.path), &s.language, cx));
        let below = self.editor_gaps(&editor, cx);
        let finder = finder::of(editor.entity_id(), cx);
        let top = finder.map_or(0, |finder| finder.read(cx).rows_above(cx));
        if top == 0 && above.is_none() && below.is_empty() {
            return;
        }
        let layout = EditorSpacers {
            top,
            above,
            height,
            below,
        };
        let provider = match previous.remove(&editor) {
            Some(old) if *old == layout => old,
            old => {
                finder::make_room(&editor, old.map_or(0, |old| old.top), top, cx);
                let provider = Rc::new(layout);
                editor.update(cx, |state, cx| {
                    state.set_spacer_provider(Some(provider.clone()), cx);
                });
                provider
            }
        };
        self.lenses.spacers.insert(editor, provider);
    }

    /// How many rows an editor has besides those of its text.
    pub(super) fn spacer_rows(&self, editor: &Entity<EditorState>) -> usize {
        self.lenses.spacers.get(editor).map_or(0, |rows| {
            let above = rows.above.as_ref().map_or(0, |lines| lines.len());
            rows.top + above * rows.height + rows.below.iter().map(|(_, rows)| rows).sum::<usize>()
        })
    }

    /// How many rows of an editor its lenses need.
    fn lens_height(&self, path: Option<&Path>, language: &str, cx: &App) -> usize {
        let metrics = self.metrics(path, language);
        let (_, size) = self.settings.lens_font(path, language, metrics.font, cx);
        ((size * 1.1 / metrics.height).ceil() as usize).max(1)
    }

    fn lens_session(&self, doc: &Document) -> Option<&Session> {
        self.lenses.visible.iter().find(|s| s.matches(doc))
    }

    /// The number of the session and the lenses of a text on the screen.
    pub(super) fn lenses_of(&self, doc: &Document) -> Option<(u64, Rc<LensRows>)> {
        let session = self.lens_session(doc)?;
        (!session.rows.is_empty()).then(|| (session.id, session.rows.clone()))
    }

    /// The lines of a compared text that have lenses above them. Its last ones
    /// stay until there is an answer. Its text can be missing for a moment as
    /// the editor of the comparison goes to the other side.
    pub(super) fn compared_lens_lines(
        &self,
        doc: Option<&Document>,
        last: Option<Rc<[usize]>>,
    ) -> Option<Rc<[usize]>> {
        if !self.lenses.enabled || self.host.is_none() {
            return None;
        }
        let session = doc.and_then(|doc| self.lens_session(doc));
        match session.filter(|session| session.answered) {
            Some(session) => session.lines.clone(),
            None => last,
        }
    }

    /// Whether an editor outside of comparisons has the lenses of its text.
    fn shows_lenses(&self, session: &Session) -> bool {
        let is_on = || {
            let path = Some(session.path.as_path());
            let own = (self.settings).at(path, "editor.codeLens", &session.language);
            own.as_bool() != Some(false)
        };
        !session.compared || is_on()
    }

    pub(super) fn lens_layer(
        &self,
        editor: &Entity<EditorState>,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (id, rows) = self.lenses_of(doc)?;
        let owner = cx.weak_entity();
        let (path, language) = (doc.place(), doc.language());
        let fit = self.fit_of(editor);
        let own_size = |fit: &diff::right::Fit| fit.size;
        let editor_size =
            (fit.as_ref()).map_or_else(|| self.metrics(path, language).font, own_size);
        let (mut font, mut text_size) = (self.settings).lens_font(path, language, editor_size, cx);
        let rows_needed = match fit {
            // They have one row there, which is as high as the others, and look
            // like those of the other side.
            Some(fit) if fit.lenses => {
                font = font.or(Some(fit.font));
                text_size = text_size.min((fit.line / 1.1).floor());
                1.
            }
            Some(_) => return None,
            None if !self.shows_lenses(self.lens_session(doc)?) => return None,
            None => self.lens_height(path, language, cx) as f32,
        };
        let editor = editor.clone();
        // The canvas follows Editor in prepaint order. Read this frame's
        // row geometry after wrapping, folding and scrolling have been applied.
        Some(
            canvas(
                move |_, window, cx| {
                    let state = editor.read(cx);
                    let colors = theme::palette(cx);
                    let bounds = state.input_bounds();
                    let Some(height) = state.line_height() else {
                        return vec![];
                    };
                    let height = height * rows_needed;
                    let mut elements = Vec::new();
                    for (&line, actions) in rows.iter() {
                        let Some(row) = state.row_bounds(line) else {
                            continue;
                        };
                        let y = row.top() - height;
                        if y + height <= bounds.top() || y >= bounds.bottom() {
                            continue;
                        }
                        let text = state.text();
                        let indent = text
                            .slice_line(line)
                            .chars()
                            .take(256)
                            .take_while(|ch| matches!(ch, ' ' | '\t'))
                            .count();
                        let offset = text.line_start_offset(line) + indent;
                        let Some(start) = state.range_to_bounds(&(offset..offset)) else {
                            continue;
                        };
                        let left = bounds.left() + state.line_number_width();
                        let x = start.left().max(left);
                        let width = bounds.right() - x - px(12.);
                        if width <= px(0.) {
                            continue;
                        }
                        elements.push((x, y, width, height, actions));
                    }
                    elements
                        .into_iter()
                        .map(|(x, y, width, height, actions)| {
                            let row = lens_row(&owner, id, actions, width, colors)
                                .text_size(px(text_size))
                                .when_some(font.clone(), |row, font| row.font(font))
                                .line_height(height)
                                .w(width)
                                .h(height)
                                .overflow_hidden();
                            let mut layer = row.into_any_element();
                            layer.prepaint_as_root(
                                point(x, y),
                                size(width, height).map(AvailableSpace::Definite),
                                window,
                                cx,
                            );
                            layer
                        })
                        .collect()
                },
                |_, elements: Vec<AnyElement>, window, cx| {
                    for mut layer in elements {
                        layer.paint(window, cx);
                    }
                },
            )
            .absolute()
            .size_full(),
        )
    }
}

/// The lenses above one line, beside each other.
pub(super) fn lens_row(
    owner: &gpui::WeakEntity<Workbench>,
    id: u64,
    actions: &[(usize, host::CodeLens)],
    width: gpui::Pixels,
    colors: theme::Palette,
) -> gpui::Div {
    let row = div().flex().items_center().gap(px(6.));
    let mut row = row.text_color(rgb(colors.dim));
    for (i, (index, item)) in actions.iter().enumerate() {
        if i > 0 {
            row = row.child(div().child("|").opacity(0.5));
        }
        let action = lens_action(owner.clone(), id, *index, item, width, colors.link);
        row = row.child(action);
    }
    row
}

fn lens_action(
    owner: gpui::WeakEntity<Workbench>,
    id: u64,
    index: usize,
    item: &host::CodeLens,
    width: gpui::Pixels,
    link: u32,
) -> impl IntoElement + use<> {
    let role = if item.plain {
        Role::Label
    } else {
        Role::Button
    };
    let lens = div()
        .id(SharedString::from(format!("lens-{id}-{index}")))
        .named(role, item.title.clone())
        .flex_shrink_0()
        .max_w(width)
        .truncate()
        .child(item.title.clone())
        .when_some(item.tooltip.clone(), |s, t| {
            s.tooltip(move |w, cx| Tooltip::new(t.clone()).build(w, cx))
                .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
        });
    if item.plain {
        return lens;
    }
    lens.cursor_pointer()
        .hover(move |s| s.text_color(rgb(link)).underline())
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(move |_, w, cx| {
            let _ = owner.update(cx, |wb, cx| {
                let Some(s) = wb.lenses.visible.iter().find(|s| s.id == id) else {
                    return;
                };
                let Some(ix) = wb.key_index(&s.path) else {
                    return;
                };
                if !wb.text_at(&s.path).is_some_and(|d| s.matches(d)) {
                    return;
                }
                // Another view of the same text can have the focus.
                let front = wb.tabs.get(wb.active).and_then(|_| wb.text_of(wb.active));
                if wb.active != ix && !front.is_some_and(|doc| s.matches(doc)) {
                    wb.activate(ix, w, cx);
                }
                wb.send(json!({"type":"runCodeLens","session":id,"index":index}));
            });
            cx.stop_propagation();
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lenses_and_comment_blocks_can_share_a_line_and_refresh_independently() {
        let mut layout = EditorSpacers {
            top: 0,
            above: Some(Rc::from([1, 2, 3])),
            height: 1,
            below: vec![(0, 4), (1, 6), (2, 0), (3, 2)],
        };
        assert_eq!(
            layout.in_lines(1..3),
            [
                Spacer::above(1, 1),
                Spacer::above(2, 1),
                Spacer::below(1, 6)
            ]
        );
        layout.above = None;
        assert_eq!(layout.in_lines(1..3), [Spacer::below(1, 6)]);
        layout.above = Some(Rc::from([1]));
        layout.below.clear();
        layout.height = 2;
        assert_eq!(layout.in_lines(0..2), [Spacer::above(1, 2)]);
        assert!(layout.in_lines(0..1).is_empty());
        // The find widget needs rows above the first line.
        layout.top = 3;
        assert_eq!(layout.in_lines(0..1), [Spacer::above(0, 3)]);
        layout.above = Some(Rc::from([0, 1]));
        assert_eq!(
            layout.in_lines(0..2),
            [Spacer::above(1, 2), Spacer::above(0, 5)]
        );
    }
}
