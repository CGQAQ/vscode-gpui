//! How tabs look and how much room they take, from the editor settings.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sizing {
    /// Wide enough for the name.
    Fit,
    /// Give up width before the strip scrolls.
    Shrink,
    /// Equal widths between two limits.
    Fixed(f32, f32),
    /// Only an icon. Pinned tabs can use this.
    Compact,
    /// A pinned tab of one short width.
    Short,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Folder {
    /// Only when two tabs have the same name.
    Ambiguous,
    Name,
    Relative,
    Absolute,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Style {
    sizing: Sizing,
    pinned: Sizing,
    pub(super) folder: Folder,
    pub(super) icons: bool,
    pub(super) index: bool,
    pub(super) close: bool,
    pub(super) unpin: bool,
    /// Whether a tab has room for its button before the pointer is on it.
    pub(super) reserve: bool,
    pub(super) button_first: bool,
    pub(super) highlight: bool,
    pub(super) wrap: bool,
    pub(super) pinned_row: bool,
    pub(super) height: f32,
}

impl Style {
    pub(super) fn read(get: impl Fn(&str) -> Value) -> Self {
        let editor = |key: &str| get(&format!("workbench.editor.{key}"));
        let on = |key: &str| editor(key) == true;
        let unless_off = |key: &str| editor(key) != false;
        // VS Code never goes below the width of an icon and its button.
        let width = |key: &str, default: f64| {
            editor(key).as_f64().unwrap_or(default).clamp(38., 2000.) as f32
        };
        Self {
            sizing: match editor("tabSizing").as_str() {
                Some("shrink") => Sizing::Shrink,
                Some("fixed") => {
                    let low = width("tabSizingFixedMinWidth", 50.);
                    Sizing::Fixed(low, width("tabSizingFixedMaxWidth", 160.).max(low))
                }
                _ => Sizing::Fit,
            },
            pinned: match editor("pinnedTabSizing").as_str() {
                Some("compact") => Sizing::Compact,
                Some("shrink") => Sizing::Short,
                _ => Sizing::Fit,
            },
            folder: match editor("labelFormat").as_str() {
                Some("short") => Folder::Name,
                Some("medium") => Folder::Relative,
                Some("long") => Folder::Absolute,
                _ => Folder::Ambiguous,
            },
            icons: unless_off("showIcons"),
            index: on("showTabIndex"),
            close: unless_off("tabActionCloseVisibility"),
            unpin: unless_off("tabActionUnpinVisibility"),
            reserve: unless_off("tabActionReserveSpace"),
            button_first: editor("tabActionLocation") == "left",
            highlight: on("highlightModifiedTabs"),
            wrap: on("wrapTabs"),
            pinned_row: on("pinnedTabsOnSeparateRow"),
            height: if get("window.density.editorTabHeight") == "compact" {
                22.
            } else {
                35.
            },
        }
    }

    /// A pinned tab keeps the common size unless a setting says otherwise.
    pub(super) fn size(&self, pinned: bool) -> Sizing {
        match self.pinned {
            Sizing::Fit => self.sizing,
            size if pinned => size,
            _ => self.sizing,
        }
    }
}

/// Where the buttons for the active editor are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Actions {
    Tabs,
    Title,
    Hidden,
}

impl Actions {
    /// Without tabs, they move to the title bar.
    pub(super) fn read(location: &Value, tabs: &str) -> Self {
        match location.as_str() {
            Some("hidden") => Self::Hidden,
            Some("titleBar") => Self::Title,
            _ if tabs == "none" => Self::Title,
            _ => Self::Tabs,
        }
    }
}

impl Folder {
    /// The text after the name of a file in `folder`.
    pub(super) fn label(self, folder: &Path, relative: &Path, ambiguous: bool) -> Option<String> {
        let path = match self {
            Self::Ambiguous if !ambiguous => return None,
            Self::Name => return folder.file_name().map(|s| s.to_string_lossy().into()),
            Self::Ambiguous | Self::Relative => relative,
            Self::Absolute => folder,
        };
        Some(path.to_string_lossy().into_owned()).filter(|text| !text.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(settings: Value) -> Style {
        Style::read(|key| settings[key].clone())
    }

    #[test]
    fn unset_settings_match_the_defaults_of_vs_code() {
        let plain = style(json!({}));
        assert_eq!(plain.size(false), Sizing::Fit);
        assert_eq!(plain.size(true), Sizing::Fit);
        assert_eq!(plain.folder, Folder::Ambiguous);
        assert!(plain.icons && plain.close && plain.unpin && plain.reserve);
        assert!(!plain.index && !plain.wrap && !plain.highlight && !plain.button_first);
        assert_eq!(plain.height, 35.);
    }

    #[test]
    fn pinned_tabs_follow_the_common_size_until_they_have_their_own() {
        let fixed = style(json!({
            "workbench.editor.tabSizing": "fixed",
            "workbench.editor.tabSizingFixedMinWidth": 90,
            "workbench.editor.tabSizingFixedMaxWidth": 60,
        }));
        assert_eq!(fixed.size(true), Sizing::Fixed(90., 90.));
        let compact = style(json!({
            "workbench.editor.tabSizing": "shrink",
            "workbench.editor.pinnedTabSizing": "compact",
        }));
        assert_eq!(compact.size(true), Sizing::Compact);
        assert_eq!(compact.size(false), Sizing::Shrink);
        let narrow = style(json!({
            "workbench.editor.tabSizing": "fixed",
            "workbench.editor.tabSizingFixedMinWidth": 1,
        }));
        assert_eq!(narrow.size(false), Sizing::Fixed(38., 160.));
    }

    #[test]
    fn editor_actions_move_to_the_title_bar_without_tabs() {
        let read = |location: Value, tabs| Actions::read(&location, tabs);
        assert_eq!(read(Value::Null, "multiple"), Actions::Tabs);
        assert_eq!(read(json!("default"), "none"), Actions::Title);
        assert_eq!(read(json!("titleBar"), "single"), Actions::Title);
        assert_eq!(read(json!("hidden"), "none"), Actions::Hidden);
    }

    #[test]
    fn folders_follow_the_label_format() {
        let folder = Path::new("/work/app/src");
        let relative = Path::new("app/src");
        let label = |format: Folder, same| format.label(folder, relative, same);
        assert_eq!(label(Folder::Ambiguous, false), None);
        assert_eq!(label(Folder::Ambiguous, true).unwrap(), "app/src");
        assert_eq!(label(Folder::Name, false).unwrap(), "src");
        assert_eq!(label(Folder::Relative, false).unwrap(), "app/src");
        assert_eq!(label(Folder::Absolute, false).unwrap(), "/work/app/src");
        // A file directly in the workspace has no relative folder to show.
        assert_eq!(Folder::Relative.label(folder, Path::new(""), true), None);
    }
}
