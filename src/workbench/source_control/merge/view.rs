use super::{paint::Pane, sizes::Axis, *};
use crate::{
    theme,
    workbench::{
        icons,
        menus::MenuSpot,
        parts::{ByKey, holds_presses},
        view::roles::Spoken,
    },
};
use gpui::{
    ClickEvent, Div, FontWeight, Role, Stateful, canvas, div, prelude::*, px, relative, rgb, svg,
};

const CHECK_ALL: char = '\u{ebb1}';
const COMPARE_ICON: char = '\u{eafd}';
const DISCARD: char = '\u{eae2}';
const UP: char = '\u{eaa1}';
const DOWN: char = '\u{ea9a}';
const GO_TO_FILE: char = '\u{ea94}';
const HEADER: f32 = 30.;

fn row() -> Div {
    div().flex().flex_row().items_center()
}

fn col() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}

/// Run a command for the merge that a button belongs to.
fn on_command(
    key: u64,
    id: &'static str,
    cx: &mut Context<Workbench>,
) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |app, _, w, cx| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        if doc.is_some_and(|doc| doc.editor.entity_id().as_u64() == key) {
            app.merge_command(id, w, cx);
        }
    })
}

fn tool(
    key: u64,
    id: &'static str,
    title: &'static str,
    glyph: char,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    row()
        .id((id, key as usize))
        .named(Role::Button, title)
        .size(px(22.))
        .flex_shrink_0()
        .justify_center()
        .cursor_pointer()
        .rounded(px(3.))
        .hover(move |s| s.hovered(colors))
        .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
        .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
        .child(
            svg()
                .data(&icons::codicon(glyph).unwrap_or_default())
                .text_color(rgb(colors.text))
                .size(px(16.)),
        )
        .on_click(on_command(key, id, cx))
}

fn button(
    key: u64,
    id: &'static str,
    title: &'static str,
    active: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    row()
        .id((id, key as usize))
        .named(Role::Button, title)
        .aria_toggled(active.into())
        .h(px(22.))
        .px(px(8.))
        .flex_shrink_0()
        .rounded(px(3.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(rgb(colors.text))
        .when(active, |d| d.filled(colors))
        .hover(move |s| {
            s.bg(rgb(if active {
                colors.button_hover
            } else {
                colors.hover
            }))
        })
        .child(say(title))
        .on_click(on_command(key, id, cx))
}

impl MergeEditor {
    fn header(&self, title: &str, detail: &str, cx: &gpui::App) -> Div {
        let colors = theme::palette(cx);
        row()
            .h(px(HEADER))
            .flex_shrink_0()
            .px(px(10.))
            .gap(px(6.))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(13.))
            .text_color(rgb(colors.text))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(say(title).to_owned()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(detail.to_owned()),
            )
    }

    /// Questions about the file itself and not about its lines.
    fn bars(&self, key: u64, app: &Workbench, cx: &mut Context<Workbench>) -> Vec<Div> {
        let Some(git) = self.review.git() else {
            return Vec::new();
        };
        let colors = theme::palette(cx);
        let bar = || {
            row()
                .h(px(29.))
                .flex_shrink_0()
                .gap(px(5.))
                .px(px(10.))
                .overflow_hidden()
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .border_b_1()
                .border_color(rgb(colors.border))
        };
        let choices = |two: [(&'static str, &'static str, bool); 2],
                       cx: &mut Context<Workbench>| {
            app.tool_row(format!("merge-choice-{key}"), "File", cx, |cx| {
                let two = two.map(|(id, title, on)| {
                    let choice = button(key, id, title, on, cx);
                    choice.by_key(app, cx)
                });
                row().flex_shrink_0().gap(px(5.)).children(two)
            })
        };
        let mut bars = Vec::new();
        if let Some(rename) = &git.rename {
            bars.push(
                bar()
                    .child("Rename / Delete")
                    .child(div().min_w_0().truncate().child(rename.label(git.root()))),
            );
        }
        if let Some(side) = git.deleted() {
            let keep = if git.stamp().is_some() {
                "Keep Result"
            } else {
                "Create File"
            };
            let kept = self.choice.is_some() && !self.deleting();
            bars.push(
                bar()
                    .child(match side {
                        Side::Current => "Deleted in Current",
                        Side::Incoming => "Deleted in Incoming",
                    })
                    .child(choices(
                        [(KEEP, keep, kept), (DELETE, "Delete File", self.deleting())],
                        cx,
                    )),
            );
        } else if git.needs_choice() {
            let executable = git.side(Side::Current) == Resolution::Keep { executable: true };
            let titles = if executable {
                ["Current · Executable", "Incoming · Regular"]
            } else {
                ["Current · Regular", "Incoming · Executable"]
            };
            let [current, incoming] = [Side::Current, Side::Incoming];
            let on = |side| self.choice == Some(side);
            bars.push(bar().child("File Mode").child(choices(
                [
                    (CURRENT_MODE, titles[0], on(current)),
                    (INCOMING_MODE, titles[1], on(incoming)),
                ],
                cx,
            )));
        }
        bars
    }

    /// `added` is what extensions have for it.
    fn result_header(
        &self,
        key: u64,
        path: String,
        (app, added): (&Workbench, MenuSpot),
        cx: &mut Context<Workbench>,
    ) -> Div {
        let colors = theme::palette(cx);
        let open = self.model().open_count();
        let (state, hint) = if self.deleting() {
            ("File will be deleted".to_owned(), "")
        } else if !self.has_choice() {
            let deleted = self.review.git().is_some_and(|git| git.deleted().is_some());
            let question = if deleted {
                "Choose whether to keep this file"
            } else {
                "Choose a file mode"
            };
            (question.to_owned(), "")
        } else if open == 0 {
            (
                "0 Conflicts Remaining".to_owned(),
                "All conflicts handled, the merge can be completed now.",
            )
        } else {
            let count = if open == 1 {
                "1 Conflict Remaining".to_owned()
            } else {
                format!("{open} Conflicts Remaining")
            };
            (count, "Go to next conflict")
        };
        let state = div()
            .id(("merge-count", key as usize))
            .named(
                if open > 0 {
                    Role::Button
                } else {
                    Role::Paragraph
                },
                state.clone(),
            )
            // The buttons keep their place in a narrow editor.
            .min_w_0()
            .truncate()
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .when(!hint.is_empty(), |s| {
                s.tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                    .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
            })
            .when(open > 0, |s| {
                s.cursor_pointer()
                    .hover(move |s| s.text_color(rgb(colors.link)))
                    .on_click(on_command(key, NEXT_OPEN, cx))
                    .by_key(app, cx)
            })
            .child(state);
        let tools = [
            (PREVIOUS_OPEN, "Go to Previous Unhandled Conflict", UP),
            (NEXT_OPEN, "Go to Next Unhandled Conflict", DOWN),
            (OPEN_RESULT, "Open File", GO_TO_FILE),
            (RESET, "Reset", DISCARD),
        ];
        let tools = app.tool_row(format!("merge-result-{key}"), "Result", cx, |cx| {
            let tools = tools.map(|(id, title, glyph)| {
                let tool = tool(key, id, title, glyph, cx);
                tool.by_key(app, cx)
            });
            row()
                .flex_shrink_0()
                .gap(px(6.))
                .children(tools)
                .children(app.spot_title(&added, cx))
                .child(button(key, ABORT, "Abort…", false, cx).by_key(app, cx))
        });
        self.header("Result", &path, cx).child(state).child(tools)
    }
}

impl Workbench {
    /// What is drawn in front of and behind the lines of an editor.
    fn layers_of(
        &self,
        merge: &MergeEditor,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> [gpui::AnyElement; 2] {
        let path = merge.review.path();
        let language = document::language(path);
        let size = self.metrics(Some(path), language).font;
        let last = merge.panes.last.get();
        let editor = &merge.panes.editors[ix];
        let own = (ix != RESULT).then_some(path);
        let pane = Pane {
            key: merge.key(),
            ix,
            editor: editor.clone(),
            letters: self.look_of(editor, own, language, cx).1,
            sight: merge.panes.sight.clone(),
            active: merge.active(),
            against: (last < RESULT).then_some(last),
            titles: merge.titles.clone(),
            deletions: options::deletions(&self.settings),
            font: self.settings.lens_font(Some(path), language, size, cx),
        };
        let under = pane.clone().under().into_any_element();
        [under, pane.over(cx.weak_entity()).into_any_element()]
    }

    fn merge_pane(&self, merge: &MergeEditor, ix: usize, cx: &mut Context<Self>) -> Div {
        let path = merge.review.path();
        let editor = &merge.panes.editors[ix];
        let [under, over] = self.layers_of(merge, ix, cx);
        let language = document::language(path);
        let content = self.source_editor_content(editor, Some(path), language, None, true, cx);
        let width = merge.width_of(ix, cx).unwrap_or(f32::MAX);
        let content = self.with_finder(editor, (width, 0.), content, cx);
        let content = col()
            .size_full()
            .key_context(finding::CONTEXT)
            .child(content);
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .pl(px(10.))
            .relative()
            .overflow_hidden()
            .child(under)
            .child(content)
            .child(over)
    }

    fn merge_side(&self, merge: &MergeEditor, ix: usize, cx: &mut Context<Self>) -> Div {
        let key = merge.key();
        let (all, title, compare) = match ix {
            0 => (
                ALL_LEFT,
                "Accept All Incoming Changes from Left",
                COMPARE_LEFT,
            ),
            _ => (
                ALL_RIGHT,
                "Accept All Current Changes from Right",
                COMPARE_RIGHT,
            ),
        };
        let own = &merge.titles[ix];
        let tools = self.tool_row(format!("merge-side-{ix}-{key}"), own, cx, |cx| {
            let tools = [
                (all, title, CHECK_ALL),
                (compare, "Compare With Base", COMPARE_ICON),
            ];
            let tools = tools.map(|(id, title, glyph)| {
                let tool = tool(key, id, title, glyph, cx);
                tool.by_key(self, cx)
            });
            row().flex_shrink_0().gap(px(6.)).children(tools)
        });
        let header = merge.header(own, &merge.details[ix], cx).child(tools);
        col().child(header).child(self.merge_pane(merge, ix, cx))
    }

    fn merge_base(&self, merge: &MergeEditor, cx: &mut Context<Self>) -> Div {
        let detail = match merge.panes.last.get() {
            side if side < RESULT => {
                let text = format!("Comparing with {}", say(&merge.titles[side]));
                phrase(&text).into_owned()
            }
            _ => String::new(),
        };
        col()
            .child(merge.header("Base", &detail, cx))
            .child(self.merge_pane(merge, BASE_PANE, cx))
    }

    /// A text editor below its path, or as the result of a merge.
    pub(in crate::workbench) fn with_merge(
        &self,
        merge: Option<&MergeEditor>,
        area: Div,
        editor: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(merge) = merge else {
            return area.child(editor);
        };
        let [under, over] = self.layers_of(merge, RESULT, cx);
        let result = col().flex_1().relative().overflow_hidden();
        let result = result.child(under).child(editor).child(over);
        area.child(self.merge_view(merge, result, cx))
    }

    /// The editors of a merge, with its result.
    fn merge_view(&self, merge: &MergeEditor, result: Div, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let key = merge.key();
        let layout = merge.layout;
        let side = |d: Div| d.border_l_1().border_color(rgb(colors.border));
        let below = |d: Div| d.border_t_1().border_color(rgb(colors.border));
        let path = self.workspace.project.label(merge.review.path());
        let complete = merge.has_choice().then(|| {
            let title = if merge.deleting() {
                "Confirm Deletion…"
            } else {
                "Complete Merge"
            };
            let button = button(key, ACCEPT, title, true, cx).h(px(26.)).shadow_md();
            holds_presses(div())
                .absolute()
                .right(px(28.))
                .bottom(px(16.))
                .occlude()
                .child(button.by_key(self, cx))
        });
        let added = MenuSpot::new("mergeEditor/result/title", Some(0), json!({}));
        let result = col()
            .relative()
            .child(merge.result_header(key, path, (self, added), cx))
            .child(result)
            .children(complete);
        let top = layout.show_base && (layout.columns || layout.base_at_top);
        let mut area = col().flex_1().key_context("MergeEditor");
        for bar in merge.bars(key, self, cx) {
            area = area.child(bar);
        }
        // The sides, with the result or the base between them.
        let mut result = Some(result);
        let mut columns = vec![self.merge_side(merge, 0, cx)];
        if layout.columns {
            columns.extend(result.take());
        } else if layout.center() {
            columns.push(self.merge_base(merge, cx));
        }
        columns.push(self.merge_side(merge, 1, cx));
        let parts = merge.parts(Axis::Columns).into_iter().enumerate();
        let columns = columns.into_iter().zip(parts).map(|(column, (ix, part))| {
            let column = column.h_full().w(relative(part));
            if ix > 0 { side(column) } else { column }
        });
        let sides = row()
            .items_stretch()
            .min_h_0()
            .relative()
            .children(columns.collect::<Vec<_>>())
            .children(self.merge_edges(merge, Axis::Columns, cx));
        let base = top.then(|| self.merge_base(merge, cx));
        let rows = base.into_iter().chain([sides]).chain(result);
        let parts = merge.parts(Axis::Rows).into_iter().enumerate();
        let rows = rows.zip(parts).map(|(editors, (ix, part))| {
            let editors = editors.w_full().h(relative(part));
            if ix > 0 { below(editors) } else { editors }
        });
        let editors = col()
            .flex_1()
            .relative()
            .children(rows.collect::<Vec<_>>())
            .children(self.merge_edges(merge, Axis::Rows, cx));
        // All editors have their lines when this is reached.
        let scroll = merge.panes.scroll.clone();
        let (editors_now, last) = (merge.panes.editors.clone(), merge.panes.last.get());
        let room = merge.panes.area.clone();
        let owner = cx.weak_entity();
        let settle = canvas(
            move |bounds, w, cx| {
                let next = scroll.borrow_mut().settle(last, cx);
                // The sizes of the editors depend on this.
                let more = next.draws || room.replace(bounds) != bounds;
                let focused = |editor: &Entity<EditorState>| editor.focus_handle(cx).is_focused(w);
                let focused = editors_now.iter().position(focused);
                let focused = focused.filter(|&editor| editor != last);
                if more || focused.is_some() {
                    // Nothing can ask for a frame while one is drawn.
                    w.defer(cx, move |_, cx| {
                        let _ = owner.update(cx, |app, cx| {
                            app.merge_drawn(key, focused, next.wraps, cx);
                        });
                    });
                }
            },
            |_, _, _, _| {},
        );
        area.child(editors.child(settle.absolute().size_full().into_any_element()))
    }
}
