//! The rows of a comparison as elements, with the buttons in them.
use super::{rows::Item, *};
use crate::workbench::view::roles::Spoken;
use gpui::{AnyElement, App, Role, WeakEntity};

pub(super) struct Lines {
    pub state: Rc<State>,
    pub rows: Rc<Rows>,
    pub model: Arc<Model>,
    pub style: Style,
    pub version: u64,
    pub paint: Option<Paint>,
    pub lenses: lenses::Lenses,
    /// Whether changes have a button that takes them back.
    pub revert: bool,
    /// Whether changes can be chosen for Git.
    pub actionable: bool,
    /// Whether an editor is on top. The controls are above it.
    pub live: bool,
    pub owner: WeakEntity<Workbench>,
}

impl State {
    pub(super) fn style(&self, model: &Arc<Model>, hide_line_numbers: bool, cx: &App) -> Style {
        let options = self.options.get();
        let layout = self.layout();
        let gutter = if hide_line_numbers {
            px(0.)
        } else if self.icons.get() {
            model.gutter() + extras::ICONS
        } else {
            model.gutter()
        };
        let mut style = Style {
            inks: Inks::new(cx),
            colors: theme::palette(cx),
            layout,
            x: self.horizontal.get(),
            current: model
                .changes
                .get(self.current.get())
                .map(|h| h.start(layout)),
            removed: theme::named(
                cx,
                "gitDecoration.deletedResourceForeground",
                theme::palette(cx).editor,
            ),
            gutter,
            old_gutter: if options.hide_original_numbers {
                px(0.)
            } else {
                gutter.min(model.gutter())
            },
            indicators: options.indicators,
            empty_marks: options.empty_marks,
            wrap: options.wrap,
            notes: true,
            split: self.ratio(),
            lanes: self.lanes(model, layout),
        };
        // Changing the gutter can expose more text without resizing the list.
        style.x = style.x.min(style.max_x(self));
        self.horizontal.set(style.x);
        style
    }
}

impl Lines {
    pub fn element(
        &self,
        index: usize,
        wrapper: Option<&mut Wrapper>,
        is_read: bool,
        cx: &App,
    ) -> AnyElement {
        let Self {
            state,
            model,
            style,
            owner,
            ..
        } = self;
        let (style, layout) = (*style, style.layout);
        let (i, part) = match self.rows.item(index) {
            Item::Line { row, part } => (row, part),
            Item::Hidden(_) if self.live => return div().h(px(LINE)).into_any_element(),
            Item::Inset => return div().h(px(LINE)).w_full().into_any_element(),
            Item::Lenses(lines) => return self.lens_row(lines),
            Item::Hidden(region) => return toolbar::hidden(state, region, index, style, owner),
            Item::Tail(row) => return style.tail(model, row == 0).into_any_element(),
            Item::Moved(blocks) => {
                return toolbar::moved(state, blocks, (self.version, style), owner, cx);
            }
        };
        let mut line = style.line(model, i, part, wrapper, self.paint.as_ref(), cx);
        let change = model.change_at(i, layout);
        if let Some(change) = change
            && self.revert
            && part == 0
            && model.changes[change].start(layout) == i
        {
            let button = toolbar::revert_button(state, self.version, change, style, owner);
            line = line.child(button);
        }
        if change.is_none() && part == 0 {
            line = line.children(toolbar::fold_button(state, model, i, style, owner));
        }
        // Names cost time, and only programs read them.
        let line = (line.id(("git-diff-line", index))).when(is_read && part == 0, |line| {
            line.named(Role::ListItem, line::spoken(model, layout, i))
                .aria_position_in_set(index)
        });
        if !self.actionable || change.is_none() {
            return line.into_any_element();
        }
        let (target, owner) = (state.clone(), owner.clone());
        line.when(
            state.chosen_rows().is_some_and(|rows| rows.contains(&i)),
            |line| {
                line.child(
                    div()
                        .absolute()
                        .size_full()
                        .border_1()
                        .border_color(rgb(style.colors.accent)),
                )
            },
        )
        .on_click(move |_, _, cx| {
            // The mouse can have selected text instead.
            if !target.select.took_click() && layout == target.layout() {
                target.select(i);
                let _ = owner.update(cx, |_, cx| cx.notify());
            }
        })
        .into_any_element()
    }
}
