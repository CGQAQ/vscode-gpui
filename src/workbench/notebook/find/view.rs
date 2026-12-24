//! The box for a search in a notebook, over the top right corner of the page.
use super::*;
pub(super) use crate::workbench::view::selection_layer::Found;
use crate::workbench::view::{find_widget, icon, tool_button, webview_cutout};
use gpui::{Div, Focusable, Stateful, div, rgb};
use gpui_kit::component::{
    Sizable,
    input::{Enter, IndentInline, Input, MoveDown, MoveUp, OutdentInline},
    native_menu::NativeMenu,
    tooltip::Tooltip,
};
use parts::row;

const WIDTH: f32 = 419.;
/// What stays free beside the box.
const RIGHT: f32 = 18.;
const ROW: f32 = 32.;
/// The buttons behind a field, with the number of matches.
const ASIDE: f32 = 168.;

/// Switches a filter on or off, by its place in the menu.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct Filter(pub usize);

/// How much of the page the box covers from the top.
pub(super) fn height(find: &Find) -> f32 {
    ROW * if find.replacing { 2. } else { 1. } + 4.
}

/// The buttons of the box do their work in the notebook that they belong to.
#[derive(Clone)]
struct Owner(SharedString);

impl Owner {
    /// Bring the notebook to the front, with the keyboard in it.
    fn enter(&self, app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>) -> bool {
        let Some(ix) = app.notebook_by_id(&self.0) else {
            return false;
        };
        if ix != app.active {
            app.activate(ix, w, cx);
        }
        let has_keys = (app.notebook_state(w, cx))
            .is_some_and(|state| state.list || state.text || state.in_box);
        if !has_keys
            && let Some(Tab::Notebook(book)) = app.tabs.get(ix)
            && let Some(find) = &book.find
        {
            w.focus(&find.query.focus_handle(cx), cx);
        }
        true
    }

    fn run(
        &self,
        button: Stateful<Div>,
        id: &'static str,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        let owner = self.clone();
        button.on_click(cx.listener(move |app, _, w, cx| {
            if owner.enter(app, w, cx) {
                app.find_in_notebook(id, w, cx);
            }
        }))
    }
}

impl Workbench {
    fn find_picture(&self, name: &str, glyph: char, tint: u32) -> gpui::Svg {
        icon(self.product_icons.get(name, icons::drawn(glyph)), 16., tint)
    }

    fn find_button(
        &self,
        owner: &Owner,
        (id, title): (&'static str, &'static str),
        (name, glyph): (&str, char),
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = crate::theme::palette(cx);
        if !enabled {
            return row()
                .id(id)
                .size(px(22.))
                .flex_shrink_0()
                .justify_center()
                .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
                .child(self.find_picture(name, glyph, colors.dim).opacity(0.5));
        }
        let button = tool_button(id, title, cx)
            .size(px(22.))
            .child(self.find_picture(name, glyph, colors.text));
        owner.run(button, id, cx)
    }

    /// A button that stays pressed while its option is on.
    fn find_option(
        &self,
        (id, title): (&'static str, &'static str),
        (name, glyph): (&str, char),
        on: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = crate::theme::palette(cx);
        tool_button(id, title, cx)
            .size(px(20.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(on, |s| {
                s.bg(rgb(colors.selected)).border_color(rgb(colors.accent))
            })
            .child(self.find_picture(name, glyph, colors.text))
    }

    fn find_text_field(
        &self,
        find: &Find,
        field: Field,
        options: Vec<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let other = match field {
            Field::Query => Field::Replacement,
            _ => Field::Query,
        };
        let other = find.replacing.then(|| find.field(other).clone());
        let switch = move |w: &mut Window, cx: &mut Context<Self>| {
            cx.stop_propagation();
            if let Some(other) = &other {
                other.update(cx, |state, cx| {
                    state.focus(w, cx);
                    state.select_all(w, cx);
                });
            }
        };
        let back = switch.clone();
        let is_bad = find.invalid && field == Field::Query;
        let red = crate::theme::tint(cx, "inputValidation.errorBorder", 0xbe1100, 0xbe1100);
        div()
            .flex_1()
            .min_w_0()
            .capture_action(cx.listener(move |app, key: &Enter, w, cx| {
                app.enter_find(field, key.shift, w, cx);
            }))
            .capture_action(cx.listener(move |_, _: &IndentInline, w, cx| switch(w, cx)))
            .capture_action(cx.listener(move |_, _: &OutdentInline, w, cx| back(w, cx)))
            .capture_action(cx.listener(move |app, _: &MoveUp, w, cx| {
                cx.stop_propagation();
                app.step_find_history(field, true, w, cx);
            }))
            .capture_action(cx.listener(move |app, _: &MoveDown, w, cx| {
                cx.stop_propagation();
                app.step_find_history(field, false, w, cx);
            }))
            .child(
                Input::new(find.field(field))
                    .small()
                    .suffix(row().gap(px(1.)).children(options))
                    .when(is_bad, |input| input.border_color(rgb(red))),
            )
    }

    fn find_menu(&mut self, owner: &Owner, w: &mut Window, cx: &mut Context<Self>) {
        if !owner.enter(self, w, cx) {
            return;
        }
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let Some(find) = &book.find else { return };
        let filters = hits::NAMES.into_iter().zip(find.filters.all()).enumerate();
        let menu = filters.fold(NativeMenu::new(), |menu, (index, (name, on))| {
            let menu = if index == 2 { menu.separator() } else { menu };
            menu.menu_with_check(name, on, Box::new(Filter(index)))
        });
        menu.show(w.mouse_position(), w, cx);
    }

    pub(in crate::workbench::notebook) fn filter_find(
        &mut self,
        filter: &Filter,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_find(cx, |find| find.filters.toggle(filter.0));
    }

    pub(in crate::workbench::notebook) fn find_box(
        &self,
        book: &Notebook,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let find = book.find.as_deref().filter(|find| find.visible)?;
        let owner = Owner(book.id.clone().into());
        let colors = crate::theme::palette(cx);
        let options = [
            (
                finder::CASE,
                "Match Case",
                "case-sensitive",
                '\u{eab1}',
                find.options.case,
            ),
            (
                finder::WORD,
                "Match Whole Word",
                "whole-word",
                '\u{eb7e}',
                find.options.word,
            ),
            (
                finder::REGEX,
                "Use Regular Expression",
                "regex",
                '\u{eb38}',
                find.options.regex,
            ),
        ];
        let option = |(id, title, name, glyph, on), cx: &mut Context<Self>| {
            let button = self.find_option((id, title), (name, glyph), on, cx);
            owner.run(button, id, cx)
        };
        let mut toggles: Vec<_> = options.map(|row| option(row, cx)).into();
        let names = ("find-filters", "Find Filters");
        let filtered = find.filters != find.usual;
        let menu = owner.clone();
        toggles.push(
            self.find_option(names, ("find-filter", '\u{eaf1}'), filtered, cx)
                .on_click(cx.listener(move |app, _, w, cx| app.find_menu(&menu, w, cx))),
        );
        let keep = (
            finder::KEEP_CASE,
            "Preserve Case",
            "preserve-case",
            '\u{eb2e}',
            find.options.keep_case,
        );
        let count = find.hits.len();
        let number = find.current.map_or(0, |at| at + 1);
        let is_bad = count == 0 && !find.text.is_empty();
        let ink = match is_bad {
            true => crate::theme::tint(cx, "errorForeground", 0xf48771, 0xa1260d),
            false => colors.text,
        };
        let label = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(12.))
            .text_color(rgb(ink))
            .child(matches::label(number, count));
        let names = (finder::SCOPE, "Find in Selection");
        let scoped = find.scope.is_some();
        let scope = self.find_option(names, ("find-selection", '\u{eb85}'), scoped, cx);
        let scope = owner.run(scope.size(px(22.)), finder::SCOPE, cx);
        let button = |names, art, enabled, cx: &mut Context<Self>| {
            self.find_button(&owner, names, art, enabled, cx)
        };
        let has = count > 0;
        let previous = (finder::PREVIOUS, "Previous Match");
        let first = row()
            .h(px(ROW))
            .gap(px(4.))
            .child(self.find_text_field(find, Field::Query, toggles, cx))
            .child(
                row()
                    .w(px(ASIDE))
                    .gap(px(2.))
                    .child(label)
                    .child(button(previous, ("arrow-up", '\u{eaa1}'), has, cx))
                    .child(button(
                        (finder::NEXT, "Next Match"),
                        ("arrow-down", '\u{ea9a}'),
                        has,
                        cx,
                    ))
                    .child(scope)
                    .child(button(
                        (finder::CLOSE, "Close"),
                        ("close", '\u{ea76}'),
                        true,
                        cx,
                    )),
            );
        let second = find.replacing.then(|| {
            let keep = option(keep, cx);
            let one = (finder::REPLACE_ONE, "Replace");
            let all = (finder::REPLACE_ALL, "Replace All");
            row()
                .h(px(ROW))
                .gap(px(4.))
                .child(self.find_text_field(find, Field::Replacement, vec![keep], cx))
                .child(
                    row()
                        .w(px(ASIDE))
                        .gap(px(2.))
                        .child(button(one, ("replace", '\u{eb3d}'), find.can_replace(), cx))
                        .child(button(
                            all,
                            ("replace-all", '\u{eb3c}'),
                            find.can_replace_all(),
                            cx,
                        )),
                )
        });
        let (name, glyph) = match find.replacing {
            true => ("chevron-down", '\u{eab4}'),
            false => ("chevron-right", '\u{eab6}'),
        };
        let toggle = owner.clone();
        let chevron = tool_button("find-replace", "Toggle Replace", cx)
            .w(px(18.))
            .h_full()
            .child(self.find_picture(name, glyph, colors.text))
            .on_click(cx.listener(move |app, _, w, cx| {
                if toggle.enter(app, w, cx) {
                    app.change_find(cx, |find| find.replacing = !find.replacing);
                }
            }));
        let error = find.invalid.then(|| {
            let ink = |key, dark, light| rgb(crate::theme::tint(cx, key, dark, light));
            div()
                .absolute()
                .top(px(ROW))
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
        let widget = find_widget::frame("notebook-find", cx)
            .key_context("NotebookFind")
            .w(px(WIDTH.min(width - 64.).max(240.)))
            .h(px(height(find)))
            .p(px(2.))
            .child(
                row()
                    .size_full()
                    .items_stretch()
                    .gap(px(2.))
                    .child(chevron)
                    .child(div().flex_1().min_w_0().child(first).children(second)),
            )
            .children(error)
            .children(webview_cutout(cx));
        let place = div().absolute().top_0().right(px(RIGHT));
        Some(place.child(widget))
    }
}
