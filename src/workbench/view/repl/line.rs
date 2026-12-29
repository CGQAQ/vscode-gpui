//! What is in a row of the Debug Console: a line with its styles, links and the
//! place that wrote it, or a value inside of it.
use super::*;
use crate::workbench::{
    debug::links::{Links, Target, fill},
    repl::{
        Tone,
        ansi::{Effect, Ink, Style},
    },
    view::debug::values::color_of,
};
use gpui::{
    AnyElement, App, FontStyle, FontWeight, Hsla, InteractiveText, StrikethroughStyle,
    UnderlineStyle,
};
use host::debug::Place;
use std::{rc::Rc, sync::LazyLock};

static TYPED: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea9f}').unwrap());

fn ink(ink: Ink, surface: u32, cx: &App) -> Hsla {
    let color = match ink {
        Ink::Rgb(red, green, blue) => u32::from_be_bytes([0, red, green, blue]),
        Ink::Named(number) => {
            let colors = cx.global::<theme::Active>().terminal;
            let color = colors.resolve(vt100::Color::Idx(number), colors.fg, false);
            crate::terminal::readable(color, surface, 4.)
        }
    };
    rgb(color).into()
}

/// How a style looks. There is nothing here for text that blinks, and all of
/// it has the same font and size.
pub(in crate::workbench::view) fn look(
    style: &Style,
    plain: Hsla,
    surface: u32,
    cx: &App,
) -> HighlightStyle {
    let ink = |color: Option<Ink>| color.map(|color| ink(color, surface, cx));
    let has = |effect| style.has(effect);
    let light = match (has(Effect::Hidden), has(Effect::Dim)) {
        (true, _) => Some(0.),
        (_, true) => Some(0.4),
        _ => None,
    };
    let color = ink(style.text);
    let line = |color| UnderlineStyle {
        thickness: px(1.),
        color,
        wavy: false,
    };
    HighlightStyle {
        color: light.map_or(color, |light| Some(color.unwrap_or(plain).opacity(light))),
        background_color: ink(style.ground),
        font_weight: has(Effect::Bold).then_some(FontWeight::BOLD),
        font_style: has(Effect::Italic).then_some(FontStyle::Italic),
        underline: (has(Effect::Underline) || has(Effect::DoubleUnderline))
            .then(|| line(ink(style.line))),
        strikethrough: has(Effect::StrikeThrough).then(|| StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
        fade_out: None,
    }
}

/// What the tip of a link says.
pub(in crate::workbench::view) fn link_tip() -> String {
    let key = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    format!("{key} + click to follow link")
}

/// The name of the file and the line, as in Code - OSS.
pub(super) fn place_label(place: &Place) -> String {
    let name = place.name.rsplit(['/', '\\']).next().unwrap_or_default();
    format!("{name}:{}", place.line)
}

/// Links open with the key that also opens them in the terminal.
pub(in crate::workbench::view) fn linked(
    id: gpui::ElementId,
    words: StyledText,
    links: &Rc<Links>,
    cx: &mut Context<Workbench>,
) -> InteractiveText {
    let ranges = links.iter().map(|(range, _)| range.clone()).collect();
    let (app, targets) = (cx.weak_entity(), links.clone());
    InteractiveText::new(id, words).on_click(ranges, move |at, w, cx| {
        if w.modifiers().secondary(cx) {
            let target = &targets[at].1;
            let _ = app.update(cx, |app, cx| app.open_debug_link(target, w, cx));
        }
    })
}

impl Workbench {
    fn line_color(line: &Line, surface: u32, cx: &App) -> u32 {
        let name = match line.tone {
            Tone::Plain | Tone::Note | Tone::Typed => return theme::palette(cx).text,
            Tone::Info => "debugConsole.infoForeground",
            Tone::Warning => "debugConsole.warningForeground",
            Tone::Error => "debugConsole.errorForeground",
            Tone::Value => color_of(line.kind.as_deref(), &line.text),
        };
        theme::named(cx, name, surface)
    }

    /// The text of a line. Links open with the key that also opens them in
    /// the terminal.
    pub(super) fn console_text(&self, id: u64, line: &Line, cx: &mut Context<Self>) -> AnyElement {
        let surface = theme::palette(cx).panel;
        let color = Self::line_color(line, surface, cx);
        let (text, runs) = match &line.short {
            Some((text, runs)) => (text, runs),
            None => (&line.text, &line.runs),
        };
        let mark = HighlightStyle {
            background_color: Some(gpui::rgba(0xea5c_0055).into()),
            ..HighlightStyle::default()
        };
        let under = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                ..UnderlineStyle::default()
            }),
            ..HighlightStyle::default()
        };
        let links = line.links.get().cloned().unwrap_or_else(|| {
            let (mut links, all) = match line.tone {
                Tone::Typed | Tone::Note => (Links::new(), true),
                _ => self.debug_links(text),
            };
            if let Some((session, id)) = &line.leads {
                let target = Target::Value(Some(session.clone()), *id);
                links = fill(&links, text.len(), &target);
            }
            let links = Rc::new(links);
            if all {
                let _ = line.links.set(links.clone());
            }
            links
        });
        let plain = rgb(color).into();
        let styles = runs
            .iter()
            .map(|(range, style)| (range.clone(), look(style, plain, surface, cx)));
        let named = links.iter().map(|(range, _)| (range.clone(), under));
        let places = self.repl.found_in(text).into_iter().map(|at| (at, mark));
        let styles = gpui::combine_highlights(styles, named);
        let styles: Vec<_> = gpui::combine_highlights(styles, places).collect();
        let words = StyledText::new(text.clone()).with_highlights(styles);
        let holder = div()
            .text_color(rgb(color))
            .when(line.tone == Tone::Note, Styled::italic);
        if links.is_empty() {
            return holder.child(words).into_any_element();
        }
        let spots: Vec<_> = links.iter().map(|(range, _)| range.clone()).collect();
        let words = linked(("console-text", id).into(), words, &links, cx);
        let words = words.tooltip(move |at, w, cx| {
            let tip = Tooltip::new(link_tip());
            (spots.iter().any(|range| range.contains(&at))).then(|| tip.build(w, cx))
        });
        holder.child(words).into_any_element()
    }

    /// The icon before what the user typed.
    pub(super) fn typed_icon(&self, cx: &App) -> Div {
        let surface = theme::palette(cx).panel;
        let color = theme::named(cx, "debugConsoleInputIcon.foreground", surface);
        let glyph = (self.product_icons).get("debug-console-evaluation-input", &TYPED);
        div()
            .flex_shrink_0()
            .pt(px(1.))
            .child(icon(glyph, 14., color))
    }

    /// The line of the program that wrote something, at the right.
    pub(super) fn line_place(&self, place: &Place, cx: &mut Context<Self>) -> Stateful<Div> {
        let surface = theme::palette(cx).panel;
        let whole = match &place.path {
            Some(path) => workspace::full_label(path),
            None => place.name.clone(),
        };
        let tip = format!("{whole}:{}", place.line);
        let target = place.clone();
        div()
            .id("source")
            .role(Role::Link)
            .says(place_label(place))
            .flex_shrink_0()
            .max_w(px(150.))
            .truncate()
            .underline()
            .cursor_pointer()
            .text_color(rgb(theme::named(
                cx,
                "debugConsole.sourceForeground",
                surface,
            )))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(place_label(place))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.open_console_place(&target, w, cx);
            }))
    }
}
