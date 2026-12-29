//! The Running Extensions editor and the profile in the status bar.
use super::*;
use crate::workbench::{
    developer::{
        running::{self, RunningAction, Step},
        tool::{Kind, Tool},
    },
    gallery::manage,
};
use gpui::{StatefulInteractiveElement as _, uniform_list};
use parts::{Items, run};

const ROW: f32 = 62.;

/// A small text button of a tool page.
pub(super) fn link(id: &'static str, text: &'static str, cx: &gpui::App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    div()
        .id(id)
        .named(Role::Button, text)
        .flex_none()
        .px(px(8.))
        .py(px(4.))
        .rounded(px(3.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(rgb(colors.link))
        .hover(move |s| s.bg(rgb(colors.hover)))
        .child(say(text))
}

pub(super) fn error(cx: &gpui::App) -> u32 {
    theme::tint(cx, "errorForeground", 0xf48771, 0xa1260d)
}

fn warning(cx: &gpui::App) -> u32 {
    theme::tint(cx, "editorWarning.foreground", 0xcca700, 0x895503)
}

fn milliseconds(micros: u64) -> String {
    format!("{:.2}ms", micros as f64 / 1000.)
}

impl Workbench {
    pub(super) fn tool_view(
        &self,
        page: &Tool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let view = match page.kind {
            Kind::Running => self.running_view(page, cx),
            Kind::Processes => self.processes_view(page, cx),
            Kind::Disassembly => self.disassembly_view(page, cx),
            Kind::Memory => self.memory_view(page, cx),
            Kind::Trust => self.trust_view(page, width, cx),
            Kind::Welcome => self.welcome_tab_view(page, width, cx),
            Kind::Notes => self.release_notes_view(cx),
            Kind::Output => self.output_preview_view(page, width, cx),
            // The form gives the keyboard to its own fields.
            Kind::Report => return self.report_view(cx).into_any_element(),
        };
        // Without the focus the keys of the window would not work here.
        view.id(("tool-page", page.kind as usize))
            .named(Role::Group, page.title().to_owned())
            .when(page.kind == Kind::Memory, |s| s.reads(self.memory_byte()))
            .track_focus(&page.focus)
            .into_any_element()
    }

    fn running_view(&self, page: &Tool, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let state = &self.developer.running;
        let command = |id: &'static str, text, cx: &mut Context<Self>| {
            link(id, text, cx).on_click(cx.listener(move |app, _, w, cx| {
                app.command(&Cmd(id), w, cx);
            }))
        };
        let profile = match state.profile.since {
            Some(_) => command(running::STOP, "Stop Profile", cx),
            None => command(running::START, "Start Profile", cx),
        };
        let count = state.list.len();
        let mut tools = row()
            .flex_wrap()
            .gap(px(2.))
            .px(px(14.))
            .py(px(8.))
            .flex_shrink_0()
            .child(profile)
            .when(state.profile.known, |s| {
                s.child(command(running::SAVE, "Save Profile…", cx))
            })
            .when(state.profile.file.is_some(), |s| {
                s.child(command(running::SHOW, "Open Profile", cx))
            });
        if state.debugger.is_none() {
            tools = tools.child(command(running::DEBUG, "Debug", cx));
        }
        let tools = tools
            .child(command(manage::RESTART, "Restart Extension Host", cx))
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(match count {
                        1 => "1 extension has started".to_owned(),
                        _ => format!("{count} extensions have started"),
                    }),
            );
        let note = |text: String| {
            row()
                .flex_shrink_0()
                .gap(px(8.))
                .px(px(22.))
                .pb(px(6.))
                .text_size(px(12.))
                .child(div().min_w_0().child(text))
        };
        let mut view = col()
            .flex_1()
            .min_h_0()
            .text_color(rgb(colors.editor_text))
            .text_size(px(13.))
            .child(tools);
        if self.host.is_none() {
            view = view.child(note("The extension host is not running.".into()));
        } else if let Some(seconds) = state.silent() {
            let reason = match state.debugger {
                Some(_) => "A debugger may have stopped it.",
                None => "An extension keeps it busy.",
            };
            let text = format!("The extension host has not responded for {seconds} s. {reason}");
            view = view.child(note(text).text_color(rgb(warning(cx))));
        }
        if let Some(address) = state.debugger.clone() {
            let copied = address.clone();
            view = view.child(
                note(format!("A Node.js debugger can attach at {address}."))
                    .child(
                        link("copy-debugger", "Copy Address", cx).on_click(cx.listener(
                            move |_, _, _, cx| {
                                clipboard::put(gpui::ClipboardItem::new_string(copied.clone()), cx);
                            },
                        )),
                    )
                    .child(
                        link("close-debugger", "Stop Waiting", cx)
                            .on_click(cx.listener(|app, _, _, _| app.stop_host_debugger())),
                    ),
            );
        }
        if state.profile.known {
            let share = |name| state.profile.shares.get(name).copied().unwrap_or_default();
            view = view.child(
                note(format!(
                    "Profile without extensions: host {}, engine {}, garbage collector {}",
                    milliseconds(share("self")),
                    milliseconds(share("program")),
                    milliseconds(share("gc")),
                ))
                .text_color(rgb(colors.dim)),
            );
        }
        if count == 0 {
            return view.child(note("No extension has started yet.".into()));
        }
        view.child(
            uniform_list(
                "running-extensions",
                count,
                cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                    range.filter_map(|ix| app.running_row(ix, cx)).collect()
                }),
            )
            .track_scroll(&page.scroll)
            .with_decoration(self.bars(&page.scroll))
            .flex_1()
            .min_h_0(),
        )
        .key_context("RunningExtensions")
    }

    fn running_row(&self, ix: usize, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let colors = theme::palette(cx);
        let state = &self.developer.running;
        let ext = state.list.get(ix)?;
        let page = self.tool_page(Kind::Running)?;
        let selected = page.selected == ext.id;
        let line = |text: String| div().truncate().text_size(px(12.)).child(translated(text));
        let origin = match ext.builtin {
            true => format!("{} · Built-in", ext.id),
            false => ext.id.clone(),
        };
        let last = match ext.trouble() {
            Some(text) => line(text).text_color(rgb(match ext.stuck {
                Some(_) => warning(cx),
                None => error(cx),
            })),
            None => line(origin.clone()).text_color(rgb(colors.dim)),
        };
        let share = state.profile.shares.get(&ext.id).copied();
        let times = col()
            .w(px(190.))
            .flex_shrink_0()
            .items_end()
            .child(line(ext.time()))
            .when(state.profile.known, |s| {
                let text = format!("Profile: {}", milliseconds(share.unwrap_or_default()));
                s.child(line(text).text_color(rgb(colors.dim)))
            });
        let mut tip = vec![origin];
        tip.extend(ext.details());
        tip.extend(ext.trouble());
        let tip: SharedString = tip.join("\n").into();
        let spoken = roles::words([
            &*ext.name,
            &*ext.version,
            ext.host.as_deref().unwrap_or_default(),
            &*ext.time(),
            &*ext.trouble().unwrap_or_default(),
        ]);
        let (click, menu, open) = (ext.id.clone(), ext.id.clone(), ext.id.clone());
        Some(
            row()
                .id(("running-extension", ix))
                .named(Role::ListItem, spoken)
                .aria_position_in_set(ix)
                .aria_selected(selected)
                .follows(selected, self)
                .w_full()
                .h(px(ROW))
                .px(px(22.))
                .gap(px(12.))
                .overflow_hidden()
                .cursor_pointer()
                .when(selected, |s| s.chosen(colors))
                .when(!selected, |s| s.hover(|s| s.hovered(colors)))
                .child(icon(
                    self.product_icons.get("extensions", icons::EXTENSIONS),
                    26.,
                    colors.dim,
                ))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            row()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(ext.name.clone()),
                                )
                                .child(
                                    line(ext.version.clone())
                                        .flex_shrink_0()
                                        .text_color(rgb(colors.dim)),
                                )
                                .children(ext.host.clone().map(|host| {
                                    line(host).flex_shrink_0().text_color(rgb(colors.dim))
                                })),
                        )
                        .child(line(ext.reason().unwrap_or_default()).text_color(rgb(colors.dim)))
                        .child(last),
                )
                .child(times)
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    app.select_tool_row(Kind::Running, &click, w, cx);
                    if event.click_count() > 1 {
                        let action = RunningAction(Step::Open, open.clone());
                        app.running_row_action(&action, w, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                        app.tool_menu(Kind::Running, &menu, event.position, w, cx);
                    }),
                )
                .into_any_element(),
        )
    }

    /// Says how long the profile has been running. A click ends it.
    pub(super) fn profile_status(
        &self,
        bar: Stateful<Div>,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(since) = self.developer.running.profile.since else {
            return bar;
        };
        let text = format!(
            "Profiling Extension Host ({} sec)",
            since.elapsed().as_secs()
        );
        let press = run(|app, w, cx| app.command(&Cmd(running::END), w, cx));
        bar.child(
            items
                .add("host-profile", row().child(text.clone()), press, cx)
                .says(text)
                .tooltip(|w, cx| Tooltip::new("Click to stop profiling.").build(w, cx))
                .tooltip_show_delay(tip_delay::delay()),
        )
    }
}
