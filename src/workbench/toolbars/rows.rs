//! Buttons on the rows of lists, which hide like those of toolbars. The row
//! gets three dots for what is hidden, except in the results of a search.
use super::*;
use std::fmt::Display;

/// The menus of VS Code for rows in Source Control.
pub(in crate::workbench) const GROUP: &str = "SCMResourceGroupContext";
pub(in crate::workbench) const FOLDER: &str = "SCMResourceFolderContext";
pub(in crate::workbench) const RESOURCE: &str = "SCMResourceContext";
pub(in crate::workbench) const REPOSITORY: &str = "SCMSourceControlInline";
pub(in crate::workbench) const COMMIT: &str = "SCMHistoryItemContext";
pub(in crate::workbench) const COMMIT_FILE: &str = "SCMHistoryItemChangeContext";
pub(in crate::workbench) const ARTIFACTS: &str = "SCMArtifactGroupContext";
pub(in crate::workbench) const ARTIFACT: &str = "SCMArtifactContext";
pub(in crate::workbench) const SEARCH: &str = "SearchActionContext";

/// The three dots, for a workflow.
#[cfg(feature = "smoke")]
pub(in crate::workbench) const MORE: &str = "…";

/// What becomes of buttons that hide in a row.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Place {
    /// A toolbar, which has a menu for them.
    #[default]
    Bar,
    /// They go behind three dots.
    Row,
    /// They are gone, so one of them has to stay.
    Gone,
}

impl Bar {
    fn shown(&self) -> usize {
        self.items
            .borrow()
            .iter()
            .filter(|item| !item.hidden)
            .count()
    }

    /// What the last button opens, for the menu that has it while it hides.
    pub(in crate::workbench) fn opens(&self, menu: NativeMenu) {
        if let Some(item) = self.items.borrow_mut().last_mut() {
            item.menu = Some(menu);
        }
    }

    /// Whether no button of the row may hide now.
    pub(super) fn keeps_last(&self) -> bool {
        self.kind == Place::Gone && self.shown() == 1
    }

    /// VS Code has no reset in the rows of Source Control.
    pub(super) fn resets(&self) -> bool {
        self.kind != Place::Row
    }
}

impl Workbench {
    /// Begin the buttons of a row. They go to `on_row`.
    pub(in crate::workbench) fn row_bar(&self, menu: &'static str, cx: &App) -> Bar {
        let kind = match menu {
            SEARCH => Place::Gone,
            _ => Place::Row,
        };
        Bar {
            kind,
            ..self.toolbar(menu, cx)
        }
    }

    /// A button of a row, unless it is hidden. `run` does the same from a
    /// menu, for the chosen row. Without it the button can't be pressed now.
    pub(in crate::workbench) fn on_row(
        &self,
        bar: &Bar,
        id: impl Display,
        (name, title): (&str, impl Into<SharedString>),
        run: Option<Box<dyn gpui::Action>>,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let enabled = run.is_some();
        if !bar.note(name, title, run) {
            return None;
        }
        let button = match enabled {
            true => self.with_menu(bar, id, name, button, cx),
            false => button,
        };
        #[cfg(feature = "smoke")]
        let button = button.child(self.parts.links.watch(bar.menu, name));
        Some(self.offers_hiding(bar, name, button, cx))
    }

    /// A button in the header of a file. It hides like one of a toolbar.
    pub(in crate::workbench) fn on_file(
        &self,
        bar: &Bar,
        id: impl Display,
        (name, title): (&str, impl Into<SharedString>),
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !bar.note(name, title, None) {
            return None;
        }
        let button = self.with_menu(bar, id, name, button, cx);
        #[cfg(feature = "smoke")]
        let button = button.child(self.parts.links.watch(bar.menu, name));
        Some(self.offers_hiding(bar, name, button, cx))
    }

    /// The menu key opens what a right click does.
    fn with_menu(
        &self,
        bar: &Bar,
        id: impl Display,
        name: &str,
        button: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let links = &self.parts.links;
        if let Some((row, _)) = links.bars.row() {
            links.has_menu(format!("{row}-{id}").into(), bar, name);
        }
        self.in_row(id, button, cx)
    }

    /// Three dots for the hidden buttons of a row. `choose` chooses the row
    /// before the menu opens. `group` is what the pointer has to be on.
    pub(in crate::workbench) fn hidden_in_row(
        &self,
        bar: &Bar,
        (group, shown): (&'static str, bool),
        choose: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if bar.kind != Place::Row || !bar.some_hidden() {
            return None;
        }
        let own = bar.clone();
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let button = view::tool_button("row-more", "More Actions...", cx)
            .size(gpui::px(18.))
            .child(view::icon(glyph, 15., theme::palette(cx).sidebar_text))
            .when(!shown, |s| {
                s.invisible().group_hover(group, |s| s.visible())
            })
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                choose(app, w, cx);
                app.open_menu(own.menu, own.rest(), w, cx);
            }));
        #[cfg(feature = "smoke")]
        let button = button.child(self.parts.links.watch(bar.menu, MORE));
        Some(self.in_row("row-more", button, cx))
    }
}
