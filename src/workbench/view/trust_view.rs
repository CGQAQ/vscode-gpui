//! The page about trust.
use super::*;
use crate::workbench::{
    developer::tool::{Kind, Tool},
    gallery,
    parts::banner,
    settings::filtered,
    trust::{
        folders::Entry,
        page::{self, Line, key_of},
    },
};
use gpui::StatefulInteractiveElement as _;

const ROW: f32 = 24.;
/// Below this width the two lists are one above the other.
const BESIDE: f32 = 620.;

pub(super) fn shield() -> &'static [u8] {
    icons::drawn('\u{eb53}')
}

impl Workbench {
    fn trust_header(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let trusted = self.is_trusted();
        let title = match trusted {
            true => format!("You trust this {}", self.trust_scope().name()),
            false => say("You are in Restricted Mode").into(),
        };
        let about = match trusted {
            true if self.is_virtual() => "Some features can't be used in a virtual folder yet.",
            true if self.authority().is_some() => {
                "Some features can't be used in a folder of another computer yet."
            }
            true => "All features are enabled because trust has been granted to the workspace.",
            false => "Code GPUI is in a restricted mode intended for safe code browsing.",
        };
        let configure = link("trust-configure", "Configure your settings", cx)
            .on_click(cx.listener(|app, _, w, cx| app.command(&Cmd(filtered::TRUST), w, cx)));
        let learn = link("trust-learn", "learn more", cx)
            .on_click(cx.listener(|_, _, _, cx| crate::external::open(banner::HELP_PAGE, cx)));
        let shield = self.product_icons.get("shield", shield());
        col()
            .items_center()
            .gap(px(6.))
            .pt(px(20.))
            .pb(px(16.))
            .child(
                row()
                    .gap(px(10.))
                    .text_size(px(24.))
                    .line_height(px(32.))
                    .text_color(rgb(colors.bright))
                    .child(icon(shield, 28., colors.bright))
                    .child(div().min_w_0().child(title)),
            )
            .child(div().text_center().child(say(about)))
            .child(
                row()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(4.))
                    .child(self.reachable("trust-configure", configure, cx))
                    .child(say("or"))
                    .child(self.reachable("trust-learn", learn, cx)),
            )
    }

    /// What works, or what does not.
    fn trust_side(&self, trusted: bool, wide: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let count = self.count_restricted();
        let side = page::side(self.trust_scope(), trusted, count);
        let is_now = self.is_trusted() == trusted;
        let edge = match is_now {
            true => colors.button,
            false => theme::color(
                cx,
                "button.secondaryBackground",
                colors.editor,
                colors.border,
            ),
        };
        let (glyph, tint) = match trusted {
            true => (
                self.product_icons.get("check", icons::drawn('\u{eab2}')),
                theme::tint(cx, "debugIcon.startForeground", 0x89d185, 0x388a34),
            ),
            false => (
                self.product_icons.get("x", icons::CLOSE),
                theme::tint(cx, "editorError.foreground", 0xf14c4c, 0xe51400),
            ),
        };
        let lines = side.lines.iter().enumerate().map(|(ix, line)| {
            let text = match line {
                Line::Text(text) => div().child(say(text)).into_any_element(),
                Line::Extensions(count) => {
                    let name = match count {
                        0 => say("Extensions").to_owned(),
                        _ => roles::counted(*count, "extension"),
                    };
                    let what = match count {
                        0 => "only run if they support Restricted Mode",
                        1 => "is disabled",
                        _ => "are disabled",
                    };
                    let list = div()
                        .id("trust-extensions")
                        .link(name.clone(), cx)
                        .text_color(rgb(colors.link))
                        .cursor_pointer()
                        .child(name)
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.command(&Cmd(gallery::commands::UNSUPPORTED), w, cx);
                        }));
                    row()
                        .flex_wrap()
                        .gap(px(4.))
                        .child(self.reachable("trust-extensions", list, cx))
                        .child(say(what))
                        .into_any_element()
                }
            };
            row()
                .id(("trust-line", ix))
                .items_start()
                .gap(px(8.))
                .child(div().mt(px(2.)).child(icon(glyph, 16., tint)))
                .child(div().min_w_0().child(text))
        });
        let id = if trusted {
            "trust-side"
        } else {
            "restricted-side"
        };
        let keys = if cfg!(target_os = "macos") {
            "⌘Enter"
        } else {
            "Ctrl+Enter"
        };
        let button = (!is_now).then(|| {
            let (id, text) = match trusted {
                true => ("trust-grant", "Trust"),
                false => ("trust-deny", "Don't Trust"),
            };
            let button = button_base(id, text, cx)
                .on_click(cx.listener(|app, _, w, cx| app.switch_trust(w, cx)));
            let parent = (self.parent_folder().filter(|_| trusted)).map(|folder| {
                let folder = folder.to_owned();
                let tip = format!("Trust everything in {}", workspace::full_label(&folder));
                let button = button_base("trust-parent", "Trust Parent", cx)
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.trust_folders(std::slice::from_ref(&folder), None, w, cx);
                    }));
                self.reachable("trust-parent", button, cx)
            });
            row()
                .mt(px(6.))
                .gap(px(8.))
                .child(self.reachable(id, button, cx))
                .children(parent)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim))
                        .child(keys),
                )
        });
        let because = (trusted && is_now && self.trusted_by_others()).then(|| {
            let place = self.trust_scope().name();
            let text = format!(
                "This {place} is trusted via the bolded entries in the trusted folders below."
            );
            div().mt(px(6.)).text_color(rgb(colors.dim)).child(text)
        });
        col()
            .id(id)
            .named(Role::Group, side.title.clone())
            .when(is_now, |s| s.aria_selected(true))
            .when(wide, |s| s.flex_1())
            .min_w_0()
            .p(px(18.))
            .gap(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(edge))
            .child(
                div()
                    .text_size(px(16.))
                    .line_height(px(22.))
                    .text_color(rgb(colors.bright))
                    .child(side.title),
            )
            .child(div().mb(px(4.)).child(side.about))
            .children(lines)
            .children(button)
            .children(because)
    }

    fn trusted_row(
        &self,
        ix: usize,
        entry: &Entry,
        page: &Tool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let key = key_of(entry);
        let selected = page.selected == key;
        let note = match (entry.there, entry.folder) {
            (true, _) => "",
            (false, true) => "not there, or another folder now",
            (false, false) => "not there",
        };
        let tint = if selected {
            colors.active_text
        } else {
            colors.text
        };
        let act = |id: &'static str, glyph: &'static [u8], title: &'static str, cx: &_| {
            tool_button((id, ix), title, cx)
                .size(px(20.))
                .child(icon(glyph, 14., tint))
        };
        let own = entry.folder && !crate::remote::is(&entry.path);
        let edit = own.then(|| {
            let marker = entry.marker.clone();
            act("trust-change", icons::drawn('\u{ea73}'), "Change…", cx).on_click(cx.listener(
                move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.change_trusted(&marker, w, cx);
                },
            ))
        });
        let marker = entry.marker.clone();
        let remove = act("trust-remove", icons::CLOSE, "Remove", cx).on_click(cx.listener(
            move |app, _, w, cx| {
                cx.stop_propagation();
                app.remove_trusted(&marker, w, cx);
            },
        ));
        list_row(ix, selected, colors)
            .says(roles::words([&*key, note]))
            .follows(selected, self)
            .group("trusted")
            .h(px(ROW))
            .pl(px(10.))
            .text_color(rgb(tint))
            .when(self.vouches(entry), |s| s.font_weight(FontWeight::BOLD))
            .child(div().min_w_0().truncate().child(key.clone()))
            .when(!note.is_empty(), |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(say(note)),
                )
            })
            .child(spacer())
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(2.))
                    .when(!selected, |s| {
                        s.invisible().group_hover("trusted", |s| s.visible())
                    })
                    .children(edit)
                    .child(remove),
            )
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                app.select_tool_row(Kind::Trust, &key, w, cx);
                if event.click_count() == 2 {
                    app.trusted_row_key(&key, &gpui::Keystroke::parse("enter").unwrap(), w, cx);
                }
            }))
    }

    pub(super) fn trust_view(&self, page: &Tool, width: f32, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let list = &self.trust.list;
        let wide = width >= BESIDE;
        let sides = div()
            .flex()
            .gap(px(16.))
            .map(|s| if wide { s.flex_row() } else { s.flex_col() })
            .child(self.trust_side(true, wide, cx))
            .child(self.trust_side(false, wide, cx));
        let about = match list.is_empty() {
            true => "You haven't trusted any folders or workspace files yet.",
            false => "You trust the following folders, their subfolders, and workspace files.",
        };
        let rows: Vec<_> = (list.iter().enumerate())
            .map(|(ix, entry)| self.trusted_row(ix, entry, page, cx))
            .collect();
        let add = button_base("trust-add", "Add Folder", cx)
            .on_click(cx.listener(|app, _, w, cx| app.add_trusted(w, cx)));
        col()
            .flex_1()
            .min_h_0()
            .text_color(rgb(colors.editor_text))
            .text_size(px(13.))
            .child(
                div()
                    .id("trust-page")
                    .size_full()
                    .overflow_y_scroll()
                    .child(
                        col()
                            .w_full()
                            .max_w(px(1000.))
                            .mx_auto()
                            .px(px(24.))
                            .pb(px(24.))
                            .child(self.trust_header(cx))
                            .child(sides)
                            .child(
                                div()
                                    .mt(px(24.))
                                    .text_size(px(16.))
                                    .line_height(px(22.))
                                    .text_color(rgb(colors.bright))
                                    .child(say("Trusted Folders & Workspaces")),
                            )
                            .child(div().mt(px(4.)).mb(px(8.)).child(say(about)))
                            .when(!rows.is_empty(), |s| {
                                s.child(
                                    col()
                                        .id("trusted-folders")
                                        .rows("Trusted Folders & Workspaces", rows.len())
                                        .mb(px(10.))
                                        .children(rows),
                                )
                            })
                            .child(row().child(self.reachable("trust-add", add, cx))),
                    ),
            )
    }
}

/// A link inside of a sentence.
fn link(id: &'static str, text: &'static str, cx: &gpui::App) -> Stateful<Div> {
    div()
        .id(id)
        .link(text, cx)
        .text_color(rgb(theme::palette(cx).link))
        .cursor_pointer()
        .child(say(text))
}
