//! The color theme of the settings or of the system, the list of all themes
//! with its preview, and theme files.
use super::*;
use gpui::App;
use picker::{Choice, Picker};
use theme::{CONTRAST_DARK, CONTRAST_LIGHT, ColorTheme, DARK, LIGHT};

pub(super) const TOGGLE: &str = "workbench.action.toggleLightDarkThemes";
pub(super) const BROWSE: &str = "workbench.action.browseColorThemesInMarketplace";
pub(super) const GENERATE: &str = "workbench.action.generateColorTheme";
pub(super) const PREVIEW: &str = "codeGPUI.previewThemeFile";
pub(super) const TRY_NEW: &str = "workbench.action.tryNewDefaultThemes";

pub(super) const THEME: &str = "workbench.colorTheme";
pub(super) const DETECT: &str = "window.autoDetectColorScheme";
pub(super) const DETECT_CONTRAST: &str = "window.autoDetectHighContrast";
/// The settings with a theme for each kind, and their defaults.
pub(super) const PREFERRED: [(&str, &str, &str); 4] = [
    ("dark", "workbench.preferredDarkColorTheme", DARK),
    ("light", "workbench.preferredLightColorTheme", LIGHT),
    (
        "hcDark",
        "workbench.preferredHighContrastColorTheme",
        CONTRAST_DARK,
    ),
    (
        "hcLight",
        "workbench.preferredHighContrastLightColorTheme",
        CONTRAST_LIGHT,
    ),
];

const DRAFT: &str = "Theme file";
const NOTICE: &str = "This is a preview of ";

pub(super) fn handles(id: &str) -> bool {
    [TOGGLE, BROWSE, GENERATE, PREVIEW, TRY_NEW].contains(&id)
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

/// The letters are together somewhere, or the first ones of words.
fn close(row: &Choice, query: &str) -> bool {
    let has = |text: &str| {
        let words = text.split(|c: char| !c.is_alphanumeric());
        let initials: String = words.filter_map(|word| word.chars().next()).collect();
        text.to_lowercase().contains(query) || initials.to_lowercase().contains(query)
    };
    has(&row.title) || has(&row.detail)
}

fn named<'a>(themes: &'a [ColorTheme], id: &str) -> Option<&'a ColorTheme> {
    let find = |id: &str, by: fn(&ColorTheme) -> &str| themes.iter().find(|theme| by(theme) == id);
    let current = theme::current_id(id);
    find(current, |theme| &theme.id).or_else(|| find(id, |theme| &theme.label))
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

/// How the system looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct System {
    pub dark: bool,
    pub contrast: bool,
}

impl System {
    #[cfg(not(any(test, feature = "smoke")))]
    fn read(w: &Window) -> Self {
        use gpui::WindowAppearance::*;
        let dark = matches!(w.appearance(), Dark | VibrantDark);
        match contrast() {
            Some(dark) => Self {
                dark: dark.unwrap_or(matches!(w.appearance(), Dark | VibrantDark)),
                contrast: true,
            },
            None => Self {
                dark,
                contrast: false,
            },
        }
    }

    /// Checks must not depend on the settings of the computer.
    #[cfg(any(test, feature = "smoke"))]
    fn read(_: &Window) -> Self {
        Self {
            dark: true,
            contrast: false,
        }
    }

    /// The kind of theme that fits the system, if the settings ask for one.
    fn kind(self, contrast: bool, scheme: bool) -> Option<&'static str> {
        match self.contrast && contrast {
            true if self.dark => Some("hcDark"),
            true => Some("hcLight"),
            false if !scheme => None,
            false if self.dark => Some("dark"),
            false => Some("light"),
        }
    }
}

/// Whether the system asks for high contrast, and a dark one if it knows.
#[cfg(all(windows, not(any(test, feature = "smoke"))))]
fn contrast() -> Option<Option<bool>> {
    use ::windows::Win32::{Graphics::Gdi, UI::WindowsAndMessaging as ui};
    #[repr(C)]
    struct Contrast {
        size: u32,
        flags: u32,
        scheme: *mut u16,
    }
    let size = size_of::<Contrast>() as u32;
    let mut state = Contrast {
        size,
        flags: 0,
        scheme: std::ptr::null_mut(),
    };
    let place = Some((&raw mut state).cast());
    let asked = unsafe {
        ui::SystemParametersInfoW(ui::SPI_GETHIGHCONTRAST, size, place, Default::default())
    };
    // The first flag tells that it is on.
    if asked.is_err() || state.flags & 1 == 0 {
        return None;
    }
    let brightness = |color: u32| {
        let [blue, green, red] = [16, 8, 0].map(|shift| (color >> shift) & 0xff);
        red * 299 + green * 587 + blue * 114
    };
    let [back, text] = [Gdi::COLOR_WINDOW, Gdi::COLOR_WINDOWTEXT]
        .map(|name| brightness(unsafe { Gdi::GetSysColor(name) }));
    Some(Some(back < text))
}

#[cfg(all(target_os = "macos", not(any(test, feature = "smoke"))))]
fn contrast() -> Option<Option<bool>> {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    // SAFETY: Both selectors take no arguments and return what they are read
    // as. The window calls this on the main thread.
    let asked: bool = unsafe {
        let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        msg_send![&workspace, accessibilityDisplayShouldIncreaseContrast]
    };
    asked.then_some(None)
}

#[cfg(not(any(windows, target_os = "macos", test, feature = "smoke")))]
fn contrast() -> Option<Option<bool>> {
    desktop::has_contrast().then_some(None)
}

/// What the desktops of Linux say about contrast. The answer comes a moment
/// after the window.
#[cfg(not(any(windows, target_os = "macos", test, feature = "smoke")))]
mod desktop {
    use super::*;
    use ashpd::desktop::settings::{Contrast, Settings};
    use futures_util::StreamExt as _;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    static CONTRAST: AtomicBool = AtomicBool::new(false);

    pub fn has_contrast() -> bool {
        CONTRAST.load(Relaxed)
    }

    /// Hear it now, and when somebody changes it.
    pub fn follow(w: &mut Window, cx: &mut Context<Workbench>) {
        cx.spawn_in(w, async move |this, cx| {
            let settings = Settings::new().await.ok()?;
            let changes = settings.receive_contrast_changed().await.ok()?;
            let mut changes = std::pin::pin!(changes);
            let mut contrast = Some(settings.contrast().await.ok()?);
            while let Some(now) = contrast {
                CONTRAST.store(now == Contrast::High, Relaxed);
                let tell = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
                    app.system_changed(System::read(w), cx);
                };
                this.update_here(cx, tell).ok()?;
                contrast = changes.next().await;
            }
            Some(())
        })
        .detach();
    }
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
    /// The list has only the themes of this extension.
    source: Option<String>,
    /// The list has only the usual themes, one light and one dark.
    usual: bool,
    system: System,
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
}

impl Workbench {
    pub(super) fn watch_appearance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.color_themes.system = System::read(w);
        cx.observe_window_appearance(w, |app, w, cx| app.system_changed(System::read(w), cx))
            .detach();
        // Windows doesn't tell a window about high contrast, but switching to
        // it takes the focus away for a moment.
        cx.observe_window_activation(w, |app, w, cx| {
            if w.is_window_active() {
                app.system_changed(System::read(w), cx);
                app.look_at_motion(cx);
            }
        })
        .detach();
        #[cfg(not(any(windows, target_os = "macos", test, feature = "smoke")))]
        desktop::follow(w, cx);
    }

    pub(super) fn system_changed(&mut self, system: System, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.color_themes.system, system) != system {
            self.refresh_color_themes(None, cx);
        }
    }

    /// The setting with the theme for now.
    pub(super) fn theme_setting(&self) -> &'static str {
        let contrast = self.settings.get(DETECT_CONTRAST, "") != false;
        let scheme = self.settings.get(DETECT, "") == true;
        self.color_themes
            .system
            .kind(contrast, scheme)
            .map_or(THEME, preferred)
    }

    fn theme_in(&self, key: &str) -> String {
        let value = self.settings.get(key, "").as_str();
        value
            .or(setting(key).map(|(_, default)| default))
            .unwrap_or_default()
            .to_owned()
    }

    /// The name in the settings, and the kind of theme that is shown.
    pub(super) fn chosen_theme(&self, cx: &App) -> [String; 2] {
        let id = self.theme_in(self.theme_setting());
        [id, cx.global::<theme::Active>().kind.clone()]
    }

    /// `selected` is a newer value that the extension host has seen.
    pub(super) fn refresh_color_themes(&mut self, selected: Option<&str>, cx: &mut Context<Self>) {
        let mut themes = theme::builtins();
        themes.extend_from_slice(&self.contributed_themes);
        let settings = |key| self.settings.whole(None, key, "");
        let colors = settings("workbench.colorCustomizations");
        let tokens = settings("editor.tokenColorCustomizations");
        for theme in &mut themes {
            theme.customize(&colors, &tokens);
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
        self.refresh_system_look(cx);
        self.refresh_links(cx);
        self.themes = themes;
        if !previews {
            self.retract(NOTICE);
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

    /// Open the list with the themes of one extension.
    pub(super) fn pick_theme_of(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            self.dismiss(w, cx);
        }
        self.color_themes.source = Some(id.to_owned());
        self.pick_theme(None, w, cx);
    }

    pub(super) fn theme_hint(&self) -> &'static str {
        match self.list_setting() {
            _ if self.color_themes.usual => "Pick a new default theme",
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

    /// The button next to the search field.
    pub(super) fn theme_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = match self.settings.get(DETECT, "") == true {
            true => "Detect system color mode enabled. Click to configure.",
            false => "Detect system color mode disabled. Click to configure.",
        };
        let glyph = view::icon(icons::drawn('\u{eac6}'), 16., theme::palette(cx).text);
        view::tool_button("theme-mode", title, cx)
            .child(glyph)
            .on_click(cx.listener(|app, _, w, cx| {
                app.dismiss(w, cx);
                app.show_settings(Some(DETECT), w, cx);
            }))
    }

    /// The rows in their order, and the texts next to them.
    pub(super) fn theme_rows(&self) -> Vec<(usize, String)> {
        let key = self.list_setting();
        let kind = PREFERRED.iter().find(|(_, name, _)| *name == key);
        let detail = |ix: usize| {
            let theme = &self.themes[ix];
            match theme.id.as_str() {
                DARK => "Default Dark".into(),
                LIGHT => "Default Light".into(),
                id if id == theme.label => String::new(),
                id => id.to_owned(),
            }
        };
        order(&self.themes, kind.map_or("light", |(kind, ..)| kind))
            .into_iter()
            .filter(|ix| {
                let id = self.themes[*ix].id.as_str();
                !self.color_themes.usual || [DARK, LIGHT].contains(&id)
            })
            .filter(|ix| {
                let source = &self.themes[*ix].source;
                let wanted = self.color_themes.source.as_ref();
                wanted.is_none_or(|id| id.eq_ignore_ascii_case(source))
            })
            .map(|ix| (ix, detail(ix)))
            .collect()
    }

    /// The row to start at.
    pub(super) fn current_theme(&self, cx: &App) -> Option<usize> {
        let id = match cx.global::<theme::Active>().kind.as_str() {
            _ if !self.color_themes.usual => self.theme_in(self.list_setting()),
            "light" | "hcLight" => LIGHT.to_owned(),
            _ => DARK.to_owned(),
        };
        let theme = named(&self.themes, &id)?;
        self.themes.iter().position(|other| other.id == theme.id)
    }

    /// Keep the order of the list while filtering it, name the groups, and
    /// offer more themes at the end.
    pub(super) fn finish_theme_rows(&self, picker: &Picker, query: &str, rows: &mut Vec<Choice>) {
        // Without an order by rank, scattered letters would find too much.
        if matches!(picker, Picker::Themes | Picker::IconThemes { .. }) {
            rows.retain(|row| close(row, query));
        }
        match picker {
            Picker::Themes => {
                let order: Vec<_> = self.theme_rows().into_iter().map(|(ix, _)| ix).collect();
                rows.sort_by_key(|row| order.iter().position(|ix| *ix == row.index));
                let mut last = "";
                for row in rows.iter_mut() {
                    let name = group(&self.themes[row.index].kind);
                    row.group = (name != last).then(|| name.into());
                    last = name;
                }
                let all = self.color_themes.source.is_none() && !self.color_themes.usual;
                if !self.disable_extensions && all {
                    rows.push(Choice {
                        index: self.themes.len(),
                        title: "Install Additional Color Themes...".into(),
                        score: usize::MAX,
                        ..Default::default()
                    });
                }
            }
            Picker::IconThemes { kind, .. } => {
                rows.sort_by_key(|row| row.index);
                if let Some(row) = rows.first_mut() {
                    row.group = Some(match kind {
                        file_icons::Kind::File => "file icon themes".into(),
                        file_icons::Kind::Product => "product icon themes".into(),
                    });
                }
            }
            _ => {}
        }
    }

    /// Show the theme of the selected row soon.
    pub(super) fn preview_theme_row(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.picker,
            Some(Picker::Themes | Picker::IconThemes { .. })
        ) {
            return;
        }
        self.color_themes.next = Some(cx.spawn(async move |this, cx| {
            let delay = Duration::from_millis(200);
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |app, cx| {
                let row = app.choices.get(app.selected).map(|row| row.index);
                if let Some(Picker::IconThemes { kind, items, .. }) = &app.picker {
                    let entry = row.and_then(|ix| items.get(ix));
                    app.icon_preview = entry.map(|entry| (*kind, entry.id.clone()));
                    app.refresh_file_icons(cx);
                    cx.notify();
                } else {
                    let theme = row.and_then(|ix| app.themes.get(ix));
                    app.color_themes.preview = theme.map(|theme| theme.id.clone());
                    app.refresh_color_themes(None, cx);
                }
            });
        }));
    }

    /// Back to the theme of the settings.
    pub(super) fn end_theme_preview(&mut self, cx: &mut Context<Self>) {
        let system = self.color_themes.system;
        self.color_themes = State {
            system,
            ..Default::default()
        };
        self.refresh_color_themes(None, cx);
        if self.icon_preview.take().is_some() {
            self.refresh_file_icons(cx);
        }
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
            self.save_theme(key, json!(id), cx);
            // From now on, light and dark mean these two.
            if self.color_themes.usual {
                self.save_theme(preferred("light"), json!(LIGHT), cx);
                self.save_theme(preferred("dark"), json!(DARK), cx);
            }
        } else if row.is_some() {
            self.search_themes(query, w, cx);
        }
        self.end_theme_preview(cx);
    }

    /// Write the setting where it is set now. The usual value needs no entry
    /// in the settings of the user.
    pub(super) fn save_theme(&mut self, key: &'static str, id: Value, cx: &mut Context<Self>) {
        let workspace = self.settings.workspace.get(key).is_some();
        let own = self.settings.mine(key);
        // Below these two files, another value would count again.
        let explicit = workspace || self.settings.has_there(key);
        let usual = setting(key).map(|(_, default)| json!(default));
        let usual = usual.or_else(|| file_icons::usual(key).map(Value::from));
        let value = Some(id).filter(|id| explicit || usual.as_ref() != Some(id));
        if !workspace && own == value.as_ref() {
            return;
        }
        if let Err(e) = self.write_setting(workspace, &[key], value, cx) {
            self.message("error", format!("Could not update preferences. {e:#}"), cx);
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

    /// Whoever decides about the theme now, the command can't.
    fn decides(&self) -> Option<&'static str> {
        if self.settings.get(DETECT, "") == true {
            Some(DETECT)
        } else {
            (self.theme_setting() != THEME).then_some(DETECT_CONTRAST)
        }
    }

    fn toggle_theme(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(setting) = self.decides() {
            let text = format!(
                "Cannot toggle between light and dark themes when `{setting}` is enabled in settings."
            );
            let prompt = w.ask(
                PromptLevel::Info,
                &text,
                None,
                &["Open Settings", "Cancel"],
                cx,
            );
            cx.spawn_in(w, async move |this, cx| {
                if matches!(prompt.await, Ok(0)) {
                    let _ =
                        this.update_here(cx, |app, w, cx| app.show_settings(Some(setting), w, cx));
                }
            })
            .detach();
            return;
        }
        let key = preferred(opposite(&cx.global::<theme::Active>().kind));
        let wanted = self.theme_in(key);
        match named(&self.themes, &wanted).map(|theme| theme.id.clone()) {
            Some(id) => {
                self.save_theme(THEME, json!(id), cx);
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
            TRY_NEW => {
                if self.picker.is_some() {
                    self.dismiss(w, cx);
                }
                self.color_themes.usual = true;
                self.pick_theme(None, w, cx);
            }
            BROWSE => self.search_themes("", w, cx),
            GENERATE => {
                let active = cx.global::<theme::Active>();
                let Some(theme) = self.themes.iter().find(|theme| theme.id == active.id) else {
                    return;
                };
                self.send(json!({
                    "type": "generateColorTheme", "kind": theme.kind, "colors": theme.colors,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(id: &str, label: &str, kind: &str) -> ColorTheme {
        ColorTheme {
            id: id.into(),
            label: label.into(),
            kind: kind.into(),
            source: "x.y".into(),
            colors: Default::default(),
            tokens: Default::default(),
            replaced: Default::default(),
        }
    }

    #[test]
    fn a_filter_leaves_out_scattered_letters() {
        let row = |title: &str, detail: &str| Choice {
            title: title.into(),
            detail: detail.into(),
            ..Default::default()
        };
        assert!(close(&row("Seti (Visual Studio Code)", "vs-seti"), "seti"));
        assert!(!close(&row("Inspector Icons", "smoke"), "seti"));
        assert!(close(&row("Dark High Contrast", ""), "dhc"));
        assert!(close(&row("Light+", "Default Light+"), "default"));
        assert!(close(&row("Light+", ""), ""));
    }

    #[test]
    fn themes_are_in_groups_with_the_default_first() {
        let mut themes = theme::builtins();
        themes.push(theme("c", "Apple", "dark"));
        themes.push(ColorTheme {
            source: DRAFT.into(),
            ..theme("theme file", "my.json", "dark")
        });
        let ids = |first| -> Vec<_> {
            let rows = order(&themes, first).into_iter();
            rows.map(|ix| themes[ix].label.as_str()).collect()
        };
        let light = [
            LIGHT,
            "Light (Visual Studio)",
            "Light Modern",
            "Light+",
            "Quiet Light",
            "Solarized Light",
        ];
        let dark = [
            DARK,
            "Abyss",
            "Apple",
            "Dark (Visual Studio)",
            "Dark Modern",
            "Dark+",
            "Kimbie Dark",
            "Monokai",
            "Monokai Dimmed",
            "Red",
            "Solarized Dark",
            "Tomorrow Night Blue",
        ];
        let contrast = ["Dark High Contrast", "Light High Contrast"];
        assert_eq!(ids("light"), [&light[..], &dark, &contrast].concat());
        assert_eq!(ids("dark"), [&dark[..], &light, &contrast].concat());
        assert_eq!(ids("hcDark"), [&contrast[..], &light, &dark].concat());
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

    #[test]
    fn a_theme_is_found_by_its_id_before_its_name() {
        let mut themes = vec![theme("One", "Two", "dark"), theme("Two", "x", "dark")];
        assert_eq!(named(&themes, "Two").unwrap().id, "Two");
        assert_eq!(named(&themes, "x").unwrap().id, "Two");
        assert!(named(&themes, "Three").is_none());
        // The name in settings from before a theme was renamed.
        themes.extend(theme::builtins());
        assert_eq!(
            named(&themes, "Default Light Modern").unwrap().id,
            "Light Modern"
        );
    }

    #[test]
    fn the_system_decides_only_if_the_settings_say_so() {
        let kinds = |dark, contrast| {
            let system = System { dark, contrast };
            [(false, false), (true, false), (false, true), (true, true)]
                .map(|(contrast, scheme)| system.kind(contrast, scheme))
        };
        let dark = Some("dark");
        assert_eq!(kinds(true, false), [None, None, dark, dark]);
        assert_eq!(kinds(false, false)[3], Some("light"));
        let both = Some("hcDark");
        assert_eq!(kinds(true, true), [None, both, dark, both]);
        assert_eq!(kinds(false, true)[1], Some("hcLight"));
    }

    #[test]
    fn every_kind_has_a_setting_with_a_theme() {
        for (kind, key, default) in PREFERRED {
            assert_eq!(opposite(opposite(kind)), kind);
            assert_eq!(preferred(kind), key);
            assert_eq!(setting(key), Some((key, default)));
            assert_eq!(theme::find(default).unwrap().kind, kind);
        }
        assert_eq!(setting(THEME), Some((THEME, DARK)));
        assert_eq!(setting("workbench.iconTheme"), None);
    }
}
