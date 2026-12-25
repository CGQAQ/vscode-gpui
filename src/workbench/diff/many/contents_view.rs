//! How the list of files looks beside their changes.
use super::{
    contents::{self, Drag, Place},
    *,
};
use crate::{
    document,
    workbench::{
        Cmd, Resize,
        list_commands::List as Lists,
        locale::{NativeMenu, phrase},
        parts::ByKey,
        view::{
            list_row,
            roles::{self, Spoken as _},
        },
    },
};
use gpui::{ClickEvent, FontWeight, MouseButton, MouseDownEvent, Stateful, uniform_list};

const FILES: char = '\u{eb84}';
const MORE: char = '\u{eab4}';
/// Where the arrow of a folder begins, and a file below it.
const START: f32 = 4.;
const INSIDE: f32 = 21.;

impl Kind {
    pub(super) fn tint(self, cx: &gpui::App) -> u32 {
        let colors = theme::palette(cx);
        let (name, other) = match self {
            Self::Added => ("gitDecoration.addedResourceForeground", colors.added),
            Self::Deleted => ("gitDecoration.deletedResourceForeground", 0xef7777),
            Self::Renamed | Self::Modified => {
                ("gitDecoration.modifiedResourceForeground", colors.modified)
            }
        };
        theme::named_color(cx, name, colors.editor).unwrap_or(other)
    }
}

impl Workbench {
    /// The changes and the list at its side.
    pub(super) fn beside_contents(
        &self,
        page: &Page,
        body: impl IntoElement,
        room: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = self.file_choices(cx);
        let line = div().flex().flex_1().min_h_0().w_full().relative();
        page.contents.shown.set(!choices.hidden);
        if choices.hidden {
            return line.child(body);
        }
        let width = choices.width(room);
        let list = self.contents_view(page, choices.left, cx).w(px(width));
        let id = page.id;
        let press = cx.listener(move |app, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            app.resizing = None;
            if event.click_count == 2 {
                return app.keep_contents_width(true, cx);
            }
            app.resizing = Some(Resize::Contents(Drag {
                start: width,
                origin: f32::from(event.position.x),
                room,
            }));
            cx.notify();
        });
        let edge = px(width - self.sash_size() / 2.);
        let sash = self
            .sash(("changed-files-edge", id as usize), true, cx)
            .absolute()
            .top_0()
            .bottom_0()
            .on_mouse_down(MouseButton::Left, press);
        match choices.left {
            true => line.child(list).child(body).child(sash.left(edge)),
            false => line.child(body).child(list).child(sash.right(edge)),
        }
    }

    fn contents_view(&self, page: &Page, left: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        self.follow_contents(page);
        let colors = theme::palette(cx);
        let color = |name: &str| theme::named_color(cx, name, colors.editor);
        let back = color("multiDiffEditor.background").unwrap_or(colors.editor);
        let edge = color("multiDiffEditor.border").unwrap_or(colors.border);
        let id = page.id;
        let count = self.contents_rows(page).len();
        let rows = uniform_list(
            ("changed-files-rows", id as usize),
            count,
            cx.processor(move |app, range: Range<usize>, _, cx| {
                range
                    .filter_map(|ix| app.contents_row(id, ix, cx))
                    .collect()
            }),
        )
        .size_full()
        .track_scroll(&page.contents.scroll);
        div()
            .id(("changed-files", id as usize))
            .rows("Changed Files", count)
            .relative()
            .flex_shrink_0()
            .h_full()
            .overflow_hidden()
            .bg(rgb(back))
            .border_color(rgb(edge))
            .map(|list| match left {
                true => list.border_r_1(),
                false => list.border_l_1(),
            })
            .track_focus(&page.contents.focus)
            .flex()
            .flex_col()
            .children(self.search_field(Lists::Listed(id), cx))
            .child(div().relative().flex_1().min_h_0().child(self.dress(
                Lists::Listed(id),
                rows,
                cx,
            )))
    }

    pub(in crate::workbench) fn contents_row(
        &self,
        id: u64,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let page = self.multi_diff(id)?;
        let rows = self.contents_rows(page);
        let row = rows.get(ix)?;
        let place = page.place_of(row)?;
        let colors = theme::palette(cx);
        let (current, cursor) = (page.is_current(&place), page.has_cursor(&place));
        let line = list_row(ix, current, colors)
            .branch(row.depth, row.open)
            .follows(cursor, self)
            .text_size(px(13.))
            .when(cursor && !current, |line| {
                line.border_1().border_color(gpui::rgba(colors.row_line))
            });
        let at = (Lists::Listed(id), ix);
        let indent = self.indent_of(row.depth);
        let line = match &place {
            Place::Folder(path) => {
                let open = row.open == Some(true);
                let fold = cx.listener(move |app: &mut Self, _: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    if app.is_pinned(at.0, ix) {
                        return app.fold_pinned(at.0, ix, w, cx);
                    }
                    if let Some(focus) = app.focus_of(at.0) {
                        w.focus(&focus, cx);
                    }
                    app.go_to_line(at.0, ix);
                    app.turn_contents(id, ix, cx);
                });
                let line = line
                    .says(row.names.clone())
                    .pl(px(START + indent))
                    .child(
                        div()
                            .id("contents-fold")
                            .flex_shrink_0()
                            .child(self.chevron(row.open, cx))
                            .on_click(fold),
                    )
                    .children(self.file_icons.folder(path, false, open, cx))
                    .child(
                        (div().min_w_0().truncate()).child(self.found_text(at.0, &row.names, cx)),
                    );
                self.tip(line, at, crate::workspace::full_label(path), cx)
            }
            Place::File(_) => {
                let label = self.contents_label(page, row, cx)?;
                let tree = page.list.mode == Mode::Tree;
                let start = if tree { INSIDE + indent } else { 2. * START };
                let name = document::name(&label.path);
                let word = phrase(label.word);
                let line = line
                    .says(roles::words([&*name, &*word, &label.folder]))
                    .pl(px(start))
                    .child((self.file_icons).file(&label.path, document::language(&label.path), cx))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(label.gone, |name| name.line_through())
                            .child(self.found_text(at.0, &name, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .when(!tree, |folder| folder.child(label.folder.clone())),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(label.tint))
                            .child(label.letter),
                    );
                self.tip(line, at, label.tip, cx)
            }
        };
        Some(line.on_click(cx.listener(move |app, event, w, cx| {
            if !app.takes_pinned(at.0, ix, event, w, cx) {
                app.click_contents(id, ix, event, w, cx);
            }
        })))
    }

    /// The button at the end of the bar, and what its arrow opens.
    pub(super) fn contents_buttons(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let choices = self.file_choices(cx);
        let id = page.id;
        let toggle = cx.listener(move |app: &mut Self, _: &ClickEvent, w, cx| {
            app.multi_diff_command(contents::TOGGLE, Some(id), w, cx);
        });
        let more = cx.listener(move |app: &mut Self, _: &ClickEvent, w, cx| {
            let menu = app.contents_menu(cx);
            app.open_menu("changed-files-more", menu, w, cx);
        });
        let button = |name: &'static str, title, glyph, width| {
            toolbar::button((name, id as usize), title, glyph, width, colors)
        };
        super::super::row()
            .flex_shrink_0()
            .child(
                button(contents::TOGGLE, "Toggle Files", FILES, 22.)
                    .when(!choices.hidden, |tool| {
                        tool.bg(gpui::rgba(colors.accent << 8 | 0x40))
                    })
                    .on_click(toggle)
                    .by_key(self, cx),
            )
            .child(
                button("changed-files-more", "Files View & Position", MORE, 16.)
                    .on_click(more)
                    .by_key(self, cx),
            )
    }

    pub(in crate::workbench) fn contents_menu(&self, cx: &gpui::App) -> NativeMenu {
        let choices = self.file_choices(cx);
        let item = |menu: NativeMenu, title: &'static str, id, on| {
            menu.menu_with_check(title, on, Box::new(Cmd(id)))
        };
        let tree = choices.view == Mode::Tree;
        let menu = item(NativeMenu::new(), "View as List", contents::AS_LIST, !tree);
        let menu = item(menu, "View as Tree", contents::AS_TREE, tree);
        let menu = item(menu.separator(), "Left", contents::LEFT, choices.left);
        item(menu, "Right", contents::RIGHT, !choices.left)
    }
}
