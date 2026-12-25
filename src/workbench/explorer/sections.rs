//! The views around the files in Explorer: open editors above them, the
//! outline and the timeline below. Which ones are shown belongs to the
//! profile. Their size and whether they are closed belong to the folder.
use super::*;
use serde::{Deserialize, Serialize};
use std::fs;
use view_locations::{Builtin, Inner, PaneAction};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum Section {
    OpenEditors,
    Outline,
    Timeline,
}
use Section::*;

pub(in crate::workbench) const HEADER: f32 = 25.;
pub(in crate::workbench) const ROW: f32 = 22.;

impl Section {
    pub const ALL: [Self; 3] = [OpenEditors, Outline, Timeline];

    pub fn title(self) -> &'static str {
        match self {
            OpenEditors => "Open Editors",
            Outline => "Outline",
            Timeline => "Timeline",
        }
    }

    /// The command that shows or hides it.
    pub fn toggle(self) -> &'static str {
        match self {
            OpenEditors => "workbench.explorer.openEditorsView.toggleVisibility",
            Outline => "outline.toggleVisibility",
            Timeline => "timeline.toggleVisibility",
        }
    }
}

/// The section that a command shows or hides.
pub(in crate::workbench) fn toggled(id: &str) -> Option<Section> {
    Section::ALL
        .into_iter()
        .find(|section| section.toggle() == id)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Place {
    collapsed: bool,
    /// How high the rows are, once someone moved the edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Memory([Place; 3]);

impl Default for Memory {
    fn default() -> Self {
        let place = |collapsed| Place {
            collapsed,
            height: None,
        };
        Self([place(false), place(true), place(true)])
    }
}

/// What differs from the usual choice of views.
type Shown = BTreeMap<Section, bool>;
const FILE: &str = "explorer-views.json";

fn load(dir: &Path) -> Result<Shown> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => Ok(crate::small_file::read(file)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Shown::new()),
        Err(error) => Err(error.into()),
    }
}

fn store(dir: &Path, section: Section, shown: bool) -> Result<Shown> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("explorer-views.lock"),
        "Explorer views are busy",
    )?;
    // Another window may have changed a different one.
    let mut views = load(dir)?;
    views.insert(section, shown);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &views)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(views)
}

#[derive(Default)]
pub(in crate::workbench) struct Sections {
    shown: Shown,
    memory: Memory,
    /// The view under the pointer and the one with the keyboard.
    pointed: Option<Section>,
    focused: Option<Section>,
}

impl Sections {
    pub fn load() -> Self {
        Self {
            shown: super::super::settings::profile()
                .and_then(|dir| load(&dir))
                .unwrap_or_default(),
            memory: Default::default(),
            pointed: None,
            focused: None,
        }
    }

    pub fn point(&mut self, section: Section, hovered: bool) {
        if hovered {
            self.pointed = Some(section);
        } else if self.pointed == Some(section) {
            self.pointed = None;
        }
    }

    pub fn shown(&self, section: Section) -> bool {
        let usual = section != OpenEditors;
        self.shown.get(&section).copied().unwrap_or(usual)
    }

    pub fn collapsed(&self, section: Section) -> bool {
        self.memory.0[section as usize].collapsed
    }

    pub fn collapse(&mut self, section: Section, collapsed: bool) {
        self.memory.0[section as usize].collapsed = collapsed;
    }

    /// Shown with its rows.
    pub fn open(&self, section: Section) -> bool {
        self.shown(section) && !self.collapsed(section)
    }

    pub fn height(&self, section: Section) -> Option<f32> {
        self.memory.0[section as usize].height
    }

    pub fn set_height(&mut self, section: Section, height: f32) {
        self.memory.0[section as usize].height = Some(height.max(2. * ROW));
    }

    pub fn memory(&self) -> Memory {
        self.memory.clone()
    }

    pub fn recall(&mut self, memory: Memory) {
        self.memory = memory;
    }
}

/// The edge above a section follows the pointer.
#[derive(Clone, Copy)]
pub(in crate::workbench) struct Drag {
    pub section: Section,
    pub height: f32,
    pub from: f32,
}

impl Drag {
    fn height(self, y: f32, space: f32) -> f32 {
        let most = (space - 200.).max(2. * ROW);
        (self.height + self.from - y).clamp(2. * ROW, most)
    }
}

impl Workbench {
    /// Whether the rows of a section are on the screen.
    pub(in crate::workbench) fn section_open(&self, section: Section) -> bool {
        self.inner_open(section.into())
    }

    /// Whether Explorer has the section with its rows.
    pub(in crate::workbench) fn section_here(&self, section: Section) -> bool {
        self.sections.open(section) && !self.view_locations.away(section.into())
    }

    pub(in crate::workbench) fn sync_sections(&mut self, w: &Window, cx: &gpui::App) {
        let views = [
            (OpenEditors, &self.open_editors.focus),
            (Outline, &self.outline.focus),
            (Timeline, &self.timeline.focus),
        ];
        let focused = views
            .into_iter()
            .find(|(_, focus)| focus.contains_focused(w, cx));
        self.sections.focused = focused.map(|(section, _)| section);
    }

    /// The buttons of a view show while someone uses it.
    pub(in crate::workbench) fn section_tools(&self, section: Section) -> bool {
        let state = &self.sections;
        let used = [state.pointed, state.focused].contains(&Some(section));
        let always = "workbench.view.alwaysShowHeaderActions";
        state.open(section) && (used || *self.settings.get(always, "") == true)
    }

    pub(in crate::workbench) fn drag_section(&mut self, drag: Drag, y: f32, space: f32) {
        let place = &mut self.sections.memory.0[drag.section as usize];
        place.height = Some(drag.height(y, space));
    }

    pub(in crate::workbench) fn toggle_section(
        &mut self,
        section: Section,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = Inner::from(section).view().to_owned();
        self.pane_action(&PaneAction::Toggle(view), w, cx);
    }

    pub(in crate::workbench) fn show_section(
        &mut self,
        section: Section,
        shown: bool,
        cx: &mut Context<Self>,
    ) {
        self.sections.shown.insert(section, shown);
        let stored = super::super::settings::profile().and_then(|dir| store(&dir, section, shown));
        match stored {
            Ok(views) => self.sections.shown = views,
            Err(error) => {
                let title = section.title();
                self.message("error", format!("{title} was not saved: {error:#}"), cx);
            }
        }
        cx.notify();
    }

    /// Show the section with its rows, for a command that goes there.
    pub(in crate::workbench) fn open_section(
        &mut self,
        section: Section,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inner = Inner::from(section);
        if self.view_locations.away(inner) {
            return self.present_view(inner.view(), false, w, cx);
        }
        if !self.sections.shown(section) {
            self.show_section(section, true, cx);
        }
        self.sections.collapse(section, false);
        self.show_side(Sidebar::Explorer, w, cx);
        cx.notify();
    }

    /// The menu of the "…" button above Explorer.
    pub(in crate::workbench) fn sections_menu(
        &mut self,
        bar: &toolbars::Bar,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let views = self.view_locations.guests(Builtin::Explorer);
        let menu = self.stack_menu_after(bar.above(), &views, None);
        self.open_menu_at("explorer", menu, position, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_keeps_which_views_are_shown() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut sections = Sections {
            shown: load(dir.path())?,
            ..Default::default()
        };
        let shown = |s: &Sections| Section::ALL.map(|section| s.shown(section));
        assert_eq!(shown(&sections), [false, true, true]);
        store(dir.path(), OpenEditors, true)?;
        store(dir.path(), Timeline, false)?;
        sections.shown = load(dir.path())?;
        assert_eq!(shown(&sections), [true, true, false]);
        // Outline and Timeline start closed. A hidden view is never open.
        assert!(sections.open(OpenEditors) && !sections.open(Outline));
        sections.collapse(Outline, false);
        sections.collapse(Timeline, false);
        assert!(sections.open(Outline) && !sections.open(Timeline));
        fs::write(dir.path().join(FILE), "[]")?;
        assert!(load(dir.path()).is_err());
        Ok(())
    }

    #[test]
    fn the_folder_keeps_sizes_and_closed_views() -> Result<()> {
        let mut sections = Sections::default();
        sections.collapse(OpenEditors, true);
        sections.memory.0[1].height = Some(120.);
        let saved = serde_json::to_string(&sections.memory())?;
        let mut next = Sections::default();
        next.recall(serde_json::from_str(&saved)?);
        assert_eq!(next.memory(), sections.memory());
        assert_eq!(next.height(Outline), Some(120.));
        Ok(())
    }

    #[test]
    fn an_edge_leaves_room_for_the_other_views() {
        let drag = Drag {
            section: Outline,
            height: 100.,
            from: 400.,
        };
        assert_eq!(drag.height(350., 800.), 150.);
        assert_eq!(drag.height(900., 800.), 44.);
        assert_eq!(drag.height(-900., 800.), 600.);
        assert_eq!(drag.height(-900., 100.), 44.);
    }

    #[test]
    fn commands_name_their_view() {
        for section in Section::ALL {
            assert_eq!(toggled(section.toggle()), Some(section));
        }
        assert_eq!(toggled("outline.focus"), None);
    }
}
