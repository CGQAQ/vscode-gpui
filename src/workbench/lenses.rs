//! Keep the typed command arguments in the host. Each native click identifies
//! just one lens in the current version of one visible editor.
use super::*;
use gpui::{AnyElement, App, AvailableSpace, MouseButton, canvas, div, point, px, rgb, size};
use gpui_kit::component::{
    input::{RopeExt, Spacer, SpacerProvider},
    tooltip::Tooltip,
};
use std::{ops::Range, rc::Rc};

#[derive(Default)]
pub(super) struct Lenses {
    enabled: bool,
    sequence: u64,
    visible: Vec<Session>,
}

struct Session {
    id: u64,
    path: PathBuf,
    version: u64,
    language: String,
    editor: Entity<EditorState>,
    _timer: Task<()>,
    rows: Rc<Rows>,
}

impl Session {
    fn matches(&self, doc: &Document) -> bool {
        self.editor == doc.editor
            && self.version == doc.version
            && self.language == doc.language()
            && Some(&self.path) == doc.path.as_ref()
    }

    fn clear(&self, host: Option<&Host>, cx: &mut App) {
        if let Some(host) = host {
            host.send(json!({"type":"dismissCodeLenses","session": self.id}));
        }
        if !self.rows.0.is_empty() {
            self.editor
                .update(cx, |s, cx| s.set_spacer_provider(None, cx));
        }
    }
}

#[derive(Default)]
struct Rows(BTreeMap<usize, Vec<(usize, host::CodeLens)>>);

impl SpacerProvider for Rows {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        self.0
            .range(lines)
            .map(|(&line, _)| Spacer::above(line, 1))
            .collect()
    }
}

#[cfg(feature = "smoke")]
impl Lenses {
    pub(super) fn has_title(&self, title: &str) -> bool {
        self.visible.iter().any(|s| {
            s.rows
                .0
                .values()
                .flatten()
                .any(|(_, item)| item.title == title)
        })
    }
}

impl Workbench {
    pub(super) fn refresh_lenses(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.lenses.enabled = enabled;
        for session in self.lenses.visible.drain(..) {
            session.clear(self.host.as_ref(), cx);
        }
        cx.notify();
    }

    // Reconcile against the visible groups so changes to path, mode, text,
    // editor identity and split layout all go through one invalidation path.
    pub(super) fn sync_lenses(&mut self, cx: &mut Context<Self>) {
        if !self.lenses.enabled || self.host.is_none() {
            return;
        }
        let docs: Vec<_> = (0..self.groups.len())
            .map(|group| {
                let index = self.groups.selected(group)?;
                let Tab::Doc(doc) = self.tabs.get(index)? else {
                    return None;
                };
                doc.path.as_ref()?;
                Some(doc.as_ref())
            })
            .collect();
        self.lenses.visible.retain(|session| {
            if docs.iter().flatten().any(|doc| session.matches(doc)) {
                return true;
            }
            session.clear(self.host.as_ref(), cx);
            false
        });
        for doc in docs.into_iter().flatten() {
            if self.lenses.visible.iter().any(|s| s.matches(doc)) {
                continue;
            }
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
                        }));
                    }
                });
            });
            self.lenses.visible.push(Session {
                id,
                editor: doc.editor.clone(),
                version: doc.version,
                path: doc.path.clone().unwrap(),
                language: doc.language().to_owned(),
                rows: Default::default(),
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
            .find(|s| s.id == id && s.path == path && s.version == version)
        else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let count = s.editor.read(cx).text().lines_len();
        let mut rows = Rows::default();
        for (index, item) in items.into_iter().enumerate() {
            if item.line < count {
                rows.0.entry(item.line).or_default().push((index, item));
            }
        }
        s.rows = Rc::new(rows);
        s.editor.update(cx, |state, cx| {
            state.set_spacer_provider(Some(s.rows.clone()), cx)
        });
        cx.notify();
    }

    pub(super) fn lens_layer(
        &self,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let session = self
            .lenses
            .visible
            .iter()
            .find(|s| s.matches(doc) && !s.rows.0.is_empty())?;
        let id = session.id;
        let rows = session.rows.clone();
        let editor = doc.editor.clone();
        let owner = cx.weak_entity();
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
                    let mut elements = Vec::new();
                    for (&line, actions) in &rows.0 {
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
                            let mut row = div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(11.))
                                .line_height(height)
                                .text_color(rgb(colors.dim))
                                .w(width)
                                .h(height)
                                .overflow_hidden();
                            for (i, (index, item)) in actions.iter().enumerate() {
                                if i > 0 {
                                    row = row.child(div().child("|").opacity(0.5));
                                }
                                row = row.child(lens_action(
                                    owner.clone(),
                                    id,
                                    *index,
                                    item,
                                    width,
                                    colors.link,
                                ));
                            }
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

fn lens_action(
    owner: gpui::WeakEntity<Workbench>,
    id: u64,
    index: usize,
    item: &host::CodeLens,
    width: gpui::Pixels,
    link: u32,
) -> impl IntoElement + use<> {
    div()
        .id(SharedString::from(format!("lens-{id}-{index}")))
        .flex_shrink_0()
        .max_w(width)
        .truncate()
        .cursor_pointer()
        .hover(move |s| s.text_color(rgb(link)).underline())
        .child(item.title.clone())
        .when_some(item.tooltip.clone(), |s, t| {
            s.tooltip(move |w, cx| Tooltip::new(t.clone()).build(w, cx))
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(move |_, w, cx| {
            let _ = owner.update(cx, |wb, cx| {
                let Some(s) = wb.lenses.visible.iter().find(|s| s.id == id) else {
                    return;
                };
                let Some(ix) = wb.index(&s.path) else {
                    return;
                };
                if !wb.tabs[ix].doc().is_some_and(|d| s.matches(d)) {
                    return;
                }
                if wb.active != ix {
                    wb.activate(ix, false, w, cx);
                }
                wb.send(json!({"type":"runCodeLens","session":id,"index":index}));
            });
            cx.stop_propagation();
        })
}
