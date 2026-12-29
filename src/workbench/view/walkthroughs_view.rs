//! Draws walkthroughs: their list on the start page, and the steps of one with
//! something to look at beside them.
use super::*;
use crate::workbench::{
    developer::tool::Tool,
    empty_view::{Line, Node},
    locale::phrase,
    walkthroughs::{Files, Guide, Media, SHOWN, Step, art, first_line},
};
use gpui_kit::component::text::TextView;

/// With less room, pictures and keys go below the steps.
const WIDE: f32 = 760.;
const STARTUP: &str = "Show welcome page on startup";

/// Something that is not a button in a list, such as "More…".
pub(super) fn link(
    id: impl Into<gpui::ElementId>,
    text: &'static str,
    cx: &gpui::App,
) -> Stateful<Div> {
    link_as(id, text, say(text), cx)
}

/// The same with an arrow or something else that needs no words.
fn link_as(
    id: impl Into<gpui::ElementId>,
    name: &'static str,
    shown: impl Into<SharedString>,
    cx: &gpui::App,
) -> Stateful<Div> {
    div()
        .id(id)
        .text_color(rgb(theme::palette(cx).link))
        .cursor_pointer()
        .link(name, cx)
        .child(shown.into())
}

/// How far somebody is, in words.
fn progress_words((steps, done): (usize, usize)) -> String {
    let text = match done {
        0 => return String::new(),
        _ if done == steps => format!("All {steps} steps complete!"),
        _ => format!("{done} of {steps} steps complete"),
    };
    phrase(&text).into_owned()
}

impl Workbench {
    /// The list on the start page.
    pub(super) fn guide_list(&self, cx: &mut Context<Self>) -> Option<Div> {
        let guides = self.guides.list();
        if guides.is_empty() {
            return None;
        }
        let most = if self.guides.all { usize::MAX } else { SHOWN };
        let more = guides.len() > most;
        let rows: Vec<_> = (guides.into_iter().take(most).enumerate())
            .map(|(ix, guide)| self.guide_row(ix, guide, cx))
            .collect();
        let list = col()
            .gap(px(8.))
            .mb(px(24.))
            .child(roles::title("Walkthroughs").text_size(px(18.)))
            .children(rows)
            .when(more, |s| {
                let more =
                    link("guides-more", say("More…"), cx).on_click(cx.listener(|app, _, _, cx| {
                        app.guides.all = true;
                        cx.notify();
                    }));
                s.child(self.reachable("guides-more", more, cx))
            });
        Some(list)
    }

    /// Below the start page: whether new windows show it.
    pub(super) fn startup_box(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let on = self.starts_with_page();
        let square = row()
            .size(px(16.))
            .flex_shrink_0()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(rgb(colors.input_border))
            .bg(rgb(colors.input))
            .when(on, |s| s.child(icon(&icons::CHECK, 14., colors.text)));
        let line = row()
            .id("startup-page")
            .ticked(Role::CheckBox, STARTUP, on)
            .mt(px(30.))
            .gap(px(8.))
            .self_center()
            .text_color(rgb(colors.dim))
            .cursor_pointer()
            .child(square)
            .child(say(STARTUP))
            .on_click(cx.listener(|app, _, _, cx| app.toggle_start_page(cx)));
        self.reachable("startup-page", line, cx)
    }

    fn guide_icon(&self, guide: &Guide, size: f32, cx: &gpui::App) -> gpui::AnyElement {
        let color = theme::palette(cx).link;
        match &guide.icon {
            Some(path) => gpui::img(path.clone())
                .size(px(size))
                .flex_shrink_0()
                .into_any_element(),
            None => icon(
                self.product_icons.get("mortar-board", &icons::GUIDE),
                size,
                color,
            )
            .into_any_element(),
        }
    }

    fn guide_row(&self, ix: usize, guide: &Guide, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let id = guide.id.clone();
        let (steps, done) = self.progress(guide);
        let badge = |text: &'static str| {
            div()
                .flex_shrink_0()
                .px(px(5.))
                .rounded(px(3.))
                .text_size(px(11.))
                .bg(rgb(colors.badge))
                .text_color(rgb(colors.badge_text))
                .child(say(text))
        };
        let news = self.guides.news(guide).map(|news| news.label());
        let recommended = guide.featured.then_some(say("Recommended"));
        let text = first_line(&guide.description);
        let title = say(&guide.title).to_owned();
        let spoken = roles::words(
            [&*title, &progress_words((steps, done))]
                .into_iter()
                .chain(news.into_iter().chain(recommended).map(say)),
        );
        let hide = {
            let id = id.clone();
            let key = SharedString::from(format!("guide-hide-{id}"));
            // Tab goes from the guide to it, so it shows as soon as the guide
            // has the keyboard.
            let guide = SharedString::from(format!("guide-{id}"));
            let reached = self.reached(&key) || self.reached(&guide);
            let hide = row()
                .id("hide")
                .named(Role::Button, "Hide")
                .size(px(18.))
                .flex_shrink_0()
                .justify_center()
                .rounded(px(3.))
                .when(!reached, |s| {
                    s.invisible().group_hover("guide", |s| s.visible())
                })
                .hover(|s| s.bg(rgb(colors.hover)))
                .tooltip(|w, cx| Tooltip::new("Hide").build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .child(icon(
                    self.product_icons.get("close", icons::CLOSE),
                    14.,
                    colors.dim,
                ))
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.hide_guide(&id, cx);
                }));
            self.reachable(key, hide, cx)
        };
        let name = row()
            .gap(px(8.))
            .child(self.guide_icon(guide, 18., cx))
            .child(div().min_w_0().truncate().child(title))
            .children(news.into_iter().chain(recommended).map(badge))
            .child(spacer())
            .child(hide);
        let share = done as f32 / steps.max(1) as f32;
        let item = col()
            .id(("guide", ix))
            .named(Role::Button, spoken)
            .aria_description(text.clone())
            .group("guide")
            .relative()
            .w_full()
            .gap(px(3.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(4.))
            .bg(rgb(colors.input))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(colors.hover)))
            .child(name)
            // The first ones tell what they are about, as there is room.
            .when(ix < 2 && !text.is_empty(), |s| {
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim))
                        .child(text),
                )
            })
            .when(done > 0, |s| {
                let bar = div()
                    .h_full()
                    .w(gpui::relative(share))
                    .bg(rgb(colors.button));
                let track = div().w_full().h(px(3.)).mt(px(4.)).rounded_full();
                s.child(track.overflow_hidden().bg(rgb(colors.border)).child(bar))
            })
            .on_click(cx.listener(move |app, _, w, cx| app.show_guide(&id, w, cx)));
        self.reachable(format!("guide-{}", guide.id), item, cx)
    }

    /// How many steps there are, and how many of them are done.
    fn progress(&self, guide: &Guide) -> (usize, usize) {
        let steps = guide.shown(self.has_folder());
        steps.fold((0, 0), |(all, done), step| {
            (all + 1, done + usize::from(self.guides.is_done(step)))
        })
    }

    pub(super) fn welcome_tab_view(&self, page: &Tool, width: f32, cx: &mut Context<Self>) -> Div {
        let view = col().flex_1().min_h_0();
        match self.guides.current() {
            Some(guide) => view.child(self.guide_view(guide, page, width, cx)),
            None => view.child(self.welcome(true, width, cx)),
        }
    }

    fn guide_view(
        &self,
        guide: &Guide,
        page: &Tool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let wide = width >= WIDE;
        let glyphs = &self.guides.glyphs;
        let steps: Vec<_> = guide.shown(self.has_folder()).collect();
        let chosen = steps.iter().find(|step| step.id == page.selected).copied();
        let shown = format!("‹ {}", say("Welcome"));
        let back = link_as("guide-back", say("Welcome"), shown, cx)
            .on_click(cx.listener(|app, _, w, cx| app.show_guides(w, cx)));
        let mut left = col()
            .gap(px(10.))
            .min_w_0()
            .child(row().child(self.reachable("guide-back", back, cx)))
            .child(
                row()
                    .gap(px(12.))
                    .mt(px(8.))
                    .child(self.guide_icon(guide, 32., cx))
                    .child(
                        roles::title(guide.title.clone())
                            .min_w_0()
                            .text_size(px(24.))
                            .line_height(px(32.)),
                    ),
            );
        for (index, line) in guide.description.iter().enumerate() {
            let line = self.empty_view_text("guide-about", index, line, true, glyphs, cx);
            left = left.child(line);
        }
        for (ix, step) in steps.iter().enumerate() {
            let chosen = step.id == page.selected;
            left = left.child(self.guide_step(ix, step, chosen, cx));
        }
        let finish = link("guide-finish", say("Mark Done"), cx)
            .on_click(cx.listener(|app, _, w, cx| app.finish_guide(w, cx)));
        let next = self.next_guide().map(|guide| {
            let id = guide.id.clone();
            let shown = format!("{} ›", say("Next Section"));
            let next = link_as("guide-next", say("Next Section"), shown, cx)
                .on_click(cx.listener(move |app, _, w, cx| app.show_guide(&id, w, cx)));
            self.reachable("guide-next", next, cx)
        });
        left = left.child(
            row()
                .mt(px(10.))
                .gap(px(24.))
                .child(self.reachable("guide-finish", finish, cx))
                .children(next),
        );
        let media = chosen.and_then(|step| step.media.as_ref());
        let media = media.map(|media| self.guide_media(media, cx));
        let body = match wide {
            true => row()
                .items_start()
                .gap(px(40.))
                .child(left.w(px(width * 0.42)).flex_shrink_0())
                .child(div().flex_1().min_w_0().pt(px(40.)).children(media)),
            false => col().gap(px(20.)).child(left).children(media),
        };
        div()
            .id("guide-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.guides.scroll)
            .text_size(px(13.))
            .text_color(rgb(colors.editor_text))
            .child(body.w_full().px(px(28.)).py(px(24.)))
    }

    fn guide_step(
        &self,
        ix: usize,
        step: &Step,
        chosen: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let done = self.guides.is_done(step);
        let id = step.id.clone();
        let name = say(&step.title).to_owned();
        let state = match done {
            true => format!("{name}: Completed"),
            false => format!("{name}: Not completed"),
        };
        let mark = row()
            .id("done")
            .ticked(Role::CheckBox, phrase(&state).into_owned(), done)
            .size(px(18.))
            .flex_shrink_0()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(rgb(if done { colors.button } else { colors.dim }))
            .when(done, |s| {
                s.bg(rgb(colors.button))
                    .child(icon(&icons::CHECK, 12., colors.button_text))
            })
            .tooltip(move |w, cx| {
                let text = if done {
                    "Mark as Not Done"
                } else {
                    say("Mark as Done")
                };
                Tooltip::new(text).build(w, cx)
            })
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener({
                let id = id.clone();
                move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.finish_step(&id, !done, cx);
                }
            }));
        let mark = self.reachable(format!("guide-done-{id}"), mark, cx);
        let title = row().gap(px(10.)).child(mark).child(
            div()
                .min_w_0()
                .when(chosen, |s| s.font_weight(FontWeight::SEMIBOLD))
                .child(name.clone()),
        );
        let mut item = col()
            .id(("guide-step", ix))
            .named(Role::Button, name)
            .aria_expanded(chosen)
            .follows(chosen, self)
            .w_full()
            .gap(px(8.))
            .px(px(12.))
            .py(px(9.))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(if chosen { colors.border } else { colors.editor }))
            .child(title);
        if !chosen {
            return item
                .cursor_pointer()
                .hover(|s| s.bg(rgb(colors.hover)))
                .on_click(cx.listener(move |app, _, w, cx| app.select_guide_step(&id, w, cx)));
        }
        let (scroll, reveal) = (self.guides.scroll.clone(), self.guides.reveal.clone());
        item = item.relative().bg(rgb(colors.input)).child(
            gpui::canvas(
                move |step, w, _| {
                    if reveal.take() && show_step(&scroll, step) {
                        w.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        for (index, line) in step.lines.iter().enumerate() {
            let line = match line.nodes.as_slice() {
                [node] if line.button => self.guide_button(&id, index, node, cx),
                _ => self.guide_line(&id, index, line, cx),
            };
            item = item.child(line.ml(px(28.)));
        }
        item
    }

    fn guide_line(&self, step: &str, index: usize, line: &Line, cx: &mut Context<Self>) -> Div {
        let view = format!("guide-{step}");
        let text = self.empty_view_text(&view, index, line, true, &self.guides.glyphs, cx);
        div().child(text)
    }

    /// A button, and below it the key that does the same.
    fn guide_button(&self, step: &str, index: usize, node: &Node, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let button = row()
            .id(("guide-button", index))
            .h(px(26.))
            .px(px(12.))
            .gap(px(5.))
            .filled(colors)
            .rounded(px(3.))
            .hover(|s| s.bg(rgb(colors.button_hover)));
        let glyphs = &self.guides.glyphs;
        let button = self.status_label(button, &node.parts, glyphs, colors.button_text);
        let button = button.named(Role::Button, empty_view::node_words(node));
        let button = self.empty_view_link(button, node, true, cx);
        let button = self.reachable(format!("guide-{step}-{index}"), button, cx);
        let command = node
            .href
            .as_deref()
            .and_then(|href| href.strip_prefix("command:"));
        let command = command.map(|id| id.trim_start_matches("toSide:"));
        let keys = command.map(|id| self.command_keys(id, cx));
        col().gap(px(5.)).items_start().child(button).children(
            keys.filter(|keys| !keys.is_empty()).map(|keys| {
                let tip = say("Tip: Use keyboard shortcut ");
                roles::said(format!("{tip}{keys}"))
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
            }),
        )
    }

    pub(in crate::workbench) fn command_keys(&self, id: &str, cx: &gpui::App) -> String {
        let id = menus::user::canonical(id);
        let own = COMMANDS.iter().find(|entry| entry.0 == id);
        self.palette_shortcut(id, own.map_or("", |entry| entry.2), cx)
    }

    fn guide_media(&self, media: &Media, cx: &mut Context<Self>) -> gpui::AnyElement {
        let kind = cx.global::<theme::Active>().kind.clone();
        let pick = |files: &Option<Files>| -> Option<PathBuf> {
            files.as_ref()?.pick(&kind).map(Path::to_owned)
        };
        let colors = theme::palette(cx);
        let instead = |alt: &Option<String>| {
            let text = alt.clone().filter(|text| !text.is_empty());
            div()
                .text_color(rgb(colors.dim))
                .children(text.map(roles::said))
                .into_any_element()
        };
        // What an extension says about its picture is for those who can't see it.
        let picture = |source: gpui::ImageSource, alt: &Option<String>| {
            let shown = gpui::img(source)
                .w_full()
                .max_h(px(600.))
                .object_fit(gpui::ObjectFit::Contain);
            let alt = alt.clone().filter(|text| !text.is_empty());
            div()
                .id("guide-picture")
                .w_full()
                .when_some(alt, |s, alt| s.named(Role::Image, alt))
                .child(shown)
                .into_any_element()
        };
        match media {
            Media::Keys(keys) => self.guide_keys(keys, cx).into_any_element(),
            Media::Image { files, alt } => match pick(files) {
                Some(path) => picture(path.into(), alt),
                None => instead(alt),
            },
            Media::Svg { files, alt } => {
                match pick(files).and_then(|path| self.guides.art.drawing(&path, cx)) {
                    Some(art::Shown::Drawing(image)) => picture(image.into(), alt),
                    _ => instead(alt),
                }
            }
            Media::Markdown { files, root } => {
                let Some(path) = pick(files) else {
                    return instead(&None);
                };
                match self.guides.art.text(&path, cx) {
                    Some(art::Shown::Text(text)) => guide_text(&text, root.clone(), path, cx),
                    _ => instead(&None),
                }
            }
            Media::Video { files, poster, alt } => {
                let play = pick(files).map(|path| {
                    row()
                        .id("guide-video")
                        .named(Role::Button, "Play Video")
                        .h(px(26.))
                        .px(px(12.))
                        .filled(colors)
                        .rounded(px(3.))
                        .hover(|s| s.bg(rgb(colors.button_hover)))
                        .child("Play Video")
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.open_file(&path, None, w, cx);
                        }))
                });
                let play = play.map(|play| self.reachable("guide-video", play, cx));
                col()
                    .gap(px(12.))
                    .items_start()
                    .children(pick(poster).map(|path| picture(path.into(), &None)))
                    .children(alt.clone().map(roles::said))
                    .children(play)
                    .into_any_element()
            }
        }
    }

    /// Commands with their keys. A click runs one.
    fn guide_keys(&self, keys: &[(&'static str, &'static str)], cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        col()
            .w_full()
            .max_w(px(460.))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(colors.border))
            .children(keys.iter().enumerate().map(|(ix, (id, text))| {
                let id = *id;
                let label = self.command_keys(id, cx);
                let line = row()
                    .id(("guide-key", ix))
                    .named(Role::Button, roles::words([*text, &label]))
                    .w_full()
                    .gap(px(16.))
                    .px(px(14.))
                    .py(px(10.))
                    .when(ix > 0, |s| s.border_t_1().border_color(rgb(colors.border)))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .child(div().min_w_0().child(*text))
                    .child(spacer())
                    .when(!label.is_empty(), |s| {
                        s.child(
                            div()
                                .flex_shrink_0()
                                .px(px(6.))
                                .rounded(px(3.))
                                .bg(rgb(colors.input))
                                .border_1()
                                .border_color(rgb(colors.input_border))
                                .text_size(px(12.))
                                .child(label),
                        )
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.follow_empty_view(&format!("command:{id}"), w, cx);
                    }));
                self.reachable(format!("guide-key-{id}"), line, cx)
            }))
    }
}

/// Scroll so that a step is visible.
pub(super) fn show_step(scroll: &gpui::ScrollHandle, step: gpui::Bounds<gpui::Pixels>) -> bool {
    let view = scroll.bounds();
    let by = distance(
        (view.top().into(), view.bottom().into()),
        (step.top().into(), step.bottom().into()),
    );
    let mut offset = scroll.offset();
    offset.y += px(by);
    scroll.set_offset(offset);
    by != 0.
}

/// How far a step has to move into the view. Its start matters more.
fn distance(view: (f32, f32), step: (f32, f32)) -> f32 {
    let up = (view.1 - step.1).min(0.);
    up.max(view.0 - step.0)
}

/// A text of the extension. Its pictures come from the extension too.
fn guide_text(
    text: &Entity<gpui_kit::component::text::TextViewState>,
    root: PathBuf,
    path: PathBuf,
    cx: &Context<Workbench>,
) -> gpui::AnyElement {
    let owner = cx.weak_entity();
    TextView::new(text)
        .selectable(true)
        .image_source(move |url| match art::picture(&root, &path, url) {
            Some(path) => gpui::ImageSource::from(path),
            None => gpui::ImageSource::from(|_: &mut Window, _: &mut gpui::App| {
                let error = "The extension has no such picture.";
                Some(Err(gpui::ImageCacheError::Asset(error.into())))
            }),
        })
        .link(|link, _| {
            if link.url.starts_with("command:") {
                return Some(link.clone());
            }
            let url = crate::registry::details::https_link(&link.url)?;
            Some(link.clone().url(url))
        })
        .on_link_click(move |url, _, w, cx| {
            let _ = owner.update(cx, |app, cx| app.follow_empty_view(url, w, cx));
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::distance;

    #[test]
    fn a_step_outside_of_the_view_moves_into_it() {
        let view = (100., 500.);
        assert_eq!(distance(view, (120., 300.)), 0.);
        assert_eq!(distance(view, (450., 550.)), -50.);
        assert_eq!(distance(view, (40., 90.)), 60.);
        // Too large for the view.
        assert_eq!(distance(view, (200., 900.)), -100.);
        assert_eq!(distance(view, (50., 900.)), 50.);
    }
}
