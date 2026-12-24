use super::*;
use crate::workbench::view::{
    roles::{Spoken, words},
    with_keys,
};
use gpui::{Div, FontWeight, Role, div, px, relative, rgb, uniform_list};
use gpui_kit::component::input::Input;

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
) -> impl IntoElement {
    let p = theme::palette(cx);
    div()
        .id(label)
        .named(Role::Button, label)
        .cursor_pointer()
        .flex_none()
        .px(px(9.))
        .py(px(4.))
        .rounded(px(3.))
        .text_size(px(12.))
        .text_color(rgb(p.link))
        .when(primary, |s| s.filled(p))
        .hover(move |s| s.bg(rgb(if primary { p.button_hover } else { p.hover })))
        .child(label)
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

fn entry(item: &Row, wide: bool, cx: &App) -> Div {
    let p = theme::palette(cx);
    let command = column()
        .child(div().truncate().child(item.title.clone()))
        .child(
            div()
                .truncate()
                .text_size(px(11.))
                .text_color(rgb(p.dim))
                .child(item.id.clone()),
        );
    table_line(
        command,
        keycaps(&item.strokes, cx),
        item.when.clone(),
        item.source.clone(),
        wide,
    )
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
        if !matches!(page.mode, Mode::Browse) {
            return area.child(review(page, wide, cx));
        }
        let os = cx.platform_info().os;
        let count = page.filtered.len();
        let summary = if count == page.rows.len() {
            format!("{count} shortcuts and commands")
        } else {
            format!("{count} of {}", page.rows.len())
        };
        let mut actions = row().flex_wrap().gap(px(3.)).child(button(
            "Record Keys",
            Action::SearchKeys,
            false,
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
        let hints = with_keys(
            "Enter to change   ·   Delete to remove   ·   ⇧Delete to reset   ·   ⌥K to record keys   ·   F5 to refresh",
            "Enter to change   ·   Delete to remove   ·   Shift+Delete to reset   ·   Alt+K to record keys   ·   F5 to refresh",
        );
        let headings = table_line(
            div().truncate().child("Command"),
            div().truncate().child("Keybinding"),
            "When".into(),
            "Source".into(),
            wide,
        );
        area = area
            .child(Input::new(&page.query).field(p).cleanable(true))
            .child(
                actions
                    .child(div().flex_1())
                    .child(button("Refresh", Action::Refresh, false, cx))
                    .child(button("Open JSON", Action::Json, false, cx)),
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
                    let odd = theme::line(cx, "keybindingTable.rowsBackground");
                    range
                        .filter_map(|i| {
                            let item = &page.rows[*page.filtered.get(i)?];
                            let selected = i == page.selected;
                            let keys = key_text(&item.strokes, os);
                            Some(
                                entry(item, wide, cx)
                                    .id(("shortcut", i))
                                    .role(Role::TreeItem)
                                    .says(words([&*item.title, &keys, &item.when, &item.source]))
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
                                    .on_click(cx.listener(
                                        move |app, event: &gpui::ClickEvent, w, cx| {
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
            .flex_1()
            .min_h_0(),
        )
    }
}

fn review(page: &Page, wide: bool, cx: &mut Context<Workbench>) -> Div {
    let p = theme::palette(cx);
    let target = page.target();
    let search = matches!(page.mode, Mode::Capture { search: true });
    let conflicts = page
        .rows
        .iter()
        .filter_map(|item| {
            if !search && target.is_some_and(|r| std::ptr::eq(item, r)) {
                return None;
            }
            item.conflict(&page.draft).map(|kind| (item, kind))
        })
        .collect::<Vec<_>>();
    let (title, caption, label, action) = match &page.mode {
        Mode::Capture { .. } => (
            if search { "Record keys to search" } else { "Record keyboard shortcut" },
            "Press one or two key combinations. Backspace undoes the last key. Enter continues.".to_owned(),
            if search { "Show Matches" } else { "Review" },
            Action::Review,
        ),
        Mode::Review(Edit::Assign(_)) => (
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
    if !search && let Some(target) = target {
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
                    .child(format!("{}   ·   {}", target.id, target.source)),
            );
        if !target.when.is_empty() {
            content = content.child(format!("When {}", target.when));
        }
    }
    if matches!(
        page.mode,
        Mode::Capture { .. } | Mode::Review(Edit::Assign(_))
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
                .when(matches!(page.mode, Mode::Review(Edit::Assign(_))), |s| {
                    s.child(button("Record Again", Action::Record, false, cx))
                })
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
                .child(entry(item, wide, cx))
                .when(!wide && !item.when.is_empty(), |s| {
                    s.child(format!("When {}", item.when))
                }),
        );
    }
    let mut heading = match (search, conflicts.len()) {
        (true, 1) => "1 match".to_owned(),
        (true, n) => format!("{n} matches"),
        (false, 1) => "1 potential conflict".to_owned(),
        (false, n) => format!("{n} potential conflicts"),
    };
    if conflicts.len() > 100 {
        heading.push_str("  ·  Showing the first 100");
    }
    content.child(heading).child(list)
}
