//! The fields and buttons for a find in an editor. They lie over its top right
//! corner and look and answer to keys as in Code OSS.
use super::*;
use crate::workbench::{
    finder::{self, Finder},
    search::history::Field,
};
use gpui::{App, ClickEvent, Focusable};
use gpui_kit::component::{
    Sizable,
    input::{
        Enter, IndentInline, MoveDown, MoveUp, OutdentInline, RopeExt, Textarea, TextareaState,
    },
};

pub(in crate::workbench) const WIDTH: f32 = 419.;
/// What stays free to the right of the widget.
pub(in crate::workbench) const RIGHT: f32 = 28.;
const COUNT: f32 = 69.;
const BUTTON: f32 = 25.;
const TOGGLE: f32 = 21.;
const LINE: f32 = 18.;
/// More lines than these scroll.
const MOST_LINES: usize = 6;

const CASE: usize = 0;
const WORD: usize = 1;
const REGEX: usize = 2;
const KEEP_CASE: usize = 3;
const SCOPE: usize = 4;
const UP: usize = 5;
const DOWN: usize = 6;
const CLOSE: usize = 7;
const REPLACE: usize = 8;
const REPLACE_ALL: usize = 9;
const CLOSED: usize = 10;
const OPEN: usize = 11;

/// The pictures in the order of the numbers above.
const ART: [(&str, char); 12] = [
    ("case-sensitive", '\u{eab1}'),
    ("whole-word", '\u{eb7e}'),
    ("regex", '\u{eb38}'),
    ("preserve-case", '\u{eb2e}'),
    ("find-selection", '\u{eb85}'),
    ("arrow-up", '\u{eaa1}'),
    ("arrow-down", '\u{ea9a}'),
    ("close", '\u{ea76}'),
    ("replace", '\u{eb3d}'),
    ("replace-all", '\u{eb3c}'),
    ("chevron-right", '\u{eab6}'),
    ("chevron-down", '\u{eab4}'),
];

fn field_height(state: &Entity<TextareaState>, cx: &App) -> f32 {
    let lines = state.read(cx).text().lines_len().clamp(1, MOST_LINES);
    lines as f32 * LINE + 7.
}

/// How much of an editor the widget covers from the top.
pub(in crate::workbench) fn height(finder: &Finder, cx: &App) -> f32 {
    let mut height = 9. + field_height(&finder.query, cx);
    if finder.replacing {
        height += 4. + field_height(&finder.replacement, cx);
    }
    height
}

/// The width of the widget, and which parts of it are left out.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    width: f32,
    count: bool,
    buttons: bool,
}

impl Fit {
    fn new(room: f32, aside: f32) -> Self {
        let needs = WIDTH + RIGHT + aside;
        let count = needs < room;
        let narrow = needs - COUNT >= room;
        let buttons = needs - COUNT < room + 50.;
        let width = match (narrow, buttons) {
            (_, false) => 170.,
            (true, _) => 257.,
            _ => WIDTH.min(room - RIGHT - aside - 15.),
        };
        Self {
            width,
            count,
            buttons,
        }
    }
}

/// Show the widget of an editor over it.
pub(in crate::workbench) fn over(finder: &Entity<Finder>, cx: &App) -> Option<Div> {
    let state = finder.read(cx);
    let shows = state.visible || state.flash.is_some();
    shows.then(|| {
        div()
            .absolute()
            .top_0()
            .right(px(RIGHT.min(state.room.0 * 0.1) + state.room.1))
            .child(finder.clone())
    })
}

/// Run a command as its key does, so from the widget if the focus is
/// elsewhere.
fn run(finder: &Entity<Finder>, id: &'static str, w: &mut Window, cx: &mut App) {
    let state = finder.read(cx);
    let in_editor = state.editor.focus_handle(cx).is_focused(w);
    if !in_editor && state.focused(w, cx).is_none() {
        w.focus(&state.query.focus_handle(cx), cx);
    }
    w.dispatch_action(Box::new(Cmd(id)), cx);
}

impl Workbench {
    /// The find widget of an editor while it shows.
    pub(in crate::workbench) fn finder_over(
        &self,
        editor: &Entity<EditorState>,
        room: (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let finder = finder::of(editor.entity_id(), cx)?;
        let get = |(name, glyph)| self.product_icons.get(name, icons::drawn(glyph)).to_vec();
        let art = ART.map(get).to_vec();
        finder.update(cx, |finder, _| {
            finder.room = room;
            finder.art = art;
        });
        Some(over(&finder, cx)?.children(webview_cutout(cx)))
    }

    /// Lay the find widget over an editor while it shows.
    pub(super) fn with_finder(
        &self,
        editor: &Entity<EditorState>,
        room: (f32, f32),
        content: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(widget) = self.finder_over(editor, room, cx) else {
            return content;
        };
        col()
            .relative()
            .flex_1()
            .min_h_0()
            .child(content)
            .child(widget)
    }
}

/// A title with the key that does the same.
fn title(name: &str, on_mac: &str, other: &str) -> SharedString {
    let key = if cfg!(target_os = "macos") {
        on_mac
    } else {
        other
    };
    format!("{name} ({key})").into()
}

impl Finder {
    fn picture(&self, art: usize, tint: u32) -> gpui::Svg {
        match self.art.get(art) {
            Some(glyph) => icon(glyph, 16., tint),
            None => icon(icons::drawn(ART[art].1), 16., tint),
        }
    }

    fn button(
        &self,
        id: &'static str,
        art: usize,
        title: SharedString,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        if !enabled {
            return row()
                .id(id)
                .named(Role::Button, title.clone())
                .size(px(22.))
                .flex_shrink_0()
                .justify_center()
                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .child(self.picture(art, colors.dim).opacity(0.5));
        }
        let finder = cx.entity();
        tool_button(id, title, cx)
            .size(px(22.))
            .child(self.picture(art, colors.icon))
            .on_click(move |_, w, cx| run(&finder, id, w, cx))
    }

    fn toggle_button(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
        click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let options = self.options;
        let (art, on, title) = match id {
            finder::CASE => (CASE, options.case, title("Match Case", "⌥⌘C", "Alt+C")),
            finder::WORD => (
                WORD,
                options.word,
                title("Match Whole Word", "⌥⌘W", "Alt+W"),
            ),
            finder::REGEX => (
                REGEX,
                options.regex,
                title("Use Regular Expression", "⌥⌘R", "Alt+R"),
            ),
            finder::KEEP_CASE => (
                KEEP_CASE,
                options.keep_case,
                title("Preserve Case", "⌥⌘P", "Alt+P"),
            ),
            _ => (
                SCOPE,
                self.has_scopes(),
                title("Find in Selection", "⌥⌘L", "Alt+L"),
            ),
        };
        option_button(id, title, on, cx)
            .size(px(20.))
            .child(self.picture(art, colors.option_icon(on)))
            .on_click(cx.listener(click))
    }

    /// An option next to a text. A click leaves the keyboard in that field.
    fn option(&self, id: &'static str, field: Field, cx: &mut Context<Self>) -> Stateful<Div> {
        self.toggle_button(id, cx, move |finder, _, w, cx| {
            finder.toggle(id, true, cx);
            if finder.visible {
                w.focus(&finder.field(field).focus_handle(cx), cx);
            }
        })
    }

    fn enter(&mut self, field: Field, key: &Enter, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let id = match (field, key.secondary, key.shift) {
            (Field::Replacement, true, _) if cfg!(target_os = "macos") => finder::REPLACE_ALL,
            (_, true, _) => {
                let state = self.field(field).clone();
                state.update(cx, |state, cx| state.replace("\n", w, cx));
                return;
            }
            (Field::Replacement, _, false) => finder::REPLACE_ONE,
            (Field::Replacement, ..) => return,
            (_, _, false) => finder::NEXT,
            _ => finder::PREVIOUS,
        };
        w.dispatch_action(Box::new(Cmd(id)), cx);
    }

    /// Up and down go through earlier texts from the first and the last line.
    fn up_or_down(&mut self, field: Field, up: bool, w: &mut Window, cx: &mut Context<Self>) {
        let state = self.field(field).read(cx);
        let row = state.text().offset_to_point(state.cursor()).row;
        let last = state.text().lines_len().saturating_sub(1);
        if row == if up { 0 } else { last } {
            cx.stop_propagation();
            self.step_history(field, up, w, cx);
        }
    }

    fn field_box(
        &self,
        field: Field,
        options: &[&'static str],
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let state = self.field(field);
        let is_bad = self.invalid && field == Field::Query;
        let border = if is_bad {
            theme::tint(cx, "inputValidation.errorBorder", 0xbe1100, 0xbe1100)
        } else if state.focus_handle(cx).is_focused(w) {
            colors.accent
        } else {
            colors.input_border
        };
        let other = match field {
            Field::Query => Field::Replacement,
            _ => Field::Query,
        };
        let switch = move |finder: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            cx.stop_propagation();
            if finder.replacing {
                finder.focus(other, w, cx);
            }
        };
        let name = match field {
            Field::Query => "Find",
            _ => "Replace",
        };
        let options = options.iter().map(|id| self.option(id, field, cx));
        let options = options.collect::<Vec<_>>();
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(field_height(state, cx)))
            .bg(rgb(colors.input))
            .border_1()
            .border_color(rgb(border))
            .rounded(px(3.))
            .pt(px(2.))
            .pl(px(3.))
            .pr(px(options.len() as f32 * TOGGLE + 2.))
            .capture_action(cx.listener(move |finder, key, w, cx| finder.enter(field, key, w, cx)))
            .capture_action(cx.listener(move |finder, _: &IndentInline, w, cx| {
                switch(finder, w, cx);
            }))
            .capture_action(cx.listener(move |finder, _: &OutdentInline, w, cx| {
                switch(finder, w, cx);
            }))
            .capture_action(cx.listener(move |finder, _: &MoveUp, w, cx| {
                finder.up_or_down(field, true, w, cx);
            }))
            .capture_action(cx.listener(move |finder, _: &MoveDown, w, cx| {
                finder.up_or_down(field, false, w, cx);
            }))
            .child(
                Textarea::new(state)
                    .xsmall()
                    .appearance(false)
                    .bordered(false)
                    .aria_label(name)
                    .text_size(px(13.))
                    .line_height(px(LINE))
                    .h(px(field_height(state, cx) - 4.)),
            )
            .child(
                row()
                    .absolute()
                    .top(px(1.))
                    .right(px(1.))
                    .gap(px(1.))
                    .children(options),
            )
    }

    fn label_box(&self, cx: &App) -> Div {
        let colors = theme::palette(cx);
        let (text, is_bad) = self.label();
        let tint = match is_bad {
            true => theme::tint(cx, "errorForeground", 0xf48771, 0xa1260d),
            false => colors.text,
        };
        div()
            .min_w(px(COUNT))
            .flex_shrink_0()
            .pl(px(2.))
            .text_size(px(12.))
            .text_color(rgb(tint))
            .child(text)
    }

    /// The options alone, for a moment after a key has changed one of them.
    fn options_box(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let options = [finder::CASE, finder::WORD, finder::REGEX];
        frame("find-options", cx)
            .mt(px(1.))
            .p(px(4.))
            .child(
                row()
                    .gap(px(1.))
                    .children(options.map(|id| self.option(id, Field::Query, cx))),
            )
            .on_hover(cx.listener(|finder, over: &bool, _, cx| match over {
                true => finder.hold_flash(),
                false => finder.flash(cx),
            }))
    }
}

/// The box around the fields of a find widget.
pub(in crate::workbench) fn frame(id: &'static str, cx: &App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let back =
        theme::named_color(cx, "editorWidget.background", colors.editor).unwrap_or(colors.picker);
    let named = |key, other| theme::named_color(cx, key, back).unwrap_or(other);
    div()
        .id(id)
        .relative()
        .occlude()
        .bg(rgb(back))
        .text_color(rgb(named("editorWidget.foreground", colors.text)))
        .border_1()
        .border_color(theme::line(cx, "widget.border"))
        .rounded(px(6.))
        .raised(colors)
        .on_mouse_down(MouseButton::Left, |_, w, cx| {
            // The keyboard stays where it is.
            w.prevent_default();
            cx.stop_propagation();
        })
}

impl Render for Finder {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return self.options_box(cx);
        }
        let colors = theme::palette(cx);
        let fit = Fit::new(self.room.0, self.room.1);
        let writable = self.is_editable(cx);
        let replacing = self.replacing && writable;
        let has_text = self.has_text();
        let find = [finder::CASE, finder::WORD, finder::REGEX];
        let find = if fit.buttons { &find[..] } else { &[] };
        let keep = [finder::KEEP_CASE];
        let actions = BUTTON * if fit.buttons { 4. } else { 2. } + 3.;
        let actions = actions + if fit.count { COUNT + 3. } else { 0. };
        let scope = self
            .toggle_button(finder::SCOPE, cx, |finder, _, _, cx| {
                if finder.can_scope(cx) {
                    finder.toggle_scope(cx);
                }
            })
            .size(px(22.))
            .when(!self.can_scope(cx), |s| s.opacity(0.4).cursor_default());
        let previous = title("Previous Match", "⇧Enter", "Shift+Enter");
        let next = title("Next Match", "Enter", "Enter");
        let first = row()
            .items_start()
            .child(self.field_box(Field::Query, find, w, cx))
            .child(
                row()
                    .w(px(actions))
                    .h(px(BUTTON))
                    .pl(px(3.))
                    .gap(px(3.))
                    .when(fit.count, |s| s.child(self.label_box(cx)))
                    .child(spacer())
                    .when(fit.buttons, |s| {
                        s.child(self.button(finder::PREVIOUS, UP, previous, self.can_go(true), cx))
                            .child(self.button(finder::NEXT, DOWN, next, self.can_go(false), cx))
                    })
                    .child(scope)
                    .child(self.button(
                        finder::CLOSE,
                        CLOSE,
                        title("Close", "Escape", "Escape"),
                        true,
                        cx,
                    )),
            );
        let one = title("Replace", "Enter", "Enter");
        let all = title("Replace All", "⌘Enter", "Ctrl+Alt+Enter");
        let second = replacing.then(|| {
            row()
                .items_start()
                .child(self.field_box(Field::Replacement, &keep, w, cx))
                .child(
                    row()
                        .w(px(actions))
                        .h(px(BUTTON))
                        .pl(px(3.))
                        .gap(px(3.))
                        .when(fit.buttons, |s| {
                            s.child(self.button(finder::REPLACE_ONE, REPLACE, one, has_text, cx))
                                .child(self.button(
                                    finder::REPLACE_ALL,
                                    REPLACE_ALL,
                                    all,
                                    has_text,
                                    cx,
                                ))
                        }),
                )
        });
        let art = if replacing { OPEN } else { CLOSED };
        let chevron = tool_button("find-replace", "Toggle Replace", cx)
            .w(px(18.))
            .h_full()
            .child(self.picture(art, colors.icon))
            .on_click(cx.listener(|finder, _, w, cx| {
                let in_second = finder.focused(w, cx) == Some(Field::Replacement);
                finder.toggle_replace(cx);
                if in_second {
                    finder.focus(Field::Query, w, cx);
                }
            }));
        let error = self.invalid.then(|| {
            let ink = |key, dark, light| rgb(theme::tint(cx, key, dark, light));
            div()
                .absolute()
                .top(px(field_height(&self.query, cx) + 5.))
                .left(px(24.))
                .occlude()
                .px(px(6.))
                .py(px(2.))
                .text_size(px(12.))
                .bg(ink("inputValidation.errorBackground", 0x5a1d1d, 0xf2dede))
                .border_1()
                .border_color(ink("inputValidation.errorBorder", 0xbe1100, 0xbe1100))
                .child("This regular expression is not valid.")
        });
        frame("find-widget", cx)
            .key_context("EditorFind")
            .w(px(fit.width))
            .h(px(height(self, cx)))
            .py(px(3.))
            .pl(px(3.))
            .pr(px(4.))
            .child(
                row()
                    .size_full()
                    .items_stretch()
                    .gap(px(2.))
                    .child(match writable {
                        true => chevron.into_any_element(),
                        false => div().w(px(18.)).into_any_element(),
                    })
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(first)
                            .children(second),
                    ),
            )
            .children(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_editor_leaves_parts_of_the_widget_out() {
        let fit = |room, aside| {
            let fit = Fit::new(room, aside);
            (fit.width, fit.count, fit.buttons)
        };
        assert_eq!(fit(900., 0.), (419., true, true));
        assert_eq!(fit(500., 60.), (397., false, true));
        assert_eq!(fit(447., 0.), (404., false, true));
        assert_eq!(fit(378., 0.), (257., false, true));
        assert_eq!(fit(328., 0.), (170., false, false));
    }
}
