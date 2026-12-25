//! An inset occupies rows in an existing source editor, never its own tab.
//! Its native browser survives scrolling and folds but is owned by the
//! particular visible TextEditor (including linked copies of a single file).
use super::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, EntityId, canvas, div, point, px, size,
};
use gpui_kit::component::input::{EditorMode, InputModeKind, RopeExt};
use host::insets::{Request, View};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Text(EntityId),
    Modified { tab: u64, version: u64 },
}

struct Inset {
    view: View,
    editor: Target,
    panel: Panel,
    _focus: gpui::Subscription,
}

#[derive(Default)]
pub(super) struct Insets {
    items: BTreeMap<u64, Inset>,
    #[cfg(feature = "smoke")]
    painted: std::rc::Rc<std::cell::Cell<usize>>,
}

struct Placement {
    handle: u64,
    line: usize,
    offset: usize,
    height: usize,
}

struct Layout {
    gaps: Vec<(usize, usize)>,
    placements: Vec<Placement>,
}

fn arrange(
    comments: Vec<(usize, usize)>,
    insets: impl Iterator<Item = (u64, usize, usize)>,
) -> Layout {
    let mut gaps = BTreeMap::from_iter(comments);
    let mut placements = Vec::new();
    for (handle, line, height) in insets {
        let offset = gaps.entry(line).or_default();
        placements.push(Placement {
            handle,
            line,
            offset: *offset,
            height,
        });
        *offset += height;
    }
    Layout {
        gaps: gaps.into_iter().collect(),
        placements,
    }
}

impl Insets {
    #[cfg(feature = "smoke")]
    pub(super) fn counts(&self) -> (usize, usize) {
        (self.items.len(), self.painted.get())
    }

    fn layout(&self, editor: EntityId, comments: Vec<(usize, usize)>) -> Layout {
        if self.items.is_empty() {
            return Layout {
                gaps: comments,
                placements: vec![],
            };
        }
        arrange(
            comments,
            self.items
                .values()
                .filter(|inset| inset.editor == Target::Text(editor))
                .map(|inset| (inset.view.handle, inset.view.line, inset.view.height)),
        )
    }

    pub(super) fn comparison(
        &self,
        tab: u64,
        version: u64,
    ) -> impl Iterator<Item = (u64, usize, usize)> {
        self.items
            .values()
            .filter(move |item| item.editor == Target::Modified { tab, version })
            .map(|item| (item.view.handle, item.view.line, item.view.height))
    }

    pub(super) fn pages(&mut self) -> impl Iterator<Item = &mut Panel> {
        self.items.values_mut().map(|inset| &mut inset.panel)
    }
}

/// Mouse input can go straight to the native browser, bypassing the editor's
/// own listeners. Focus the correct split without moving it.
fn follow(
    app: gpui::WeakEntity<Workbench>,
    (handle, generation): (u64, u64),
    panel: &Panel,
    w: &mut Window,
    cx: &mut App,
) -> gpui::Subscription {
    let focus = panel.focus_handle(cx);
    auxiliary::webs::used(app, focus, w, cx, move |app, page, w, cx| {
        let Some(item) = app.insets.items.get(&handle) else {
            return;
        };
        if item.view.generation != generation
            || app.inset_editor(&item.view, cx) != Some(item.editor)
        {
            return;
        }
        let index = app.inset_tab(item);
        if app.picker.is_some() {
            app.dismiss(w, cx);
            w.focus(page, cx);
        }
        if let Some(index) = index
            && index != app.active
            && app.groups.visible(index)
        {
            app.activate(index, w, cx);
            w.focus(page, cx);
        }
    })
}

impl Workbench {
    fn inset_tab(&self, inset: &Inset) -> Option<usize> {
        let id = &inset.view.tab_id;
        self.tabs.iter().position(|tab| tab.tab_id() == *id)
    }

    /// Lists and hovers in a window leave out what is below them.
    #[cfg(windows)]
    pub(super) fn cover_insets(&self, bounds: Bounds<gpui::Pixels>, w: &Window) {
        let here = self.number_of(w).unwrap_or(groups::MAIN);
        for inset in self.insets.items.values() {
            let ix = self.inset_tab(inset);
            if ix.is_some_and(|ix| self.window_of_tab(ix) == here) {
                inset.panel.exclude_overlay(bounds);
            }
        }
    }

    /// Bring the insets into the windows that show their editors.
    #[cfg(any(target_os = "macos", windows))]
    pub(super) fn settle_insets(&mut self, cx: &mut Context<Self>) {
        let app = cx.weak_entity();
        let handles: Vec<_> = self.insets.items.keys().copied().collect();
        for handle in handles {
            let ix = self.inset_tab(&self.insets.items[&handle]);
            let window = ix.map(|ix| self.window_of_tab(ix));
            let window = window.and_then(|window| self.handle_of(window, cx.entity_id()));
            let (Some(window), Some(inset)) = (window, self.insets.items.get_mut(&handle)) else {
                continue;
            };
            let _ = window.update(cx, |_, w, cx| {
                if matches!(inset.panel.enter(w, cx), Ok(true)) {
                    let id = (handle, inset.view.generation);
                    inset._focus = follow(app.clone(), id, &inset.panel, w, cx);
                }
            });
        }
    }

    fn inset_editor(&self, view: &View, cx: &App) -> Option<Target> {
        let (ix, tab) = self
            .tabs
            .iter()
            .enumerate()
            .find(|(_, tab)| tab.tab_id() == view.tab_id)?;
        if !self.groups.visible(ix) {
            return None;
        }
        if let Tab::Diff(diff, id) = tab {
            return diff.accepts_inset(view).then_some(Target::Modified {
                tab: *id,
                version: diff.version,
            });
        }
        if view.diff_version.is_some() {
            return None;
        }
        let matches = match tab {
            Tab::Doc(doc) => view.path.is_some() && view.path.as_deref() == doc.key(),
            Tab::Linked(doc) => view.path.is_some() && view.path == doc.key,
            Tab::Virtual(doc) => view.uri.as_ref() == Some(&doc.uri),
            _ => false,
        };
        let editor = tab.editor()?;
        (matches && view.line < editor.read(cx).text().lines_len())
            .then_some(Target::Text(editor.entity_id()))
    }

    fn reject_inset(&mut self, handle: u64, generation: u64) {
        if self
            .insets
            .items
            .get(&handle)
            .is_some_and(|item| item.view.generation > generation)
        {
            return;
        }
        self.insets.items.remove(&handle);
        self.send(
            json!({"type":"editorInset","event":"dispose","handle":handle,"generation":generation}),
        );
    }

    pub(super) fn prune_insets(&mut self, cx: &App) {
        let expired = self
            .insets
            .items
            .values()
            .filter(|item| self.inset_editor(&item.view, cx) != Some(item.editor))
            .map(|item| (item.view.handle, item.view.generation))
            .collect::<Vec<_>>();
        for (handle, generation) in expired {
            self.reject_inset(handle, generation);
        }
    }

    fn open_inset(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let (handle, generation) = (view.handle, view.generation);
        let Some(editor) = self.inset_editor(&view, cx) else {
            self.reject_inset(handle, generation);
            return Ok(());
        };
        if !(1..=4096).contains(&view.height)
            || (self.insets.items.len() >= 128 && !self.insets.items.contains_key(&handle))
        {
            self.reject_inset(handle, generation);
            return Ok(());
        }
        if let Some(item) = self.insets.items.get_mut(&handle) {
            if item.view.generation > generation {
                return Ok(());
            }
            if item.editor == editor
                && item.view.generation == generation
                && item.view.enable_scripts == view.enable_scripts
                && item.view.roots == view.roots
            {
                if item.view.html != view.html {
                    item.panel.set_html(&view.html)?;
                }
                item.view = view;
                return Ok(());
            }
        }
        let Some(host) = &self.host else {
            return Ok(());
        };
        let sender = host.sender.clone();
        let panel = Panel::new(
            window,
            cx,
            &view.html,
            view.enable_scripts,
            view.roots.clone(),
            move |message| {
                let _ = sender.send(json!({"type":"editorInset","event":"message","handle":handle,"generation":generation,"message":message}));
            },
        )?;
        Self::watch_panel_activity(&panel, cx);
        let app = cx.weak_entity();
        let _focus = follow(app, (handle, generation), &panel, window, cx);
        self.insets.items.insert(
            handle,
            Inset {
                view,
                editor,
                panel,
                _focus,
            },
        );
        Ok(())
    }

    pub(super) fn handle_inset(
        &mut self,
        request: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        match request {
            Request::Open(view) => {
                let (handle, generation) = (view.handle, view.generation);
                if let Err(error) = self.open_inset(view, window, cx) {
                    self.reject_inset(handle, generation);
                    return Err(error);
                }
            }
            Request::Dispose { handle } => {
                self.insets.items.remove(&handle);
            }
            Request::Post {
                request_id,
                handle,
                generation,
                message,
            } => {
                let delivered = self.insets.items.get(&handle).is_some_and(|item| {
                    item.view.generation == generation
                        && item.view.enable_scripts
                        && self.inset_editor(&item.view, cx) == Some(item.editor)
                        && item.panel.post_message(&message).is_ok()
                });
                self.reply(request_id, true, json!(delivered));
            }
        }
        Ok(())
    }

    pub(super) fn editor_gaps(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Vec<(usize, usize)> {
        let mut gaps = self
            .insets
            .layout(editor.entity_id(), self.comment_blocks(editor, cx))
            .gaps;
        let below = [
            self.quick_diff_rows(editor),
            self.peek_rows(editor, cx),
            self.exception_rows(editor),
            self.point_widget_rows(editor, cx),
            self.next_edit_rows(editor, cx),
        ];
        for (line, rows) in below.into_iter().flatten() {
            match gaps.binary_search_by_key(&line, |gap| gap.0) {
                Ok(ix) => gaps[ix].1 += rows,
                Err(ix) => gaps.insert(ix, (line, rows)),
            }
        }
        gaps
    }

    /// The rows of comments and of extensions below a line. The comparison of
    /// changed lines, the peek view, an exception and the widget for a breakpoint
    /// come after them.
    pub(super) fn rows_below(&self, editor: &Entity<EditorState>, line: usize, cx: &App) -> usize {
        self.insets
            .layout(editor.entity_id(), self.comment_blocks(editor, cx))
            .gaps
            .iter()
            .find(|gap| gap.0 == line)
            .map_or(0, |gap| gap.1)
    }

    pub(super) fn inset_layer(&self, editor: &Entity<EditorState>, cx: &App) -> Option<AnyElement> {
        if self.insets.items.is_empty() {
            return None;
        }
        let rows = self
            .insets
            .layout(editor.entity_id(), self.comment_blocks(editor, cx))
            .placements;
        if rows.is_empty() {
            return None;
        }
        let state = editor.read(cx);
        let ghost = if EditorMode::has_inline_completion(state) {
            self.inline
                .preview(editor.entity_id(), state.cursor())
                .map(|text| {
                    (
                        Pos::at(state.text(), state.cursor()).line,
                        text.matches('\n').count(),
                    )
                })
        } else {
            None
        };
        let editor = editor.clone();
        self.insets.overlay(
            rows.into_iter().map(|row| (row.handle, row)),
            move |_, row, cx| {
                let state = editor.read(cx);
                let viewport = state.input_bounds();
                let h = state.line_height()?;
                let x = viewport.left() + state.line_number_width();
                let width = viewport.right() - x - px(12.);
                let line = state.row_bounds(row.line)?;
                let extra = ghost
                    .filter(|(line, _)| *line == row.line)
                    .map_or(0, |(_, n)| n);
                let y = line.bottom() + h * (row.offset + extra) as f32;
                Some((
                    viewport,
                    Bounds::new(point(x, y), size(width, h * row.height as f32)),
                ))
            },
        )
    }
}

type Rect = Bounds<gpui::Pixels>;

impl Insets {
    // Prepaint after the underlying editor has measured its current scroll
    // offset. Both the native view and its hitbox use the same content mask.
    pub(super) fn overlay<R: 'static>(
        &self,
        rows: impl Iterator<Item = (u64, R)>,
        geometry: impl Fn(Rect, R, &App) -> Option<(Rect, Rect)> + 'static,
    ) -> Option<AnyElement> {
        let browser_rows = rows
            .map(|(handle, row)| {
                let panel = &self.items[&handle].panel;
                #[cfg(windows)]
                let browser = panel.inset_element();
                #[cfg(not(windows))]
                let browser = panel.element();
                (row, browser)
            })
            .collect::<Vec<_>>();
        if browser_rows.is_empty() {
            return None;
        }
        #[cfg(feature = "smoke")]
        let painted = self.painted.clone();
        Some(
            canvas(
                move |bounds, window, cx| {
                    let mut layers = Vec::new();
                    for (row, browser) in browser_rows {
                        let Some((viewport, rect)) = geometry(bounds, row, cx) else {
                            continue;
                        };
                        if rect.size.width <= px(0.) || rect.intersect(&viewport).is_empty() {
                            continue;
                        }
                        let mask = ContentMask { bounds: viewport };
                        let mut layer = div()
                            .w(rect.size.width)
                            .h(rect.size.height)
                            .overflow_hidden()
                            .child(browser)
                            .into_any_element();
                        window.with_content_mask(Some(mask), |window| {
                            layer.prepaint_as_root(
                                rect.origin,
                                rect.size.map(AvailableSpace::Definite),
                                window,
                                cx,
                            );
                        });
                        layers.push((mask, layer));
                    }
                    layers
                },
                move |_, layers, window, cx| {
                    #[cfg(feature = "smoke")]
                    painted.set(layers.len());
                    for (mask, mut layer) in layers {
                        window.with_content_mask(Some(mask), |window| layer.paint(window, cx));
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_insets_share_one_gap_below_existing_review_rows() {
        let plan = arrange(
            vec![(1, 3), (5, 4)],
            [(0, 5, 2), (1, 3, 6), (2, 5, 3)].into_iter(),
        );
        assert_eq!(plan.gaps, [(1, 3), (3, 6), (5, 9)]);
        assert_eq!(
            plan.placements
                .iter()
                .map(|p| (p.handle, p.line, p.offset, p.height))
                .collect::<Vec<_>>(),
            [(0, 5, 4, 2), (1, 3, 0, 6), (2, 5, 6, 3)]
        );
    }

    #[test]
    fn inset_messages_use_typed_tab_handles_and_one_way_disposal() {
        let event = |value| serde_json::from_value::<host::Event>(value).unwrap();
        let create = json!({"type":"editorInset","op":"open","handle":7,"generation":2,"tabId":"text:3",
            "path":"file","line":0,"height":5,"enableScripts":false,"roots":[],"html":"<b>Example</b>"});
        let host::Event::EditorInset(request) = event(create) else {
            panic!("wrong event")
        };
        assert!(matches!(
            *request,
            Request::Open(View {
                handle: 7,
                generation: 2,
                line: 0,
                height: 5,
                ..
            })
        ));
        let host::Event::EditorInset(request) =
            event(json!({"type":"editorInset","op":"post","requestId":18,
            "handle":7,"generation":2,"message":true}))
        else {
            panic!("wrong event")
        };
        assert!(matches!(
            *request,
            Request::Post {
                request_id: 18,
                handle: 7,
                ..
            }
        ));
        let host::Event::EditorInset(request) =
            event(json!({"type":"editorInset","op":"dispose","handle":7}))
        else {
            panic!("wrong event")
        };
        assert!(matches!(*request, Request::Dispose { handle: 7 }));
    }
}
