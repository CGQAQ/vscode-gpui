//! Draws the editor playground: short texts, each with a piece of code.
use super::walkthroughs_view::{link, show_step};
use super::*;
use crate::workbench::{
    playground::{CONTEXT, Page, SECTIONS, Section, TITLE, words},
    virtual_editor::ProviderTab,
};
use gpui::Focusable;

/// Longer lines are hard to read.
const WIDEST: f32 = 900.;
/// Each piece of code has room for at least this many lines.
const LINES: usize = 4;

impl Workbench {
    /// The page of a tab. `text` is the editor of the tab with all that
    /// belongs to one, for the current piece of code.
    pub(super) fn playground_view(
        &self,
        doc: &ProviderTab,
        page: &Page,
        text: Div,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let mut text = Some(text);
        let mut contents = col().gap(px(4.));
        for (n, section) in SECTIONS.iter().enumerate() {
            let scroll = page.scroll.clone();
            let name = link(("playground-to", n), section.title, cx).on_click(cx.listener(
                move |_, _, _, cx| {
                    scroll.scroll_to_top_of_item(n + 1);
                    cx.notify();
                },
            ));
            contents = contents.child(
                row()
                    .gap(px(8.))
                    .child(self.reachable(format!("playground-to-{n}"), name, cx))
                    .child(roles::said(section.about).text_color(rgb(colors.dim))),
            );
        }
        let top = col()
            .gap(px(12.))
            .max_w(px(WIDEST))
            .child(roles::title(TITLE).text_size(px(24.)).line_height(px(32.)))
            .child(roles::said(
                "Try the editor here. Change the code as you like: nothing on this page is saved.",
            ))
            .child(contents);
        let mut body = div()
            .id("playground")
            .named(Role::Group, TITLE)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&page.scroll)
            .track_focus(&page.focus)
            .when(!page.in_text.get(), |s| s.key_context(CONTEXT))
            .px(px(28.))
            .py(px(24.))
            .text_size(px(13.))
            .text_color(rgb(colors.editor_text))
            .child(top);
        for (n, section) in SECTIONS.iter().enumerate() {
            let text = (n == page.current).then(|| text.take()).flatten();
            if let Some(piece) = doc.piece(n) {
                body = body.child(self.playground_section(n, section, (piece, page), text, cx));
            }
        }
        let (focus, in_text) = (page.focus.clone(), page.in_text.clone());
        body.child(
            gpui::canvas(
                move |_, w, _| {
                    if focus.is_focused(w) && in_text.take() {
                        w.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .h(px(8.)),
        )
    }

    fn playground_section(
        &self,
        n: usize,
        section: &Section,
        (piece, page): (&ProviderTab, &Page),
        text: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let view = format!("playground-{n}");
        let mut body = col()
            .pt(px(28.))
            .gap(px(8.))
            .max_w(px(WIDEST))
            .child(roles::title(section.title).text_size(px(18.)));
        let paragraphs = words(section.text, |id| self.playground_key(id, cx));
        let glyphs = &self.empty_views.glyphs;
        for (index, line) in paragraphs.iter().enumerate() {
            body = body.child(self.empty_view_text(&view, index, line, true, glyphs, cx));
        }
        // Folded and wrapped lines count as they look.
        let rows = rows(&piece.editor, cx);
        let height = self.metrics(None, &piece.language).height * (rows + 1).max(LINES) as f32;
        let frame = col()
            .relative()
            .w_full()
            .h(px(height + 2.))
            .my(px(4.))
            .border_1()
            .border_color(rgb(colors.border))
            .child(match text {
                Some(text) => text.child(follow_cursor(piece, page)),
                None => self.waiting_piece(n, piece, cx),
            })
            .child(follow_rows(piece, rows));
        let mut tip = div().text_color(rgb(colors.dim));
        for (index, line) in words(section.tip, |id| self.playground_key(id, cx))
            .iter()
            .enumerate()
        {
            let index = paragraphs.len() + index;
            tip = tip.child(self.empty_view_text(&view, index, line, true, glyphs, cx));
        }
        body.child(frame).child(tip)
    }

    /// A piece of code that becomes the text of the tab with a click, or when
    /// it gets the keyboard.
    fn waiting_piece(&self, n: usize, piece: &ProviderTab, cx: &mut Context<Self>) -> Div {
        let (owner, focus) = (cx.weak_entity(), piece.editor.focus_handle(cx));
        let editor = self.source_editor(
            &piece.editor,
            None,
            piece.language(),
            Some(piece),
            false,
            cx,
        );
        div()
            .flex_1()
            .min_h_0()
            .pl(px(10.))
            .relative()
            .overflow_hidden()
            .capture_any_mouse_down(cx.listener(move |app, event, w, cx| {
                app.take_piece(n, w, cx);
                app.editor_mouse_down(event, w, cx);
            }))
            .child(editor)
            .child(
                gpui::canvas(
                    move |_, w, cx| {
                        if focus.is_focused(w) {
                            w.defer(cx, move |w, cx| {
                                let _ = owner.update(cx, |app, cx| app.take_piece(n, w, cx));
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute(),
            )
    }

    /// The key of a command, or its name if it has none.
    fn playground_key(&self, id: &str, cx: &gpui::App) -> String {
        if id == "click" {
            let swapped = self.settings.get("editor.multiCursorModifier", "") == "ctrlCmd";
            let mac = cx.platform_info().os == gpui::OperatingSystem::Mac;
            return match (swapped, mac) {
                (true, true) => "`⌘` and a click",
                (true, false) => "`Ctrl` and a click",
                (false, true) => "`⌥` and a click",
                (false, false) => "`Alt` and a click",
            }
            .into();
        }
        let keys = self.command_keys(id, cx);
        if !keys.is_empty() {
            return format!("`{keys}`");
        }
        let id = menus::user::canonical(id);
        let own = COMMANDS.iter().find(|entry| entry.0 == id);
        format!("the command `{}`", own.map_or(id, |entry| entry.1))
    }
}

fn rows(editor: &Entity<EditorState>, cx: &gpui::App) -> usize {
    let map = editor.read(cx).display_map();
    map.display_row_count().max(1)
}

/// Folds and the width can change the rows of a text while it is drawn.
fn follow_rows(piece: &ProviderTab, shown: usize) -> impl IntoElement + use<> {
    let editor = piece.editor.clone();
    gpui::canvas(
        move |_, w, cx| {
            if rows(&editor, cx) != shown {
                w.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
}

/// Keep the cursor in the visible part of the page while it moves.
fn follow_cursor(piece: &ProviderTab, page: &Page) -> impl IntoElement + use<> {
    let editor = piece.editor.clone();
    let (scroll, cursor) = (page.scroll.clone(), page.cursor.clone());
    let in_text = page.in_text.clone();
    gpui::canvas(
        move |_, w, cx| {
            let state = editor.read(cx);
            if state.focus_handle(cx).is_focused(w) && !in_text.replace(true) {
                w.request_animation_frame();
            }
            let at = state.cursor();
            let now = Some((editor.entity_id(), at));
            let moved = cursor.replace(now).is_some_and(|old| Some(old) != now);
            if moved
                && let Some(place) = state.range_to_bounds(&(at..at))
                && show_step(&scroll, place)
            {
                w.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
}
