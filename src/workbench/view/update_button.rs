//! The button for a new version in the title bar with the card below it, and
//! the card that tells what is new after an update.
use super::*;
use crate::releases::Problem;
use crate::workbench::{
    frame::mark,
    updates::{
        self, Card, Mode, Opened, State, UpdateButton, Why, amounts,
        info::{Button as Choice, Info},
    },
};
use gpui::{Animation, AnimationExt as _, App, rgba};
use gpui_kit::component::text::{TextView, TextViewState};

const WIDE: f32 = 324.;
const INFO_WIDE: f32 = 420.;
/// How long the mouse has to rest before the card opens or closes.
const REST: [u64; 2] = [220, 500];
const BELOW: f32 = 36.;

/// What is new, in a corner of the window.
pub(in crate::workbench) struct InfoCard {
    pub info: Info,
    /// The text, or one for each feature.
    texts: Vec<Entity<TextViewState>>,
    glyphs: Vec<Vec<u8>>,
    pub focus: FocusHandle,
}

impl InfoCard {
    pub fn new(info: Info, cx: &mut App) -> Self {
        let mut text = |text: &str| {
            let text = text.replace("<br>", "\n\n");
            cx.new(|cx| TextViewState::markdown(&text, cx))
        };
        let texts = match info.features.is_empty() {
            true => vec![text(&info.markdown)],
            false => info.features.iter().map(|one| text(&one.about)).collect(),
        };
        let names = match info.features.is_empty() {
            true => Default::default(),
            false => icons::names(),
        };
        let glyph = |name: &str| names.get(name).copied().unwrap_or('\u{ec10}');
        let glyphs = (info.features.iter())
            .map(|one| icons::codicon(glyph(&one.icon)).unwrap_or_default())
            .collect();
        Self {
            info,
            texts,
            glyphs,
            focus: cx.focus_handle(),
        }
    }
}

/// The parts of the card that depend on the state.
struct Words {
    title: String,
    /// A sign in front of the text.
    sign: Option<&'static str>,
    text: Option<String>,
    button: Option<(&'static str, &'static str)>,
}

fn words(state: &State, mode: Mode) -> Words {
    let told = |title: &str, sign, text: &str| Words {
        title: say(title).to_owned(),
        sign,
        text: (!text.is_empty()).then(|| phrase(text).into_owned()),
        button: None,
    };
    let act = |title: &str, label, id| Words {
        button: Some((say(label), id)),
        ..told(title, None, "")
    };
    match state {
        State::Off(Why::Chosen) => told(
            "Updates Disabled",
            Some("warn"),
            "Updates are manually disabled. Change the \"update.mode\" setting to enable.",
        ),
        State::Off(Why::Started) => told(
            "Updates Disabled",
            Some("warn"),
            "The app was started with --disable-updates.",
        ),
        State::Off(Why::Organization) => told(
            "Updates Disabled",
            Some("info"),
            "Updates are disabled by your organization.",
        ),
        State::Off(Why::Administrator) => told(
            "Updates Disabled",
            Some("warn"),
            "Updates are not available when running a user install of Code GPUI as administrator.",
        ),
        State::Idle(Some(Err(problem @ Problem::NoReleases))) => {
            told("No Release Found", Some("info"), &problem.to_string())
        }
        State::Idle(Some(Err(problem))) => {
            told("Update Error", Some("error"), &problem.to_string())
        }
        State::Idle(Some(Ok(()))) => told(
            "No Update Available",
            Some("info"),
            "There are no updates currently available.",
        ),
        State::Idle(None) => told(
            "Up to Date",
            None,
            match mode {
                Mode::Off => "Automatic updates are disabled.",
                Mode::Manual => "The app only looks for updates when you ask it to.",
                Mode::Start => "The app looks for updates after each start.",
                Mode::Always => "Automatic updates are enabled. Happy Coding!",
            },
        ),
        State::Checking => told(
            "Checking for Updates",
            None,
            "Checking for updates, please wait...",
        ),
        State::Available(_) => act("Update Available", "Download", updates::DOWNLOAD_NOW),
        State::Downloading { .. } => told("Downloading Update", None, ""),
        State::Downloaded(..) => act(
            "Update is Ready to Install",
            "Install",
            updates::INSTALL_NOW,
        ),
        State::Installing(_) => told(
            "Installing Update",
            None,
            "Installing update, please wait...",
        ),
        State::Ready(..) => act("Restart to Update", "Restart", updates::RESTART_NOW),
        State::Restarting(..) => told(
            "Restarting Code GPUI",
            None,
            "Restarting to update, please wait...",
        ),
        State::Cancelling => told(
            "Cancelling Update",
            None,
            "Cancelling update, please wait...",
        ),
    }
}

/// "Oct 9, 2026"
fn day(at: jiff::Timestamp) -> String {
    let zone = jiff::tz::TimeZone::system();
    at.to_zoned(zone).strftime("%b %-d, %Y").to_string()
}

/// The first button is the one to press.
fn card_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    main: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let label = label.into();
    let usual = |key, color: u32| rgba(theme::ink(cx, key, color << 8 | 0xff, color << 8 | 0xff));
    let hover = rgba(theme::ink(
        cx,
        "button.secondaryHoverBackground",
        0x323637ff,
        0xffffffff,
    ));
    row()
        .id(id)
        .named(Role::Button, label.clone())
        .h(px(26.))
        .px(px(12.))
        .justify_center()
        .rounded(px(4.))
        .text_size(px(12.))
        .cursor_pointer()
        .map(|s| match main {
            true => s.filled(colors).hover(|s| s.bg(rgb(colors.button_hover))),
            false => s
                .bg(usual("button.secondaryBackground", colors.hover))
                .text_color(usual("button.secondaryForeground", colors.text))
                .lined(theme::ink(cx, "button.secondaryBorder", 0, 0))
                .hover(move |s| s.bg(hover)),
        })
        .child(translated(label))
}

/// The line below a text that says how far it is. Without a share it moves.
fn progress(share: Option<f32>, cx: &App) -> gpui::AnyElement {
    let color = theme::tint(cx, "progressBar.background", 0x0078d4, 0x005fb8);
    let line = div()
        .absolute()
        .left_0()
        .bottom(px(2.))
        .h(px(1.))
        .overflow_hidden();
    let part = |share: f32| div().h_full().w(relative(share)).bg(rgb(color));
    match share {
        Some(share) => line
            .w_full()
            .bg(gpui::Hsla::from(rgb(color)).opacity(0.25))
            .child(part(share))
            .into_any_element(),
        None => line
            .w_full()
            .child(part(0.4))
            .with_animation(
                "update-progress",
                Animation::new(Duration::from_millis(1500)).repeat(),
                |line, at| line.left(relative(at - 0.2)).right_0(),
            )
            .into_any_element(),
    }
}

impl Workbench {
    pub(super) fn update_indicator(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let UpdateButton {
            label,
            share,
            asks,
            off,
        } = self.update_button(cx)?;
        let colors = theme::palette(cx);
        let text = title_color("Foreground", w, cx);
        let button = row()
            .id("update-indicator")
            .named(Role::Button, label)
            .relative()
            .h(px(22.))
            .px(px(8.))
            .mr(px(6.))
            .flex_shrink_0()
            .rounded(px(4.))
            .text_size(px(12.))
            .cursor_pointer()
            .map(|s| match asks {
                true => s.filled(colors).hover(|s| s.bg(rgb(colors.button_hover))),
                false => s
                    .text_color(rgb(if off { colors.dim } else { text }))
                    .hover(|s| s.touched(colors)),
            })
            .child(
                div()
                    .relative()
                    .child(say(label))
                    .children(share.map(|share| progress(share, cx))),
            )
            .on_hover(cx.listener(|app, over: &bool, _, cx| app.update_hover(*over, cx)))
            // A click beside the card closes it, and this one is beside it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|app, _, w, cx| {
                app.command(&Cmd(updates::INDICATOR), w, cx);
            }));
        Some(self.reachable("update-indicator", button, cx))
    }

    /// The sign at the gear: a number, or a clock while something goes on.
    pub(super) fn update_mark(&self, cx: &App) -> Option<Div> {
        let colors = theme::palette(cx);
        let (_, busy) = self.update_badge(cx)?;
        Some(match busy {
            false => looks::count_badge(1, colors),
            true => row()
                .size(px(16.))
                .justify_center()
                .rounded_full()
                .badged(colors)
                .child(icon(icons::HISTORY, 11., colors.badge_text)),
        })
    }

    /// The card follows the mouse, unless somebody has opened it for longer.
    fn update_hover(&mut self, over: bool, cx: &mut Context<Self>) {
        let card = &mut self.updates.card;
        card.timer = None;
        if card.open == Some(Opened::Kept) || card.open.is_some() == over {
            return;
        }
        let rest = Duration::from_millis(REST[usize::from(over)]);
        card.timer = Some(cx.spawn(async move |app, cx| {
            cx.background_executor().timer(rest).await;
            let _ = app.update(cx, |app, cx| {
                app.updates.card.open = over.then_some(Opened::Hovered);
                cx.notify();
            });
        }));
    }

    pub(in crate::workbench) fn open_update_card(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        self.updates.card = Card {
            open: Some(Opened::Kept),
            timer: None,
            focus: Some(focus),
        };
        cx.notify();
    }

    fn close_update_card(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let card = std::mem::take(&mut self.updates.card);
        if card
            .focus
            .is_some_and(|focus| focus.contains_focused(w, cx))
        {
            self.focus_editor(w, cx);
        }
        cx.notify();
    }

    /// What floats below the title bar.
    pub(super) fn update_cards(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let shown = self.update_button(cx).is_some() && self.updates.card.open.is_some();
        let card = shown.then(|| self.update_card(cx));
        let info = self.updates.info.as_ref();
        let info = info.map(|card| self.update_info_card(card, w, cx));
        if card.is_none() && info.is_none() {
            return None;
        }
        Some(
            div()
                .absolute()
                .top(px(BELOW))
                .right(px(8.))
                .child(match (card, info) {
                    (Some(card), _) => card,
                    (None, info) => info?,
                }),
        )
    }

    fn update_frame(&self, id: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        col()
            .id(id)
            .occlude()
            .children(webview_cutout(cx))
            .rounded(px(8.))
            .raised(colors)
            .bg(rgb(colors.picker))
            .border_1()
            .border_color(rgb(colors.input_border))
            .text_color(rgb(colors.dim))
            .text_size(px(12.))
            .line_height(px(18.))
    }

    fn update_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (state, current, mode) = self.update_facts(cx);
        let Words {
            title,
            sign,
            text,
            button,
        } = words(state, mode);
        let release = state.release().cloned();
        let loading = match state {
            State::Downloading {
                release,
                progress,
                since,
                ..
            } => {
                let total = release.package.as_ref().map_or(0, |package| package.size);
                Some((progress.done(), total, since.elapsed()))
            }
            _ => None,
        };
        let current = current.to_string();
        let colors = theme::palette(cx);
        let version = release.as_ref().map(|one| one.version.to_string());
        let day = release.and_then(|release| release.published).map(day);
        let facts = col()
            .justify_center()
            .child(
                div()
                    .mb(px(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(colors.text))
                    .child(crate::workbench::frame::APP),
            )
            .child(self.version_line("current", "Current Version", &current, cx))
            .children(
                version
                    .as_ref()
                    .map(|version| self.version_line("latest", "Latest Version", version, cx)),
            )
            .children(day.map(|day| translated(format!("Released {day}"))));
        let notes_of = version.unwrap_or(current);
        let notes = card_button("update-notes", "Release Notes", false, cx).on_click(cx.listener(
            move |app, _, w, cx| {
                app.close_update_card(w, cx);
                app.update_command(updates::NOTES, &json!([notes_of]), w, cx);
            },
        ));
        let button = button.map(|(label, id)| {
            let button = card_button("update-step", label, true, cx).on_click(cx.listener(
                move |app, _, w, cx| {
                    app.close_update_card(w, cx);
                    app.command(&Cmd(id), w, cx);
                },
            ));
            self.reachable("update-step", button, cx)
        });
        let logo = gpui::img(mark::LARGE.clone())
            .size(px(40.))
            .flex_shrink_0()
            .mt(px(4.));
        let card = self
            .update_frame("update-card", cx)
            .named(Role::Dialog, title.clone())
            .w(px(WIDE))
            .p(px(12.))
            .gap(px(12.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(13.))
                    .text_color(rgb(colors.text))
                    .child(translated(title)),
            )
            .child(row().items_start().gap(px(12.)).child(logo).child(facts))
            .children(loading.map(|(done, total, passed)| amount(done, total, passed, cx)))
            .children(text.map(|text| {
                let sign = sign.map(|sign| looks::severity(sign, cx).mt(px(1.)));
                row()
                    .items_start()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .children(sign)
                    .child(div().flex_1().min_w_0().child(translated(text)))
            }))
            .child(
                row()
                    .gap(px(8.))
                    .child(self.reachable("update-notes", notes, cx))
                    .child(spacer())
                    .children(button),
            )
            .on_hover(cx.listener(|app, over: &bool, _, cx| app.update_hover(*over, cx)))
            .on_mouse_down_out(cx.listener(|app, _, w, cx| app.close_update_card(w, cx)))
            .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    app.close_update_card(w, cx);
                }
            }));
        match &self.updates.card.focus {
            Some(focus) => card.track_focus(focus),
            None => card,
        }
    }

    /// "Latest Version: 1.2.3" and a button to copy the number.
    fn version_line(
        &self,
        id: &'static str,
        title: &str,
        version: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let number = version.to_owned();
        let copy = div()
            .id(id)
            .named(Role::Button, "Copy")
            .cursor_pointer()
            .invisible()
            .group_hover(id, |s| s.visible())
            .child(icon(icons::drawn('\u{ebcc}'), 13., colors.dim))
            .on_click(cx.listener(move |app, _, _, cx| app.copy_text(number.clone(), cx)));
        row()
            .group(id)
            .gap(px(4.))
            .child(translated(format!("{title}: {version}")))
            .child(copy)
    }

    /// Shows a card with what a text describes. Without one it is about this
    /// version.
    pub(in crate::workbench) fn show_update_info(
        &mut self,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.update_facts(cx).1.clone();
        let own = || updates::notes::one(&current).unwrap_or_default();
        let mut info = updates::info::read(match text.trim() {
            "" => own(),
            _ => text,
        });
        if info.markdown.trim().is_empty() && info.features.is_empty() {
            return;
        }
        if info.buttons.is_empty() {
            info.buttons.push(Choice {
                label: "Release Notes".into(),
                command: updates::NOTES.into(),
                args: vec![json!(current.to_string())],
                secondary: true,
            });
        }
        let title = || format!("New in {current}");
        info.title = Some(info.title.unwrap_or_else(title));
        let card = InfoCard::new(info, cx);
        w.focus(&card.focus, cx);
        self.updates.info = Some(card);
        cx.notify();
    }

    fn close_update_info(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let card = self.updates.info.take();
        if card.is_some_and(|card| card.focus.contains_focused(w, cx)) {
            self.focus_editor(w, cx);
        }
        cx.notify();
    }

    fn update_text(&self, state: &Entity<TextViewState>, cx: &mut Context<Self>) -> TextView {
        let app = cx.weak_entity();
        TextView::new(state).on_link_click(move |url, _, w, cx| {
            if url.starts_with("https://") || url.starts_with("http://") {
                let _ = app.update(cx, |app, cx| {
                    app.open_page(url, sites::From::Elsewhere, false, w, cx);
                });
            }
        })
    }

    fn update_info_card(
        &self,
        card: &InfoCard,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let info = &card.info;
        let size = w.viewport_size();
        let title = info.title.clone().unwrap_or_default();
        let features = card.glyphs.iter().zip(&info.features).zip(&card.texts);
        let features: Vec<_> = features
            .map(|((glyph, feature), text)| {
                row()
                    .items_start()
                    .gap(px(12.))
                    .child(icon(glyph, 16., colors.text).mt(px(1.)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(colors.text))
                                    .child(feature.title.clone()),
                            )
                            .child(self.update_text(text, cx)),
                    )
            })
            .collect();
        let body = match features.is_empty() {
            true => div()
                .text_color(rgb(colors.text))
                .children(card.texts.first().map(|text| self.update_text(text, cx))),
            false => col().gap(px(12.)).children(features),
        };
        let alone = info.buttons.len() == 1;
        let buttons = info.buttons.iter().enumerate().map(|(ix, choice)| {
            let (id, args) = (choice.command.clone(), choice.args.clone());
            let button = card_button(
                ("update-choice", ix),
                choice.label.clone(),
                !choice.secondary,
                cx,
            )
            .when(alone, |s| s.flex_1())
            .when(!alone && ix == 0 && choice.secondary, |s| s.mr_auto())
            .on_click(cx.listener(move |app, _, w, cx| {
                app.close_update_info(w, cx);
                app.invoke_binding(&id, args.first().cloned(), None, w, cx);
            }));
            self.reachable(format!("update-choice-{ix}"), button, cx)
        });
        let buttons: Vec<_> = buttons.collect();
        let close = tool_button("update-info-close", "Close", cx)
            .child(icon(icons::CLOSE, 16., colors.icon))
            .on_click(cx.listener(|app, _, w, cx| app.close_update_info(w, cx)));
        self.update_frame("update-info", cx)
            .named(Role::Dialog, title.clone())
            .track_focus(&card.focus)
            .w(px(INFO_WIDE).min((size.width - px(16.)).max(px(0.))))
            .max_h((size.height - px(80.)).max(px(120.)))
            .child(
                row()
                    .items_start()
                    .px(px(16.))
                    .pt(px(14.))
                    .gap(px(8.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(10.))
                            .children(info.badge.clone().map(|badge| {
                                row().child(
                                    div()
                                        .px(px(8.))
                                        .rounded(px(4.))
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .badged(colors)
                                        .child(badge),
                                )
                            }))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(16.))
                                    .line_height(px(21.))
                                    .text_color(rgb(colors.text))
                                    .child(translated(title)),
                            ),
                    )
                    .child(close),
            )
            .child(
                div()
                    .id("update-info-body")
                    .flex_1()
                    .min_h_0()
                    .px(px(16.))
                    .py(px(12.))
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(
                row()
                    .px(px(16.))
                    .pb(px(16.))
                    .gap(px(8.))
                    .justify_end()
                    .children(buttons),
            )
            .on_mouse_down_out(cx.listener(|app, _, w, cx| app.close_update_info(w, cx)))
            .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    app.close_update_info(w, cx);
                }
            }))
    }
}

/// A bar, how much of it is done, and how long it takes.
fn amount(done: u64, total: u64, passed: Duration, cx: &App) -> Div {
    let color = theme::tint(cx, "progressBar.background", 0x0078d4, 0x005fb8);
    let percent = amounts::percent(done, total);
    let (speed, left) = amounts::pace(done, total, passed);
    let ends = |start: String, end: String| row().justify_between().child(start).child(end);
    let sizes = format!("{} / {}", amounts::bytes(done), amounts::bytes(total));
    col()
        .child(
            div()
                .h(px(4.))
                .mb(px(4.))
                .rounded(px(4.))
                .overflow_hidden()
                .bg(gpui::Hsla::from(rgb(color)).opacity(0.3))
                .child(
                    div()
                        .h_full()
                        .w(relative(percent as f32 / 100.))
                        .rounded(px(4.))
                        .bg(rgb(color)),
                ),
        )
        .child(ends(format!("{percent}%"), sizes))
        .when(speed.is_some() || left.is_some(), |s| {
            s.child(ends(left.unwrap_or_default(), speed.unwrap_or_default()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_says_what_went_wrong() {
        let failed = State::Idle(Some(Err(Problem::Full)));
        let card = words(&failed, Mode::Manual);
        assert_eq!(
            (card.title.as_str(), card.sign),
            ("Update Error", Some("error"))
        );
        assert!(card.text.unwrap().starts_with("The disk is full."));
        assert!(card.button.is_none());
        let nothing = State::Idle(Some(Err(Problem::NoReleases)));
        assert_eq!(words(&nothing, Mode::Manual).sign, Some("info"));
        let quiet = words(&State::Idle(None), Mode::Manual);
        assert_eq!((quiet.title.as_str(), quiet.sign), ("Up to Date", None));
        let day = day("2026-10-09T12:00:00Z".parse().unwrap());
        assert_eq!(day, "Oct 9, 2026");
    }
}
