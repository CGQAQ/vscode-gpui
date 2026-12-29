//! How notebooks look as a whole: the menu of the gear, three sets of
//! settings for a layout, and the names of the buttons in the toolbar.
use super::*;
use crate::workbench::{
    crumbs,
    locale::{NativeMenu, translated},
    menus::items::{Items, flag},
    view::{icon, language_status::turning, tool_button},
};
use gpui::{Div, Stateful, px};

pub(in crate::workbench) const SELECT: &str = "workbench.notebook.layout.select";
pub(in crate::workbench) const CONFIGURE: &str = "workbench.notebook.layout.configure";
const IN_MENU: &str = "workbench.notebook.layout.configure.editorTitle";
const RESET: &str = "workbench.notebook.layout.webview.reset";
pub(in crate::workbench) const PROFILE: &str = "notebook.setProfile";
const IN_TITLE: &str = "NotebookEditorLayoutConfigure";
const LINES: &str = "notebook.toggleLineNumbersFromEditorTitle";
const TOOLS: &str = "notebook.toggleCellToolbarPositionFromEditorTitle";
const CRUMBS: &str = "breadcrumbs.toggleFromEditorTitle";
/// Whether the walkthrough with the layouts is there.
pub(in crate::workbench) const GUIDED: &str = "notebook.experimental.openGettingStarted";
/// All settings that change how notebooks look.
const SETTINGS: &str = "@tag:notebookLayout";
const GEAR: char = '\u{eaf8}';

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, SELECT | CONFIGURE | IN_MENU | RESET | PROFILE) || same_as(id).is_some()
}

/// The commands of the menu are others with a name of their own.
fn same_as(id: &str) -> Option<&'static str> {
    Some(match id {
        LINES => "notebook.toggleLineNumbers",
        TOOLS => "notebook.toggleCellToolbarPosition",
        CRUMBS => crumbs::TOGGLE,
        _ => return None,
    })
}

/// The settings of a layout.
fn profile(name: &str) -> Option<[(&'static str, Value); 8]> {
    let (focus, insert, toolbar, tools, compact, status, run) = match name {
        "default" => ("gutter", "both", true, "right", true, "visible", true),
        "jupyter" => (
            "gutter",
            "notebookToolbar",
            true,
            "left",
            true,
            "visible",
            false,
        ),
        "colab" => (
            "border",
            "betweenCells",
            false,
            "right",
            false,
            "hidden",
            true,
        ),
        _ => return None,
    };
    Some([
        ("notebook.cellFocusIndicator", json!(focus)),
        ("notebook.insertToolbarLocation", json!(insert)),
        ("notebook.globalToolbar", json!(toolbar)),
        ("notebook.cellToolbarLocation", json!({"default": tools})),
        ("notebook.compactView", json!(compact)),
        ("notebook.showCellStatusBar", json!(status)),
        ("notebook.consolidatedRunButton", json!(run)),
        (runs::PER_CELL, json!(name == "jupyter")),
    ])
}

/// Which buttons of the toolbar have a name beside their picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Labels {
    Always,
    Never,
    /// As many as there is room for.
    Dynamic,
}

impl Labels {
    pub(super) fn read(value: &Value) -> Self {
        match value {
            Value::Bool(false) => Self::Never,
            _ if value == "never" => Self::Never,
            _ if value == "dynamic" => Self::Dynamic,
            _ => Self::Always,
        }
    }

    /// How many buttons from the left have a name. Each one has a width with
    /// it and without it.
    pub(in crate::workbench) fn count(self, widths: &[(f32, f32)], room: f32) -> usize {
        match self {
            Self::Always => widths.len(),
            Self::Never => 0,
            Self::Dynamic => {
                let mut used: f32 = widths.iter().map(|(_, bare)| bare).sum();
                let fits = widths.iter().take_while(|(named, bare)| {
                    used += named - bare;
                    used <= room
                });
                fits.count()
            }
        }
    }
}

const CLEAR_ALL: &str = "notebook.clearAllCellsOutputs";
const TO_RUNNING: &str = "notebook.revealRunningCell";
const TO_FAILED: &str = "notebook.revealLastFailedCell";
const ADD: char = '\u{ea60}';
const RUN_ALL: char = '\u{eb9e}';
const ALL: char = '\u{eb85}';
const CLEAR: char = '\u{eabf}';
const RUNS: char = '\u{ea77}';
const FAILED: char = '\u{ea87}';
/// The width of a button without a name, and the space after it.
const BARE: f32 = 27.;

/// A button that the toolbar of a notebook has without any extension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Own {
    pub command: &'static str,
    pub glyph: char,
    pub label: &'static str,
    pub named: bool,
    pub enabled: bool,
}

/// The buttons that fit, and how wide they are together.
fn fitting(mut buttons: Vec<Own>, labels: Labels, room: f32) -> (Vec<Own>, f32) {
    let wide = |button: &Own| say(button.label).chars().count() as f32 * 7. + 14. + BARE;
    let widths: Vec<_> = buttons.iter().map(|own| (wide(own), BARE)).collect();
    let names = labels.count(&widths, room);
    for own in &mut buttons[..names] {
        own.named = true;
    }
    // Two buttons with the same picture say nothing.
    buttons.retain(|own| own.named || own.label != "Markdown");
    // Those without room are in the menu beside them.
    let mut width = 0.;
    let fits = buttons.iter().take_while(|own| {
        let next = width + if own.named { wide(own) } else { BARE };
        let fits = next <= room;
        width = if fits { next } else { width };
        fits
    });
    let count = fits.count();
    buttons.truncate(count);
    (buttons, width)
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// Whether the button that clears all outputs works, if it is there.
    pub fn clears_outputs(&self, app: &Workbench) -> Option<bool> {
        let options = app.settings.notebook(self.path.as_deref(), &self.view_type);
        let (buttons, _) = self.own_buttons(&options, f32::MAX);
        let mut buttons = buttons.into_iter();
        let button = buttons.find(|own| own.command == CLEAR_ALL)?;
        Some(button.enabled)
    }
}

impl Notebook {
    /// The own buttons at the left of the toolbar, before those of extensions,
    /// and their width.
    pub(super) fn own_buttons(&self, options: &options::Options, room: f32) -> (Vec<Own>, f32) {
        let has_cells = !self.cells.is_empty() && !self.is_interactive();
        let button = |shown: bool, command, glyph, label| {
            shown.then_some(Own {
                command,
                glyph,
                label,
                named: false,
                enabled: true,
            })
        };
        let runs = has_cells && !self.kernel.busy;
        let clears = has_cells && self.has_kernels();
        let clear = button(clears, CLEAR_ALL, CLEAR, "Clear All Outputs").map(|own| Own {
            enabled: self.cells.iter().any(Cell::has_output),
            ..own
        });
        // The cell that runs, or else the one that failed last.
        let running = self.cells.iter().any(|cell| cell.running);
        let failed = |cell: &Cell| self.last_failed == Some(cell.handle);
        let failed = has_cells && self.cells.iter().any(failed);
        let (go, glyph) = match running {
            true => (TO_RUNNING, RUNS),
            false => (TO_FAILED, FAILED),
        };
        let buttons = [
            button(options.in_toolbar, "addCode", ADD, "Code"),
            button(options.in_toolbar, "addMarkdown", ADD, "Markdown"),
            button(runs, "notebook.execute", RUN_ALL, "Run All"),
            clear,
            button(running || failed, go, glyph, "Go To"),
            button(
                has_cells && self.cells.len() > 1,
                "selectAllCells",
                ALL,
                "Select All",
            ),
        ];
        fitting(
            buttons.into_iter().flatten().collect(),
            options.labels,
            room,
        )
    }
}

pub(super) fn button(own: Own, cx: &mut Context<Workbench>) -> Stateful<Div> {
    let tint = crate::theme::palette(cx).icon;
    let title = match own.command {
        "addCode" => "Add Code Cell",
        "addMarkdown" => "Add Markdown Cell",
        command => parts::title(command),
    };
    let picture = icon(icons::drawn(own.glyph), 16., tint);
    let picture = match own.glyph {
        RUNS => turning(picture),
        _ => picture,
    };
    let button = tool_button(own.command, title, cx)
        .child(picture)
        .when(own.named, |button| {
            button.w_auto().px(px(5.)).gap(px(4.)).child(say(own.label))
        });
    match own.enabled {
        true => parts::runs(button, own.command, None, cx),
        false => button.opacity(0.5).cursor_default(),
    }
}

impl Workbench {
    /// Which buttons of the notebook in front have names.
    pub(in crate::workbench) fn toolbar_labels(&self) -> Labels {
        match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => {
                let path = book.path.as_deref();
                self.settings.notebook(path, &book.view_type).labels
            }
            _ => Labels::Always,
        }
    }

    pub(super) fn notebook_layout_command(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            SELECT => self.show_layouts(w, cx),
            CONFIGURE | IN_MENU => self.show_settings(Some(SETTINGS), w, cx),
            RESET => {
                let ix = match arg["scheme"].is_string() {
                    true => self.named_notebook(arg),
                    false => Some(self.active),
                };
                if let Some(book) = ix.and_then(|ix| self.tabs.get_mut(ix)?.book_mut()) {
                    book.reset_pages();
                    cx.notify();
                }
            }
            PROFILE => {
                let settings = arg["profile"].as_str().and_then(profile);
                for (key, value) in settings.into_iter().flatten() {
                    self.set_preference(false, key, value, cx);
                }
            }
            _ => {
                if let Some(id) = same_as(id) {
                    self.command(&Cmd(id), w, cx);
                }
            }
        }
    }

    /// The walkthrough with the layouts, beside the notebook.
    pub(super) fn show_layouts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let step = json!({"walkthrough": {"category": walkthroughs::NOTEBOOKS, "step": "notebookProfile"},
            "options": true});
        self.guide_command_with(walkthroughs::OPEN, &step, w, cx);
    }

    /// The menu of the gear above a notebook.
    pub(in crate::workbench) fn customize_menu(&self) -> Option<NativeMenu> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return None;
        };
        if book.is_interactive() {
            return None;
        }
        let facts = self.plain_facts().with([
            ("activeEditor", "workbench.editor.notebook".into()),
            ("notebookEditorFocused", flag(true)),
        ]);
        let mut items = Items::of(IN_TITLE, &facts, &|id| Some(Box::new(Cmd(id))));
        if self.settings.get(GUIDED, "") == true {
            let title = translated(parts::title(SELECT));
            items.push(("notebookLayout", 0.), title, Box::new(Cmd(SELECT)), true);
        }
        Some(items.build())
    }

    pub(in crate::workbench) fn customize_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        self.customize_menu()?;
        let glyph = self.product_icons.get("gear", icons::drawn(GEAR));
        let button = tool_button("customize-notebook", "Customize Notebook...", cx)
            .child(icon(glyph, 16., crate::theme::palette(cx).icon))
            .on_click(cx.listener(|app, _, w, cx| {
                cx.stop_propagation();
                if let Some(menu) = app.customize_menu() {
                    app.open_menu("customize", menu, w, cx);
                }
            }));
        Some(button)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_has_the_settings_of_vs_code() {
        let get = |name, key| {
            let found = profile(name).unwrap().into_iter().find(|row| row.0 == key);
            found.unwrap().1
        };
        assert_eq!(get("default", "notebook.insertToolbarLocation"), "both");
        assert_eq!(
            get("jupyter", "notebook.cellToolbarLocation"),
            json!({"default": "left"})
        );
        assert_eq!(get("colab", "notebook.globalToolbar"), false);
        assert!(profile("other").is_none());
        let known: Vec<_> = preferences().map(|row| row.key).collect();
        for (key, _) in profile("colab").unwrap() {
            let own = known.iter().any(|known| known == key);
            assert!(own || key == "notebook.showCellStatusBar", "{key}");
        }
    }

    #[test]
    fn names_go_from_the_right_when_there_is_little_room() {
        let widths = [(60., 20.), (80., 20.), (50., 20.)];
        assert_eq!(Labels::Always.count(&widths, 0.), 3);
        assert_eq!(Labels::Never.count(&widths, 900.), 0);
        for (room, count) in [(190., 3), (189., 2), (159., 1), (99., 0), (10., 0)] {
            assert_eq!(Labels::Dynamic.count(&widths, room), count, "{room}");
        }
    }

    #[test]
    fn a_plus_without_a_name_means_code() {
        let own = |label| Own {
            command: "",
            glyph: ADD,
            label,
            named: false,
            enabled: true,
        };
        let all = || vec![own("Code"), own("Markdown"), own("Run All")];
        let names = |labels, room| {
            let (found, width) = fitting(all(), labels, room);
            let named = found.iter().filter(|own| own.named).count();
            (found.len(), named, width)
        };
        assert_eq!(names(Labels::Never, 900.), (2, 0, 2. * BARE));
        assert_eq!(
            names(Labels::Always, 900.),
            (3, 3, 19. * 7. + 42. + 3. * BARE)
        );
        // The others go into the menu.
        assert_eq!(
            names(Labels::Always, 200.),
            (2, 2, 12. * 7. + 28. + 2. * BARE)
        );
        assert_eq!(names(Labels::Always, 0.), (0, 0, 0.));
        assert_eq!(names(Labels::Never, 30.), (1, 0, BARE));
        assert_eq!(names(Labels::Dynamic, 900.).1, 3);
        assert_eq!(names(Labels::Dynamic, 130.), (2, 1, 42. + 2. * BARE));
    }

    #[test]
    fn labels_have_the_values_of_vs_code_and_older_ones() {
        let read = |value| Labels::read(&value);
        assert_eq!(read(json!(null)), Labels::Always);
        assert_eq!(read(json!(true)), Labels::Always);
        assert_eq!(read(json!("always")), Labels::Always);
        assert_eq!(read(json!(false)), Labels::Never);
        assert_eq!(read(json!("never")), Labels::Never);
        assert_eq!(read(json!("dynamic")), Labels::Dynamic);
    }

    #[test]
    fn the_commands_of_the_menu_exist() {
        for id in [LINES, TOOLS, CRUMBS] {
            let other = same_as(id).unwrap();
            assert!(COMMANDS.iter().any(|row| row.0 == other), "{other}");
        }
        for id in [
            SELECT, CONFIGURE, IN_MENU, RESET, PROFILE, LINES, TOOLS, CRUMBS,
        ] {
            assert!(handles(id) && !parts::title(id).is_empty(), "{id}");
        }
    }
}
