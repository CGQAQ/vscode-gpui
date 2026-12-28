//! The window title template, with the rules VS Code uses.
use super::*;
use view_locations::{Builtin, Side};

pub(in crate::workbench) const DEFAULT: &str = if cfg!(target_os = "macos") {
    "${activeEditorShort}${separator}${rootName}${separator}${folderLocation}${separator}${profileName}"
} else {
    "${dirty}${activeEditorShort}${separator}${rootName}${separator}${folderLocation}${separator}${profileName}${separator}${appName}"
};
pub(in crate::workbench) const SEPARATOR: &str = if cfg!(target_os = "macos") {
    " — "
} else {
    " - "
};

enum Part {
    Text(String),
    Separator,
}

/// Put values into `${name}` and drop separators that have nothing on a side.
pub(in crate::workbench) fn fill(
    template: &str,
    separator: &str,
    mut value: impl FnMut(&str) -> String,
) -> String {
    let mut parts = vec![];
    let mut text = String::new();
    let mut inside = false;
    for c in template.chars() {
        match c {
            _ if c == '$' || c == '{' && inside => {
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                inside = true;
            }
            '}' if inside => {
                let name = std::mem::take(&mut text);
                if name == "separator" {
                    if !matches!(parts.last(), Some(Part::Separator)) {
                        parts.push(Part::Separator);
                    }
                } else {
                    let value = value(&name);
                    if !value.is_empty() {
                        parts.push(Part::Text(value));
                    }
                }
                inside = false;
            }
            c => text.push(c),
        }
    }
    if !text.is_empty() && !inside {
        parts.push(Part::Text(text));
    }
    let beside = |at: Option<usize>| matches!(at.and_then(|at| parts.get(at)), Some(Part::Text(text)) if !text.is_empty());
    parts
        .iter()
        .enumerate()
        .map(|(ix, part)| match part {
            Part::Text(text) => text.as_str(),
            Part::Separator if beside(ix.checked_sub(1)) && beside(Some(ix + 1)) => separator,
            Part::Separator => "",
        })
        .collect()
}

impl Workbench {
    /// The value of one variable of `window.title`.
    fn title_value(&self, name: &str, ix: usize, w: &Window, cx: &App) -> String {
        let tab = self.tabs.get(ix);
        let path = tab.and_then(Tab::file);
        let folder = path.and_then(Path::parent);
        let project = &self.workspace.project;
        // A single folder counts for files elsewhere, too.
        let root = match path {
            _ if !project.multi() => project.folders.first(),
            Some(path) => project.folder(path),
            None => None,
        };
        let full = |path: Option<&Path>| path.map(workspace::full_label).unwrap_or_default();
        let near = |path: &Path| project.label(path);
        match name {
            "activeEditorShort" if tab.is_some() => self.tab_name(ix),
            "activeEditorMedium" => match (path, tab) {
                (Some(path), _) => near(path),
                (None, Some(_)) => self.tab_name(ix),
                _ => String::new(),
            },
            "activeEditorLong" => match (path, tab) {
                (None, Some(_)) => self.tab_name(ix),
                _ => full(path),
            },
            "activeEditorLanguageId" => tab
                .and_then(Tab::doc)
                .map(|doc| doc.language().to_owned())
                .unwrap_or_default(),
            "activeFolderShort" => folder
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            "activeFolderMedium" => folder.map(near).unwrap_or_default(),
            "activeFolderLong" => full(folder),
            "folderName" => root.map(|folder| folder.name.clone()).unwrap_or_default(),
            "folderPath" => full(root.map(|folder| folder.path.as_path())),
            "rootName" => project.name(),
            "rootNameShort" => project.short_name(),
            "rootPath" => match &project.file {
                Some(file) => full(Some(file)),
                None if project.multi() => String::new(),
                None => full(project.folders.first().map(|folder| folder.path.as_path())),
            },
            "profileName" => {
                let profile = self.profiles.mark();
                profile.map(|(name, _)| name.to_owned()).unwrap_or_default()
            }
            "appName" => APP.into(),
            "remoteName" => self
                .authority()
                .map(crate::remote::place)
                .or_else(|| crate::remote::provided::host(&self.workspace.root))
                .unwrap_or_default(),
            "dirty" if tab.is_some() && self.has_changes(ix) => "● ".into(),
            "focusedView" => self.focused_view(w, cx),
            "activeRepositoryName" if !self.git.branch.is_empty() => self.git_folder_name(),
            "activeRepositoryBranchName" => self.git.branch.clone(),
            "activeEditorState" => path.map(|path| self.state_words(path)).unwrap_or_default(),
            // The names of VS Code count more than those of extensions.
            "activeEditorShort" | "dirty" | "activeRepositoryName" => String::new(),
            _ => self.frame.variables.get(name).cloned().unwrap_or_default(),
        }
    }

    fn focused_view(&self, w: &Window, cx: &App) -> String {
        if self.focused_terminal(w, cx).is_some() {
            return "Terminal".into();
        }
        // One of several views, in any place.
        let panes = &self.view_locations.panes;
        if let Some(view) = panes.focused.as_deref()
            && self.view_locations.contribution(view).is_some()
            && (view_locations::Inner::of_view(view).is_some()
                || panes.focus(view).is_some_and(|focus| {
                    focus.head.is_focused(w) || focus.body.contains_focused(w, cx)
                }))
        {
            return self.view_title(view);
        }
        if self.parts.primary.contains_focused(w, cx) || self.explorer.focus.is_focused(w) {
            return self.sidebar.builtin().map_or("", Builtin::title).into();
        }
        if self.parts.panel.contains_focused(w, cx) {
            return match self.bottom {
                Bottom::Problems => "Problems",
                Bottom::Comments => "Comments",
                Bottom::Output => "Output",
                Bottom::Tasks => "Tasks",
                Bottom::Debug => "Debug Console",
                Bottom::Terminal => "Terminal",
                Bottom::Ports => "Ports",
                Bottom::TestResults => "Test Results",
                Bottom::Views => {
                    let place = self.shown_place(Side::Panel);
                    return place.map(|id| self.place_name(&id)).unwrap_or_default();
                }
                Bottom::RefactorPreview => "Refactor Preview",
            }
            .into();
        }
        String::new()
    }

    /// What the box in the title bar says.
    pub(in crate::workbench) fn center_label(&self, w: &Window, cx: &App) -> String {
        let ix = self.groups.outer(self.active);
        let differs = |name: &str, usual: &str| {
            let now = self.settings.get(name, "");
            now.as_str().is_some_and(|now| now != usual)
        };
        let own = self.reader_optimized()
            || differs("window.title", DEFAULT)
            || differs("window.titleSeparator", SEPARATOR);
        let label = if own {
            self.bare_title(ix, w, cx)
        } else if self.settings.get("workbench.editor.showTabs", "") == "none"
            && self.tabs.get(ix).is_some()
        {
            self.title_value("dirty", ix, w, cx) + &self.tab_name(ix)
        } else {
            self.workspace.project.name()
        };
        let label = match label.trim() {
            "" => "Search".to_owned(),
            label => label.replace("\r\n", "⏎").replace(['\n', '\r'], "⏎"),
        };
        self.decorated(label)
    }

    /// The title of a window that shows this editor.
    pub(in crate::workbench) fn window_title(&self, ix: usize, w: &Window, cx: &App) -> String {
        let title = self.bare_title(ix, w, cx);
        // Taskbars and window lists need a name.
        self.decorated(if title.is_empty() { APP.into() } else { title })
    }

    /// A title with what is special about its window.
    fn decorated(&self, title: String) -> String {
        let title = self.title_of_development(title);
        match crate::elevated::is_administrator() {
            true => format!("{title} {}", crate::elevated::MARK),
            false => title,
        }
    }

    fn bare_title(&self, ix: usize, w: &Window, cx: &App) -> String {
        let ix = self.groups.outer(ix);
        let template = self.settings.get("window.title", "");
        let template = template.as_str().unwrap_or(DEFAULT);
        let longer = self.title_for_reader(template);
        let separator = self.settings.get("window.titleSeparator", "");
        let title = fill(
            longer.as_deref().unwrap_or(template),
            separator.as_str().unwrap_or(SEPARATOR),
            |name| self.title_value(name, ix, w, cx),
        );
        title.trim().replace(['\n', '\r'], " ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separators_need_text_on_both_sides() {
        let fill = |template: &str| {
            fill(template, " - ", |name| match name {
                "dirty" => "● ".into(),
                "activeEditorShort" => "a.rs".into(),
                "rootName" => "demo".into(),
                "appName" => "App".into(),
                _ => String::new(),
            })
        };
        assert!(fill(DEFAULT).contains("a.rs"));
        for (template, title) in [
            (
                "${dirty}${activeEditorShort}${separator}${rootName}${separator}${appName}",
                "● a.rs - demo - App",
            ),
            ("${none}${separator}${rootName}${separator}${none}", "demo"),
            ("${none}${separator}${none}${separator}${rootName}", "demo"),
            (
                "${rootName}${separator}${none}${separator}${appName}",
                "demo - App",
            ),
            ("in ${rootName}: ${unknown}", "in demo: "),
            ("[${separator}]", "[ - ]"),
            ("${separator}", ""),
            ("plain", "plain"),
            ("$rootName}", "demo"),
            ("open ${rootName", "open "),
            ("costs $5 {a}", "costs 5 "),
        ] {
            assert_eq!(fill(template), title, "{template}");
        }
    }
}
