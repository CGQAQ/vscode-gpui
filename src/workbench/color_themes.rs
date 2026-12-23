//! The list of color themes with its preview, themes that follow the system,
//! and theme files.
use super::*;
use theme::{ColorTheme, DARK, LIGHT};

pub(super) const TOGGLE: &str = "workbench.action.toggleLightDarkThemes";
pub(super) const BROWSE: &str = "workbench.action.browseColorThemesInMarketplace";
pub(super) const GENERATE: &str = "workbench.action.generateColorTheme";
pub(super) const PREVIEW: &str = "codeGPUI.previewThemeFile";

pub(super) const THEME: &str = "workbench.colorTheme";
pub(super) const DETECT: &str = "window.autoDetectColorScheme";
/// The settings with a theme for each kind, and their defaults.
pub(super) const PREFERRED: [(&str, &str, &str); 4] = [
    ("dark", "workbench.preferredDarkColorTheme", DARK),
    ("light", "workbench.preferredLightColorTheme", LIGHT),
    (
        "hcDark",
        "workbench.preferredHighContrastColorTheme",
        "Default High Contrast",
    ),
    (
        "hcLight",
        "workbench.preferredHighContrastLightColorTheme",
        "Default High Contrast Light",
    ),
];

const DRAFT: &str = "Theme file";
const NOTICE: &str = "This is a preview of ";

pub(super) fn handles(id: &str) -> bool {
    [TOGGLE, BROWSE, GENERATE, PREVIEW].contains(&id)
}

/// A setting with the name of a color theme, and its default.
pub(super) fn setting(key: &str) -> Option<(&'static str, &'static str)> {
    let kinds = PREFERRED.iter().map(|(_, key, default)| (*key, *default));
    std::iter::once((THEME, DARK))
        .chain(kinds)
        .find(|(name, _)| *name == key)
}

fn preferred(kind: &str) -> &'static str {
    let entry = PREFERRED.iter().find(|(name, ..)| *name == kind);
    entry.map_or(PREFERRED[0].1, |(_, key, _)| key)
}

/// What a dark theme changes to, and so on.
fn opposite(kind: &str) -> &'static str {
    match kind {
        "light" => "dark",
        "hcLight" => "hcDark",
        "hcDark" => "hcLight",
        _ => "light",
    }
}

fn group(kind: &str) -> &'static str {
    match kind {
        "light" => "light themes",
        "dark" => "dark themes",
        _ => "high contrast themes",
    }
}

fn named<'a>(themes: &'a [ColorTheme], id: &str) -> Option<&'a ColorTheme> {
    let find = |by: fn(&ColorTheme) -> &str| themes.iter().find(|theme| by(theme) == id);
    find(|theme| &theme.id).or_else(|| find(|theme| &theme.label))
}

/// The themes of the list, with those of one kind first.
fn order(themes: &[ColorTheme], first: &str) -> Vec<usize> {
    let mut rows: Vec<_> = (0..themes.len())
        .filter(|&ix| themes[ix].source != DRAFT)
        .collect();
    rows.sort_by_cached_key(|&ix| {
        let theme = &themes[ix];
        let groups = ["light themes", "dark themes", "high contrast themes"];
        let place = groups.iter().position(|name| *name == group(&theme.kind));
        (
            group(&theme.kind) != group(first),
            place,
            ![DARK, LIGHT].contains(&theme.id.as_str()),
            theme.label.to_lowercase(),
        )
    });
    rows
}

fn is_theme(name: &str, text: &str) -> bool {
    name.to_ascii_lowercase().ends_with("-color-theme.json")
        || text.contains("vscode://schemas/color-theme")
        || text.contains("\"tokenColors\"")
}

#[derive(Default)]
pub(super) struct State {
    /// Shown instead of the theme of the settings.
    preview: Option<String>,
    /// The theme of the settings when a preview without a list started.
    kept: Option<String>,
    next: Option<Task<()>>,
    /// The setting that the list changes, if the settings page opened it.
    target: Option<&'static str>,
    dark: bool,
}

impl State {
    /// The theme to show. Another theme in the settings ends a preview.
    fn choose<'a>(&'a mut self, configured: &'a str, listed: bool) -> &'a str {
        if !listed && self.kept.as_deref() != Some(configured) {
            self.preview = None;
            self.kept = None;
        }
        self.preview.as_deref().unwrap_or(configured)
    }

    #[cfg(feature = "smoke")]
    pub fn set_system(&mut self, dark: bool) {
        self.dark = dark;
    }
}

impl Workbench {
    pub(super) fn watch_appearance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.color_themes.dark = dark(w);
        cx.observe_window_appearance(w, |app, w, cx| {
            app.color_themes.dark = dark(w);
            app.refresh_color_themes(None, cx);
        })
        .detach();
    }

    fn follows_system(&self) -> bool {
        self.settings.get(DETECT, "") == true
    }

    /// The setting with the theme for now.
    fn theme_setting(&self) -> &'static str {
        match (self.follows_system(), self.color_themes.dark) {
            (false, _) => THEME,
            (_, true) => preferred("dark"),
            (_, false) => preferred("light"),
        }
    }

    fn theme_in(&self, key: &str) -> String {
        let value = self.settings.get(key, "").as_str();
        value
            .or(setting(key).map(|(_, default)| default))
            .unwrap_or_default()
            .to_owned()
    }

    /// `selected` is a newer value that the extension host has seen.
    pub(super) fn refresh_color_themes(&mut self, selected: Option<&str>, cx: &mut Context<Self>) {
        let mut themes = theme::builtins();
        themes.extend_from_slice(&self.contributed_themes);
        for theme in &mut themes {
            theme.customize(&self.settings.user, &self.settings.workspace);
        }
        let key = self.theme_setting();
        let selected = selected.filter(|_| key == THEME);
        let configured = selected.map_or_else(|| self.theme_in(key), str::to_owned);
        let listed = matches!(self.picker, Some(Picker::Themes));
        let default = setting(key).map_or(DARK, |(_, default)| default);
        let shown = self.color_themes.choose(&configured, listed);
        let previews = shown != configured;
        let selected = [shown, &configured, default]
            .into_iter()
            .find_map(|id| named(&themes, id))
            .unwrap_or(&themes[0]);
        let active = cx.global::<theme::Active>();
        if selected.id != active.id || !self.themes.contains(selected) {
            selected.apply(cx);
        }
        // A theme that switches between light and dark brings its own font.
        self.refresh_fonts(cx);
        self.refresh_motion(cx);
        self.themes = themes;
        let notice = self.toast.as_ref().map_or("", |(_, text)| text);
        if !previews && notice.starts_with(NOTICE) {
            self.toast = None;
        }
    }

    /// Open the list for the theme of now, or for one of the settings.
    pub(super) fn pick_theme(
        &mut self,
        target: Option<&'static str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            self.dismiss(w, cx);
        }
        self.color_themes.target = target;
        self.pick(Picker::Themes, w, cx);
        let hint = self.theme_hint();
        self.query
            .update(cx, |query, cx| query.set_placeholder(hint, w, cx));
    }

    pub(super) fn theme_hint(&self) -> &'static str {
        match self.list_setting() {
            THEME => "Select Color Theme (detect system color mode disabled)",
            key if key == preferred("dark") => "Select Color Theme for System Dark Mode",
            key if key == preferred("light") => "Select Color Theme for System Light Mode",
            key if key == preferred("hcDark") => "Select Color Theme for High Contrast Dark Mode",
            _ => "Select Color Theme for High Contrast Light Mode",
        }
    }

    /// The setting that the open list changes.
    fn list_setting(&self) -> &'static str {
        self.color_themes
            .target
            .unwrap_or_else(|| self.theme_setting())
    }

    /// The rows in their order, and the texts next to them.
    pub(super) fn theme_rows(&self) -> Vec<(usize, String)> {
        let key = self.list_setting();
        let kind = PREFERRED.iter().find(|(_, name, _)| *name == key);
        let current = self.current_theme();
        let rows = order(&self.themes, kind.map_or("light", |(kind, ..)| kind));
        let detail = |ix: usize| {
            let theme = &self.themes[ix];
            let mark = if Some(ix) == current { "✓ " } else { "" };
            let source = match theme.id.as_str() {
                DARK => "Default Dark",
                LIGHT => "Default Light",
                _ => &theme.source,
            };
            format!("{mark}{source}")
        };
        rows.into_iter().map(|ix| (ix, detail(ix))).collect()
    }

    /// The row to start at.
    pub(super) fn current_theme(&self) -> Option<usize> {
        let id = self.theme_in(self.list_setting());
        let theme = named(&self.themes, &id)?;
        self.themes.iter().position(|other| other.id == theme.id)
    }

    /// Names of groups, and the way to more themes at the end.
    pub(super) fn finish_theme_rows(&self, rows: &mut Vec<Choice>, query: &str) {
        if query.is_empty() {
            let mut last = "";
            for row in rows.iter_mut() {
                let name = group(&self.themes[row.index].kind);
                row.group = (name != last).then(|| name.into());
                last = name;
            }
        }
        if !self.disable_extensions {
            rows.push(Choice {
                index: self.themes.len(),
                title: "Install Additional Color Themes...".into(),
                score: usize::MAX,
                ..Default::default()
            });
        }
    }

    /// Show the theme of the selected row soon.
    pub(super) fn preview_theme_row(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.picker, Some(Picker::Themes)) {
            return;
        }
        let row = self.choices.get(self.selected).map(|row| row.index);
        let theme = row.and_then(|ix| self.themes.get(ix));
        let id = theme.map(|theme| theme.id.clone());
        self.color_themes.next = Some(cx.spawn(async move |this, cx| {
            let delay = Duration::from_millis(200);
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |app, cx| {
                app.color_themes.preview = id;
                app.refresh_color_themes(None, cx);
            });
        }));
    }

    /// Back to the theme of the settings.
    pub(super) fn end_theme_preview(&mut self, cx: &mut Context<Self>) {
        let dark = self.color_themes.dark;
        self.color_themes = State {
            dark,
            ..Default::default()
        };
        self.refresh_color_themes(None, cx);
    }

    pub(super) fn choose_theme(
        &mut self,
        row: Option<usize>,
        query: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = self.list_setting();
        let theme = row.and_then(|ix| self.themes.get(ix));
        if let Some(id) = theme.map(|theme| theme.id.clone()) {
            self.save_theme(key, &id, cx);
        } else if row.is_some() {
            self.search_themes(query, w, cx);
        }
        self.end_theme_preview(cx);
    }

    /// Write the setting where it is set now.
    fn save_theme(&mut self, key: &str, id: &str, cx: &mut Context<Self>) {
        if self.theme_in(key) != id {
            let workspace = self.settings.workspace.get(key).is_some();
            self.set_preference(workspace, key, json!(id), cx);
        }
    }

    fn search_themes(&mut self, query: &str, w: &mut Window, cx: &mut Context<Self>) {
        let text = format!("category:themes {}", query.trim());
        self.search_for(text.trim_end().to_owned(), w, cx);
    }

    /// Open the Extensions view with a search.
    pub(super) fn search_for(&mut self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        if !self.disable_extensions {
            self.show_side(Sidebar::Extensions, w, cx);
            self.set_extension_query(text, w, cx);
        }
    }

    fn toggle_theme(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.follows_system() {
            let text = format!(
                "Cannot toggle between light and dark themes when `{DETECT}` is enabled in settings."
            );
            let prompt = w.prompt(
                PromptLevel::Info,
                &text,
                None,
                &["Open Settings", "Cancel"],
                cx,
            );
            cx.spawn_in(w, async move |this, cx| {
                if matches!(prompt.await, Ok(0)) {
                    let _ = this.update_in(cx, |app, w, cx| app.show_settings(Some(DETECT), w, cx));
                }
            })
            .detach();
            return;
        }
        let key = preferred(opposite(&cx.global::<theme::Active>().kind));
        let wanted = self.theme_in(key);
        match named(&self.themes, &wanted).map(|theme| theme.id.clone()) {
            Some(id) => {
                self.save_theme(THEME, &id, cx);
                self.end_theme_preview(cx);
            }
            None => self.message(
                "info",
                format!("The color theme “{wanted}” of {key} is not installed."),
                cx,
            ),
        }
    }

    /// Show a theme until the settings name another one.
    pub(super) fn keep_theme_preview(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(theme) = named(&self.themes, &id) else {
            return;
        };
        if theme.source == DRAFT {
            let text = format!(
                "{NOTICE}{}. Open the list of color themes and close it to end the preview.",
                theme.label
            );
            self.message("info", text, cx);
        }
        self.color_themes.next = None;
        self.color_themes.kept = Some(self.theme_in(self.theme_setting()));
        self.color_themes.preview = Some(id);
        self.refresh_color_themes(None, cx);
    }

    /// The path, the name and the text of an open theme file.
    fn theme_file(&self) -> Option<(Option<&Path>, &str, &SharedString)> {
        let (path, name, language, text) = match self.tabs.get(self.active)? {
            Tab::Virtual(doc) => (None, &doc.title, doc.language.as_str(), &doc.text),
            _ => {
                let doc = self.tabs[self.model_index(self.active)?].doc()?;
                (doc.path.as_deref(), &doc.title, doc.language(), &doc.text)
            }
        };
        let json = matches!(language, "json" | "jsonc");
        (json && is_theme(name, text)).then_some((path, name.as_str(), text))
    }

    pub(super) fn hides_theme_command(&self, id: &str) -> bool {
        match id {
            BROWSE => self.disable_extensions,
            GENERATE => self.host.is_none(),
            PREVIEW => self.host.is_none() || self.theme_file().is_none(),
            _ => false,
        }
    }

    pub(super) fn theme_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            TOGGLE => self.toggle_theme(w, cx),
            BROWSE => self.search_themes("", w, cx),
            GENERATE => {
                let active = cx.global::<theme::Active>();
                let Some(theme) = self.themes.iter().find(|theme| theme.id == active.id) else {
                    return;
                };
                let colors = match theme.is_builtin() {
                    true => cx.global::<crate::webview::WebTheme>().0["colors"].clone(),
                    false => json!(theme.colors),
                };
                self.send(json!({
                    "type": "generateColorTheme", "kind": theme.kind,
                    "colors": colors, "tokens": theme.token_colors(),
                }));
            }
            PREVIEW => match self.theme_file() {
                Some((path, name, text)) => self.send(json!({
                    "type": "previewThemeFile", "path": path, "name": name, "text": text.as_ref(),
                })),
                None => self.message("info", "Open a color theme file first.", cx),
            },
            _ => {}
        }
    }
}

fn dark(w: &Window) -> bool {
    use gpui::WindowAppearance::*;
    matches!(w.appearance(), Dark | VibrantDark)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(id: &str, label: &str, kind: &str, source: &str) -> ColorTheme {
        ColorTheme {
            id: id.into(),
            label: label.into(),
            kind: kind.into(),
            source: source.into(),
            colors: Default::default(),
            tokens: Default::default(),
        }
    }

    #[test]
    fn themes_are_in_groups_with_the_default_first() {
        let mut themes = theme::builtins();
        themes.extend([
            theme("a", "Zebra", "light", "x.y"),
            theme("b", "contrast", "hcLight", "x.y"),
            theme("c", "Apple", "dark", "x.y"),
            theme("d", "Contrast", "hcDark", "x.y"),
            theme("e", "amber", "light", "x.y"),
            theme("theme file", "my.json", "dark", DRAFT),
        ]);
        let ids = |first| -> Vec<_> {
            let rows = order(&themes, first).into_iter();
            rows.map(|ix| themes[ix].id.as_str()).collect()
        };
        assert_eq!(ids("light"), [LIGHT, "e", "a", DARK, "c", "b", "d"]);
        assert_eq!(ids("dark"), [DARK, "c", LIGHT, "e", "a", "b", "d"]);
        assert_eq!(ids("hcDark"), ["b", "d", LIGHT, "e", "a", DARK, "c"]);
    }

    #[test]
    fn a_theme_is_found_by_its_id_before_its_name() {
        let themes = [
            theme("One", "Two", "dark", ""),
            theme("Two", "x", "dark", ""),
        ];
        assert_eq!(named(&themes, "Two").unwrap().id, "Two");
        assert_eq!(named(&themes, "x").unwrap().id, "Two");
        assert!(named(&themes, "Three").is_none());
    }

    #[test]
    fn every_kind_has_a_setting_and_an_opposite() {
        for (kind, key, default) in PREFERRED {
            assert_eq!(opposite(opposite(kind)), kind);
            assert_eq!(preferred(kind), key);
            assert_eq!(setting(key), Some((key, default)));
        }
        assert_eq!(setting(THEME), Some((THEME, DARK)));
        assert_eq!(setting("workbench.iconTheme"), None);
    }

    #[test]
    fn a_preview_ends_with_its_list_or_with_another_setting() {
        let mut state = State {
            preview: Some("b".into()),
            ..Default::default()
        };
        assert_eq!(state.choose("a", true), "b");
        assert_eq!(state.choose("a", false), "a");
        assert_eq!(state.choose("a", true), "a");
        state.preview = Some("b".into());
        state.kept = Some("a".into());
        assert_eq!(state.choose("a", false), "b");
        assert_eq!(state.choose("c", false), "c");
        assert_eq!(state.choose("a", false), "a");
    }

    #[test]
    fn theme_files_have_a_name_a_schema_or_token_colors() {
        assert!(is_theme("Paper-color-theme.json", "{}"));
        assert!(is_theme(
            "Untitled-1",
            "{\"$schema\": \"vscode://schemas/color-theme\"}"
        ));
        assert!(is_theme("paper.json", "{\"tokenColors\": []}"));
        assert!(!is_theme("paper.json", "{\"colors\": {}}"));
    }
}
