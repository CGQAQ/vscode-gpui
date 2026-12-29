//! What is around the lines of a comparison: its header with the buttons,
//! notices, and the controls in the list.
use super::{commands as ids, *};
use crate::theme::Marks as _;
use crate::workbench::locale::say;
use crate::workbench::locale::{NativeMenu, phrase};
use crate::workbench::parts::{ByKey, tool_row_in};
use crate::workbench::view::roles::{Spoken, counted};
use gpui::{AnyElement, App, Role, Stateful, WeakEntity};

pub(super) const PREVIOUS: char = '\u{eaa1}';
pub(super) const NEXT: char = '\u{ea9a}';
const SWAP: char = '\u{ebcb}';
pub(super) const WHITESPACE: char = '\u{eb7d}';
const MAP: char = '\u{ec05}';
pub(super) const MORE: char = '\u{ea7c}';
const UNFOLD: char = '\u{eb73}';
const FOLD: char = '\u{eaf5}';
const FOLD_UP: char = '\u{eaf4}';
const FOLD_DOWN: char = '\u{eaf3}';
const REVERT: char = '\u{ea9c}';
const DISCARD: char = '\u{eae2}';
const CELLS: char = '\u{ebaf}';
const COMPARE: char = '\u{eafd}';

type Owner = WeakEntity<Workbench>;

pub(super) fn button(
    id: impl Into<gpui::ElementId>,
    title: impl Into<gpui::SharedString>,
    glyph: char,
    size: f32,
    colors: Palette,
) -> Stateful<Div> {
    plain(id, title, size, colors).child(
        svg()
            .data(&icons::codicon(glyph).unwrap_or_default())
            .text_color(rgb(colors.text))
            .size(px(if size < 20. { 14. } else { 16. })),
    )
}

/// A button without a picture.
pub(super) fn plain(
    id: impl Into<gpui::ElementId>,
    title: impl Into<gpui::SharedString>,
    size: f32,
    colors: Palette,
) -> Stateful<Div> {
    let title = title.into();
    row()
        .id(id)
        .named(Role::Button, title.clone())
        .size(px(size))
        .flex_shrink_0()
        .justify_center()
        .cursor_pointer()
        .rounded(px(3.))
        .hover(move |s| s.hovered(colors))
        .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
        .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
}

pub(super) fn link(
    id: (&'static str, usize),
    label: &'static str,
    colors: Palette,
) -> Stateful<Div> {
    row()
        .id(id)
        .named(Role::Button, label)
        .h(px(22.))
        .px(px(6.))
        .flex_shrink_0()
        .cursor_pointer()
        .rounded(px(3.))
        .text_size(px(12.))
        .text_color(rgb(colors.link))
        .hover(move |s| s.hovered(colors))
        .child(label)
}

/// A button among the lines. It does not choose a side.
fn control(
    id: impl Into<gpui::ElementId>,
    title: impl Into<gpui::SharedString>,
    glyph: char,
    colors: Palette,
) -> Stateful<Div> {
    button(id, title, glyph, 18., colors)
        .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
}

impl DiffEditor {
    fn left_label(&self) -> &str {
        if crate::workbench::local_history::is_entry(&self.original) {
            say("Local History")
        } else if let Some((left, _)) = &self.merge_labels {
            left
        } else if self.original.starts_with("code-gpui-ours:") {
            "Ours"
        } else if let Some((_, staged)) = &self.git {
            if *staged { "HEAD" } else { "Index" }
        } else {
            say("Original")
        }
    }

    fn right_label(&self) -> &str {
        match &self.git {
            Some((_, true)) => "Index",
            Some((_, false)) => "Working Tree",
            None if crate::workbench::local_history::is_entry(&self.modified) => {
                say("Local History")
            }
            None if self.history.is_some() => "Current File",
            None => (self.merge_labels.as_ref()).map_or(say("Modified"), |(_, right)| right),
        }
    }

    pub(in crate::workbench) fn labels(&self) -> [&str; 2] {
        [self.left_label(), self.right_label()]
    }

    pub(super) fn header(
        &self,
        model: &Model,
        style: Style,
        key: usize,
        app: Option<&Workbench>,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let tab = app.is_some();
        let state = &self.state;
        let colors = style.colors;
        let header = row()
            .h(px(30.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(colors.border))
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .overflow_hidden();
        let half = || row().h_full().flex_1().min_w_0().gap(px(6.));
        let mut right = half().pl(px(10.)).pr(px(6.));
        let mut left = None;
        if model.changes.is_empty() {
            right = right.pl(px(12.)).child(if model.compared.is_some() {
                "No changes in the moved code"
            } else if model.limited {
                "No changes in preview"
            } else {
                "No changes"
            });
            if model.whitespace && tab {
                right = right.child(
                    link(
                        ("diff-whitespace", key),
                        "Show Whitespace Differences",
                        colors,
                    )
                    .on_click(self.on_command(ids::WHITESPACE, cx))
                    .by_key_in(app, cx),
                );
            }
            right = right.child(div().flex_1());
        } else {
            let removed = div()
                .text_color(rgb(style.removed))
                .child(format!("−{}", model.removed));
            let added = div()
                .text_color(rgb(colors.added))
                .child(format!("+{}", model.added));
            // The side that commands work with stands out.
            let side = |side: Side, label: &str| {
                div()
                    .when(tab && state.side.get() == side, |s| {
                        s.text_color(rgb(colors.text))
                    })
                    .child(label.to_owned())
            };
            if style.layout == Layout::Split {
                let label = half().pl(px(12.));
                let label = label.child(side(Side::Old, self.left_label()));
                let label = label.whitespace_nowrap().overflow_hidden().child(removed);
                let label = style.share(Side::Old, label).min_w_0();
                left = Some(match style.split {
                    Some(_) => label.flex_basis(state.middle()),
                    None => label,
                });
                if style.split.is_some() {
                    // The buttons keep their space above a narrow side.
                    right.style().min_size.width = Some(gpui::Length::Auto);
                }
                right = right
                    .whitespace_nowrap()
                    .border_l_1()
                    .border_color(rgb(colors.border))
                    .child(side(Side::New, self.right_label()));
            } else {
                right = right.child("Unified").child(removed);
            }
            right = right.child(added).child(div().flex_1()).child(format!(
                "{} of {}",
                state.current.get() + 1,
                model.changes.len()
            ));
        }
        let steps = !model.changes.is_empty();
        if steps || tab {
            let name = format!("compared-{key}");
            right = right.child(tool_row_in(app, name, "Diff Editor", cx, |cx| {
                let bar = row().flex_shrink_0().gap(px(6.));
                let steps = steps.then(|| self.steps(key, colors, app, cx));
                let tools = tab.then(|| self.tools(key, colors, app, cx));
                bar.children(steps.into_iter().flatten())
                    .children(tools.into_iter().flatten())
            }));
        }
        header.children(left).child(right)
    }

    /// The buttons for the change before this one and the next.
    fn steps(
        &self,
        key: usize,
        colors: Palette,
        app: Option<&Workbench>,
        cx: &mut Context<Workbench>,
    ) -> [Stateful<Div>; 2] {
        let version = self.version;
        [
            ("Previous Change", PREVIOUS, false),
            ("Next Change", NEXT, true),
        ]
        .map(|(label, glyph, next)| {
            let nav = Rc::clone(&self.state);
            let step = cx.listener(move |app, _, _, cx| {
                if app.turn_diff_viewer(version, next, cx) {
                    return;
                }
                if let Some(diff) = app.comparison(version) {
                    diff.aim(next, cx);
                }
                nav.navigate(next);
                if let Some(diff) = app.comparison(version) {
                    diff.follow_change(cx);
                }
                cx.notify();
            });
            let button = button((label, key), label, glyph, 22., colors);
            button.on_click(step).by_key_in(app, cx)
        })
    }

    fn on_command(
        &self,
        id: &'static str,
        cx: &mut Context<Workbench>,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        let version = self.version;
        cx.listener(move |app, _, w, cx| app.comparison_command(id, Some(version), w, cx))
    }

    fn tools(
        &self,
        key: usize,
        colors: Palette,
        app: Option<&Workbench>,
        cx: &mut Context<Workbench>,
    ) -> Vec<Stateful<Div>> {
        let options = self.state.options.get();
        let mut tools = Vec::new();
        if self.as_text {
            let version = self.version;
            let tool = button(("diff-cells", key), "Show Cells", CELLS, 22., colors);
            tools.push(tool.on_click(cx.listener(move |app, _, _, cx| {
                app.compare_as_text(version, false);
                cx.notify();
            })));
        }
        if self.can_swap() {
            let tool = button(
                ("diff-swap", key),
                "Swap Left and Right Side",
                SWAP,
                22.,
                colors,
            );
            tools.push(tool.on_click(self.on_command(ids::SWAP, cx)));
        }
        for (id, title, glyph, on) in [
            (
                ids::WHITESPACE,
                "Show Leading/Trailing Whitespace Differences",
                WHITESPACE,
                !options.rules.ignore_trim_whitespace,
            ),
            (
                ids::COLLAPSE,
                "Toggle Collapse Unchanged Regions",
                MAP,
                options.hide.is_some(),
            ),
        ] {
            let tool = button((id, key), title, glyph, 22., colors);
            tools.push(
                tool.when(on, |tool| tool.bg(gpui::rgba(colors.accent << 8 | 0x40)))
                    .on_click(self.on_command(id, cx)),
            );
        }
        let (narrow, kept) = (self.narrow(), self.keeps_column());
        let more = button(("diff-more", key), "Diff View", MORE, 22., colors);
        tools.push(more.on_click(cx.listener(move |app, _, w, cx| {
            let menu = menu(NativeMenu::new(), options, narrow, kept);
            app.open_menu("diff-more", menu, w, cx);
        })));
        let tools = tools.into_iter().map(|tool| tool.by_key_in(app, cx));
        tools.collect()
    }

    pub(super) fn history_bar(
        &self,
        colors: Palette,
        key: usize,
        app: Option<&Workbench>,
        cx: &mut Context<Workbench>,
    ) -> Option<Div> {
        let shown = self.history.as_ref()?;
        let bar = crate::workbench::local_history::bar;
        Some(bar(shown, key, colors, app, cx))
    }

    /// How to settle the save conflict that this comparison shows.
    pub(super) fn conflict_bar(
        &self,
        colors: Palette,
        key: usize,
        app: Option<&Workbench>,
        cx: &mut Context<Workbench>,
    ) -> Option<Div> {
        use crate::workbench::saving::conflict;
        self.conflict.as_ref()?;
        let version = self.version;
        let action = |id: &'static str, label, tip: &'static str| {
            link((id, key), label, colors)
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.settle_conflict(id, Some(version), w, cx);
                }))
                .by_key_in(app, cx)
        };
        Some(
            row()
                .flex_shrink_0()
                .px(px(12.))
                .py(px(4.))
                .gap(px(8.))
                .text_size(px(12.))
                .border_b_1()
                .border_color(rgb(colors.border))
                .child(
                    div().min_w_0().flex_1().text_color(rgb(colors.dim)).child(
                        "The file has other changes. Keep your version or the one in the file.",
                    ),
                )
                .child(action(
                    conflict::ACCEPT,
                    "Overwrite File",
                    "Use your changes and overwrite file contents",
                ))
                .child(action(
                    conflict::DISCARD,
                    "Discard My Changes",
                    "Discard your changes and revert to file contents",
                )),
        )
    }

    /// Why a comparison is not as exact as others.
    pub(super) fn notice(
        &self,
        model: &Model,
        colors: Palette,
        key: usize,
        app: Option<&Workbench>,
        cx: &mut Context<Workbench>,
    ) -> Option<Div> {
        let text = if model.limited {
            "Preview limited to the first 1,000,000 lines of each file.".to_owned()
        } else if model.too_large {
            "These files are larger than the setting diffEditor.maxFileSize allows, so their changes are shown as one.".to_owned()
        } else if model.simplified {
            "Simplified comparison for highly repetitive content.".to_owned()
        } else if model.timed_out {
            let time = model.rules.time;
            let text = format!("The diff algorithm was stopped early (after {time} ms.)");
            phrase(&text).into_owned()
        } else {
            return None;
        };
        let notice = row()
            .flex_shrink_0()
            .px(px(12.))
            .py(px(3.))
            .gap(px(8.))
            .text_size(px(12.))
            .text_color(rgb(colors.modified))
            .child(text);
        Some(if model.timed_out {
            notice.child(
                link(("diff-limit", key), "Remove Limit", colors)
                    .on_click(self.on_command(ids::NO_LIMIT, cx))
                    .by_key_in(app, cx),
            )
        } else {
            notice
        })
    }
}

pub(super) fn menu(menu: NativeMenu, options: Options, narrow: bool, kept: bool) -> NativeMenu {
    let item = |menu: NativeMenu, title: &str, on: bool, id| {
        menu.menu_with_check(title.to_owned(), on, Box::new(crate::workbench::Cmd(id)))
    };
    let mut menu = item(menu, "Inline", !options.side_by_side, ids::INLINE);
    let fixed = options.side_by_side && !options.automatic;
    menu = item(menu, "Side by Side", fixed, ids::SIDE_BY_SIDE);
    let automatic = options.side_by_side && options.automatic;
    menu = item(
        menu,
        if narrow {
            "Automatic (Currently Inline)"
        } else {
            "Automatic (Currently Side by Side)"
        },
        automatic && !kept,
        ids::AUTOMATIC,
    );
    // It only tells, so there is nothing to run.
    if kept {
        menu = menu.menu_with_check("Inline (Temporary)", true, Box::new(gpui::NoAction));
    }
    menu = menu.separator();
    item(
        menu,
        "Show Moved Code Blocks",
        options.rules.moves,
        ids::MOVES,
    )
}

fn changed(owner: &Owner, cx: &mut gpui::App) {
    let _ = owner.update(cx, |_, cx| cx.notify());
}

/// The control in place of hidden lines.
pub(super) fn hidden(
    state: &Rc<State>,
    region: usize,
    index: usize,
    style: Style,
    owner: &Owner,
) -> AnyElement {
    let colors = style.colors;
    let reveal = state.options.get().reveal;
    let count = state.regions.borrow().list[region].hidden().len();
    let words = counted(count, "hidden line");
    let tool = |name: &'static str, title: &'static str, glyph, change: fn(&mut Region, usize)| {
        let (state, owner) = (state.clone(), owner.clone());
        control((name, index), title, glyph, colors).on_click(move |_, _, cx| {
            if let Some(region) = state.regions.borrow_mut().list.get_mut(region) {
                change(region, reveal);
            }
            cx.stop_propagation();
            changed(&owner, cx);
        })
    };
    let (all, target) = (state.clone(), owner.clone());
    row()
        .id(("diff-hidden", index))
        .named(Role::ListItem, words.clone())
        .w_full()
        .h(px(style.tall))
        .pl(px(6.))
        .gap(px(4.))
        .bg(gpui::rgba(style.inks.hidden))
        .text_size(style.small())
        .text_color(gpui::rgba(style.inks.hidden_text))
        .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
        .on_click(move |event, _, cx| {
            if event.click_count() == 2 {
                if let Some(region) = all.regions.borrow_mut().list.get_mut(region) {
                    region.show();
                }
                changed(&target, cx);
            }
        })
        .child(tool(
            "diff-unfold",
            "Show Unchanged Region",
            UNFOLD,
            |region, _| region.show(),
        ))
        .child(tool(
            "diff-above",
            "Click to show more above",
            FOLD_DOWN,
            Region::show_above,
        ))
        .child(tool(
            "diff-below",
            "Click to show more below",
            FOLD_UP,
            Region::show_below,
        ))
        .child(words)
        .into_any_element()
}

/// A button on the first line of a region that is shown again.
pub(super) fn fold_button(
    state: &Rc<State>,
    model: &Model,
    index: usize,
    style: Style,
    owner: &Owner,
) -> Option<AnyElement> {
    let line = model.row(index, style.layout).new?;
    let regions = state.regions.borrow();
    let region = regions
        .list
        .binary_search_by_key(&line, |region| region.new)
        .ok()
        .filter(|&i| regions.list[i].hidden().is_empty())?;
    let (state, owner) = (state.clone(), owner.clone());
    let left = style.modified_left(state.width.get());
    Some(
        div()
            .absolute()
            .left(left + px(1.))
            .child(
                control(
                    ("diff-fold", index),
                    "Fold Unchanged Region",
                    FOLD,
                    style.colors,
                )
                .on_click(move |_, _, cx| {
                    if let Some(region) = state.regions.borrow_mut().list.get_mut(region) {
                        region.collapse();
                    }
                    changed(&owner, cx);
                }),
            )
            .into_any_element(),
    )
}

/// Take back one change, beside its first line.
pub(super) fn revert_button(
    state: &Rc<State>,
    version: u64,
    change: usize,
    style: Style,
    owner: &Owner,
) -> AnyElement {
    let split = style.layout == Layout::Split;
    let title = if state.options.get().gutter_menu {
        "Revert Block"
    } else {
        "Revert Change"
    };
    let glyph = if split { REVERT } else { DISCARD };
    let owner = owner.clone();
    let tool = control(("diff-revert", change), title, glyph, style.colors)
        .bg(rgb(style.colors.editor))
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            let _ = owner.update(cx, |app, cx| {
                app.revert_comparison_change(version, change, w, cx)
            });
        });
    let place = div().absolute().top(px(1.)).child(tool);
    if split {
        // On the side of the original, as an arrow to the other one.
        place.left(state.middle() - style.lanes - px(21.))
    } else {
        place.right(px(16.))
    }
    .into_any_element()
}

/// The labels over blocks that are somewhere else on the other side.
pub(super) fn moved(
    state: &Rc<State>,
    blocks: [Option<usize>; 2],
    (version, style): (u64, Style),
    owner: &Owner,
    cx: &App,
) -> AnyElement {
    let labels = Side::BOTH.map(|side| {
        let block = blocks[side.index()]?;
        moved_label(state, (block, side), (version, style), owner, cx)
    });
    style.labels(labels).into_any_element()
}

fn moved_label(
    state: &Rc<State>,
    (block, side): (usize, Side),
    (version, style): (u64, Style),
    owner: &Owner,
    cx: &App,
) -> Option<AnyElement> {
    let model = state.model();
    let moved = model.moves.get(block)?;
    let (word, lines) = match side {
        Side::Old => ("to", &moved.new),
        Side::New => ("from", &moved.old),
    };
    let edited = match moved.changes.is_empty() {
        true => "",
        false => " with changes",
    };
    let (first, last) = (lines.start + 1, lines.end);
    let label = format!("Code moved{edited} {word} line {first}-{last}");
    let label = phrase(&label).into_owned();
    let start = lines.start;
    let (state, target) = (state.clone(), owner.clone());
    let colors = style.colors;
    let key = block * 2 + side.index();
    let compared = model.compared == Some(block);
    let compare = control(("diff-compare-move", key), "Compare", COMPARE, colors);
    let owner = owner.clone();
    let compare = compare
        .when(compared, |s| s.bg(gpui::rgba(colors.accent << 8 | 0x40)))
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            let _ = owner.update(cx, |app, cx| {
                app.compare_moved(version, (block, side), w, cx);
            });
        });
    let link = div()
        .id(("diff-moved", key))
        .cursor_pointer()
        .text_size(style.small())
        .text_color(rgb(colors.link))
        .link(label.clone(), cx)
        .child(label)
        .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
        .on_click(move |_, _, cx| {
            let row = match side {
                Side::Old => model.modified_row(start, Layout::Split),
                Side::New => model.original_row(start, Layout::Split),
            };
            if let Some(row) = row {
                state.scroll_to(row, ScrollStrategy::Center);
                changed(&target, cx);
            }
        });
    let label = row().gap(px(4.)).child(compare).child(link);
    Some(label.into_any_element())
}
