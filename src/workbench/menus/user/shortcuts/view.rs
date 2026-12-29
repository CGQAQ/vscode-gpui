use super::*;
use crate::workbench::{
    icons,
    locale::{Input, Tooltip},
    page_keys,
    view::{
        self,
        roles::{Spoken, words},
        tip_delay,
    },
};
use gpui::{
    AnyElement, Div, FontWeight, MouseButton, MouseDownEvent, Role, Stateful, div, px, relative,
    rgb, uniform_list,
};

pub(super) fn row() -> Div {
    div().flex().items_center().min_w_0().gap(px(8.))
}
fn column() -> Div {
    div().flex().flex_col().min_w_0()
}

fn button(
    label: &'static str,
    action: Action,
    primary: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let p = theme::palette(cx);
    div()
        .id(label)
        .named(Role::Button, say(label))
        .cursor_pointer()
        .flex_none()
        .px(px(9.))
        .py(px(4.))
        .rounded(px(3.))
        .text_size(px(12.))
        .text_color(rgb(p.link))
        .when(primary, |s| s.filled(p))
        .hover(move |s| s.bg(rgb(if primary { p.button_hover } else { p.hover })))
        .child(say(label))
        .on_click(cx.listener(move |app, _, w, cx| app.shortcut_action(action, w, cx)))
}

pub(super) fn keycaps(keys: &[KeybindingKeystroke], cx: &App) -> Div {
    row()
        .gap(px(4.))
        .overflow_hidden()
        .children(keys.iter().map(|k| {
            div()
                .flex_none()
                .px(px(5.))
                .py(px(1.))
                .text_size(px(12.))
                .key_cap(cx)
                .rounded(px(3.))
                .child(k.inner().display(cx.platform_info().os).to_string())
        }))
}

fn table_line(command: Div, keys: Div, when: String, source: String, wide: bool) -> Div {
    row()
        .w_full()
        .px(px(10.))
        .overflow_hidden()
        .child(command.flex_1().min_w_0())
        .child(keys.w(relative(if wide { 0.2 } else { 0.32 })))
        .when(wide, |s| {
            s.child(div().w(relative(0.21)).truncate().child(when))
        })
        .child(
            div()
                .w(relative(if wide { 0.16 } else { 0.20 }))
                .truncate()
                .child(source),
        )
}

/// A button that stays down while something is on.
fn switch(
    label: &'static str,
    tip: String,
    action: Action,
    on: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let p = theme::palette(cx);
    button(label, action, false, cx)
        .aria_toggled(on.into())
        .when(on, |s| s.chosen(p))
        .tooltip_show_delay(tip_delay::delay())
        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
        .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
}

/// A row whose condition is written shows a field for it.
fn entry(item: &Row, wide: bool, field: Option<AnyElement>, cx: &App) -> Div {
    let p = theme::palette(cx);
    let command = column()
        .child(div().truncate().child(item.title.clone()))
        .child(
            div()
                .truncate()
                .text_size(px(11.))
                .text_color(rgb(p.dim))
                .child(known_name(&item.id).to_owned()),
        );
    if let Some(field) = field {
        return row()
            .w_full()
            .px(px(10.))
            .child(command.flex_1().min_w_0())
            .when(wide, |s| {
                s.child(keycaps(&item.strokes, cx).w(relative(0.2)))
            })
            .child(
                div()
                    .w(relative(if wide { 0.37 } else { 0.6 }))
                    .child(field),
            );
    }
    table_line(
        command,
        keycaps(&item.strokes, cx),
        item.when.clone(),
        item.shown_source().to_owned(),
        wide,
    )
}

/// A click into the field for a condition is not one on its row.
fn page_edits(app: &mut Workbench) -> bool {
    (app.shortcut_page()).is_some_and(|page| matches!(page.mode, Mode::When(_)))
}

impl Workbench {
    pub(in crate::workbench) fn shortcuts_view(
        &self,
        page: &Page,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = theme::palette(cx);
        let wide = width >= 670.;
        let mut area = column()
            .id("keyboard-shortcuts")
            .key_context(page_keys::CONTEXT)
            .rows("Keyboard Shortcuts", page.filtered.len())
            .track_focus(&page.focus)
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .text_color(rgb(p.editor_text))
            .text_size(px(13.))
            .px(px(if wide { 24. } else { 10. }))
            .py(px(16.))
            .gap(px(10.));
        if !page.notice.is_empty() {
            area = area.child(div().text_color(rgb(p.link)).child(page.notice.clone()));
        }
        if matches!(page.mode, Mode::Capture { .. } | Mode::Review(_)) {
            return area.child(review(page, wide, cx));
        }
        let os = cx.platform_info().os;
        let count = page.filtered.len();
        let summary = if count == page.rows.len() {
            format!("{count} shortcuts and commands")
        } else {
            format!("{count} of {}", page.rows.len())
        };
        let [listen, sort] = [
            ("Record Keys", commands::LISTEN),
            ("Sort by Precedence (Highest first)", commands::SORT),
        ]
        .map(|(text, id)| match &*self.page_label(id, cx) {
            "" => text.to_owned(),
            key => format!("{text} ({key})"),
        });
        let mut actions = row()
            .flex_wrap()
            .gap(px(3.))
            .child(switch(
                "Record Keys",
                listen,
                Action::Listen,
                page.listens(),
                cx,
            ))
            .child(switch(
                "Sort by Precedence",
                sort,
                Action::Sort,
                page.by_precedence,
                cx,
            ));
        if let Some(item) = page.target() {
            if !item.removed {
                actions = actions.child(button("Change", Action::Record, false, cx));
            }
            if !item.strokes.is_empty() {
                actions = actions.child(button(
                    if item.removed { "Restore" } else { "Remove" },
                    Action::Remove,
                    false,
                    cx,
                ));
            }
            if page
                .profile
                .as_ref()
                .is_some_and(|file| !file.for_command(&item.id).is_empty())
            {
                actions = actions.child(button("Reset Command", Action::Reset, false, cx));
            }
        }
        let hints = [
            (commands::DEFINE, "to change"),
            (commands::ADD, "to add"),
            (commands::REMOVE, "to remove"),
            (commands::WHEN, "for the condition"),
            (commands::LISTEN, "to search for keys"),
        ];
        let hints = hints.map(|(id, what)| (self.page_label(id, cx), what));
        let hints = (hints.iter().filter(|(key, _)| !key.is_empty()))
            .map(|(key, what)| format!("{key} {what}"));
        let hints = hints.collect::<Vec<_>>().join("   ·   ");
        let badge = page.listens().then(|| {
            div()
                .px(px(6.))
                .rounded(px(2.))
                .text_size(px(11.))
                .badged(p)
                .child(say("Recording Keys"))
        });
        let field = Input::new(&page.query).field(p).cleanable(true);
        let field = match badge {
            Some(badge) => field.suffix(badge),
            None => field,
        };
        let headings = table_line(
            div().truncate().child(say("Command")),
            div().truncate().child(say("Keybinding")),
            say("When").into(),
            say("Source").into(),
            wide,
        );
        area = area
            .child(field)
            .child(
                actions
                    .child(div().flex_1())
                    .child(button("Refresh", Action::Refresh, false, cx))
                    .child(button(
                        "Open Keyboard Shortcuts (JSON)",
                        Action::Json,
                        false,
                        cx,
                    ))
                    .child(
                        view::tool_button("shortcuts-more", say("More Actions..."), cx)
                            .child(view::icon(icons::drawn('\u{ea7c}'), 16., p.text))
                            .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                                app.shortcuts_menu(event.position(), w, cx);
                            })),
                    ),
            )
            .child(
                row()
                    .text_size(px(11.))
                    .text_color(rgb(p.dim))
                    .child(div().flex_1().truncate().child(hints))
                    .child(summary),
            )
            .child(
                headings
                    .h(px(28.))
                    .flex_none()
                    .bg(theme::line(cx, "keybindingTable.headerBackground"))
                    .font_weight(FontWeight::SEMIBOLD),
            );
        if count == 0 {
            return area.child("No matching keyboard shortcuts.");
        }
        let focus = page.focus.clone();
        area.child(
            uniform_list(
                "shortcut-results",
                count,
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    let p = app.list_colors(&focus, cx);
                    let Some(page) = app.shortcut_page() else {
                        return vec![];
                    };
                    let mut field = match &page.mode {
                        Mode::When(when) => Some(when.view(cx).into_any_element()),
                        _ => None,
                    };
                    let odd = theme::line(cx, "keybindingTable.rowsBackground");
                    range
                        .filter_map(|i| {
                            let item = &page.rows[*page.filtered.get(i)?];
                            let selected = i == page.selected;
                            let keys = key_text(&item.strokes, os);
                            let field = field.take_if(|_| selected);
                            Some(
                                entry(item, wide, field, cx)
                                    .id(("shortcut", i))
                                    .role(Role::TreeItem)
                                    .says(words([
                                        &*item.title,
                                        &keys,
                                        &item.when,
                                        item.shown_source(),
                                    ]))
                                    .aria_position_in_set(i)
                                    .aria_selected(selected)
                                    .when(selected, |s| s.aria_active_descendant())
                                    .h(px(46.))
                                    .cursor_pointer()
                                    .when(i % 2 == 1, |s| s.bg(odd))
                                    .when(selected, |s| {
                                        s.chosen(p).border_l_2().border_color(rgb(p.accent))
                                    })
                                    .when(!selected, |s| s.hover(|s| s.hovered(p)))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                                            cx.stop_propagation();
                                            app.row_menu(i, event.position, w, cx);
                                        }),
                                    )
                                    .on_click(cx.listener(
                                        move |app, event: &gpui::ClickEvent, w, cx| {
                                            if selected && page_edits(app) {
                                                return;
                                            }
                                            app.shortcut_action(Action::Select(i), w, cx);
                                            if event.click_count() > 1 {
                                                app.shortcut_action(Action::Record, w, cx);
                                            }
                                        },
                                    )),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&page.scroll)
            .with_decoration(self.bars(&page.scroll))
            .flex_1()
            .min_h_0(),
        )
    }
}

fn review(page: &Page, wide: bool, cx: &mut Context<Workbench>) -> Div {
    let p = theme::palette(cx);
    let target = page.target();
    let conflicts = page
        .rows
        .iter()
        .filter_map(|item| {
            if target.is_some_and(|r| std::ptr::eq(item, r)) {
                return None;
            }
            item.conflict(&page.draft).map(|kind| (item, kind))
        })
        .collect::<Vec<_>>();
    let (title, caption, label, action) = match &page.mode {
        Mode::Capture { add } => (
            if *add { "Record another keyboard shortcut" } else { "Record keyboard shortcut" },
            "Press one or two key combinations. Backspace undoes the last key. Enter continues.".to_owned(),
            "Review",
            Action::Review,
        ),
        Mode::Review(Edit::Assign(_) | Edit::Add(_)) => (
            "Review shortcut",
            "The new rule takes priority where its condition matches. Other bindings stay in place.".into(),
            if conflicts.is_empty() { "Assign" } else { "Assign Anyway" },
            Action::Apply,
        ),
        Mode::Review(Edit::Remove) => (
            "Review shortcut",
            "Only the selected binding will change.".into(),
            if target.is_some_and(|r|r.removed) { "Restore" } else { "Remove" },
            Action::Apply,
        ),
        Mode::Review(Edit::Reset) => {
            let count = page.profile.as_ref().unwrap().for_command(&target.unwrap().id).len();
            let caption = if count == 1 {
                "Remove the user rule for this command.".to_owned()
            } else {
                format!("Remove all {count} user rules for this command, including disabled shortcuts.")
            };
            ("Reset command", caption, "Reset Command", Action::Apply)
        }
        _ => unreachable!(),
    };
    let mut content = column().flex_1().min_h_0().gap(px(10.)).child(
        div()
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    );
    if let Some(target) = target {
        content = content
            .child(
                row()
                    .flex_wrap()
                    .child(target.title.clone())
                    .child(keycaps(&target.strokes, cx)),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(p.dim))
                    .child(format!(
                        "{}   ·   {}",
                        known_name(&target.id),
                        target.source
                    )),
            );
        if !target.when.is_empty() {
            content = content.child(format!("When {}", target.when));
        }
    }
    if matches!(
        page.mode,
        Mode::Capture { .. } | Mode::Review(Edit::Assign(_) | Edit::Add(_))
    ) {
        content = content.child(
            row()
                .px(px(10.))
                .h(px(42.))
                .bg(rgb(p.input))
                .border_1()
                .border_color(rgb(p.accent))
                .when(page.draft.is_empty(), |s| {
                    s.text_color(rgb(p.dim)).child("Waiting for keys…")
                })
                .child(keycaps(&page.draft, cx)),
        );
    }
    let hint = if matches!(page.mode, Mode::Capture { .. }) {
        "Esc cancels"
    } else if cx.platform_info().is_mac() {
        "⌘ Enter confirms    ·    Esc cancels"
    } else {
        "Ctrl+Enter confirms    ·    Esc cancels"
    };
    content = content
        .child(div().text_color(rgb(p.dim)).child(caption))
        .child(
            row()
                .flex_wrap()
                .child(button(label, action, true, cx))
                .when(
                    matches!(page.mode, Mode::Review(Edit::Assign(_) | Edit::Add(_))),
                    |s| s.child(button("Record Again", page.again(), false, cx)),
                )
                .child(button("Cancel", Action::Cancel, false, cx))
                .child(div().text_color(rgb(p.dim)).text_size(px(12.)).child(hint)),
        );
    if page.draft.is_empty() {
        return content;
    }
    let mut list = column()
        .id("shortcut-conflicts")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll();
    for (item, kind) in conflicts.iter().take(100) {
        list = list.child(
            column()
                .flex_none()
                .py(px(7.))
                .border_t_1()
                .border_color(rgb(p.border))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(p.link))
                        .child(*kind),
                )
                .child(entry(item, wide, None, cx))
                .when(!wide && !item.when.is_empty(), |s| {
                    s.child(format!("When {}", item.when))
                }),
        );
    }
    let mut heading = match conflicts.len() {
        1 => "1 potential conflict".to_owned(),
        n => format!("{n} potential conflicts"),
    };
    if conflicts.len() > 100 {
        heading.push_str("  ·  Showing the first 100");
    }
    content.child(heading).child(list)
}
