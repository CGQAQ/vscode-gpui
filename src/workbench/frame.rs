//! The window around the workbench: its title, zoom, full screen and the
//! parts of the title bar.
pub(super) mod bar;
pub(super) mod border;
#[cfg(target_os = "macos")]
pub(super) mod cocoa;
pub(super) mod mark;
pub(super) mod on_top;
mod scale;
pub(super) mod screen;
pub(super) mod tabs;
pub(super) mod title;
pub(super) mod title_path;
pub(super) use title::fill;

use super::settings::Settings;
use super::*;
use border::{Border, Edge};
use gpui::App;

pub(super) const APP: &str = "Code GPUI";
pub(super) const ABOUT: &str = "workbench.action.showAboutDialog";
pub(crate) const FULL_SCREEN: &str = "workbench.action.toggleFullScreen";
pub(super) const MENU_BAR: &str = "workbench.action.toggleMenuBar";
pub(crate) const ZOOM_IN: &str = "workbench.action.zoomIn";
pub(crate) const ZOOM_OUT: &str = "workbench.action.zoomOut";
pub(super) const ZOOM_RESET: &str = "workbench.action.zoomReset";

const ZOOM: &str = "window.zoomLevel";

/// Whether a press of a side button of the mouse was a swipe over a trackpad.
pub(super) fn swiped() -> bool {
    #[cfg(target_os = "macos")]
    return cocoa::is_swipe();
    #[cfg(not(target_os = "macos"))]
    return false;
}

const LEVELS: std::ops::RangeInclusive<f64> = -8.0..=8.0;

/// How much larger a level draws everything.
pub(super) fn factor(level: f64) -> f64 {
    1.2_f64.powf(level)
}

fn valid(level: f64) -> f64 {
    if level.is_finite() {
        level.clamp(*LEVELS.start(), *LEVELS.end())
    } else {
        0.
    }
}

/// Gives one window the wanted scale.
#[derive(Default)]
pub(super) struct Fit {
    /// The scale that a pending change will give the window.
    pending: Option<f32>,
    /// The zoom that the buttons of the window were last placed for.
    #[cfg(target_os = "macos")]
    lights: Option<f32>,
}

impl Fit {
    /// Call this while drawing. It acts after a change of the level or of the
    /// display, which sets a scale of its own.
    pub(super) fn sync<V: 'static>(
        &mut self,
        level: f64,
        w: &Window,
        cx: &mut Context<V>,
        own: fn(&mut V) -> &mut Self,
    ) {
        let Some(wanted) = scale::wanted(w, factor(level) as f32) else {
            return;
        };
        if (w.scale_factor() - wanted).abs() < 0.001 {
            self.pending = None;
            #[cfg(target_os = "macos")]
            self.place_lights(w, cx);
            return;
        }
        if self.pending == Some(wanted) {
            return;
        }
        self.pending = Some(wanted);
        let Some(change) = scale::change(w, wanted) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            change();
            let _ = this.update(cx, |view, cx| {
                own(view).pending = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// The buttons of the window keep their size, and stay in the middle of a
    /// title bar that grows.
    #[cfg(target_os = "macos")]
    fn place_lights(&mut self, w: &Window, cx: &App) {
        let zoom = crate::webview::zoom(w) as f32;
        let before = self.lights.replace(zoom);
        if before.unwrap_or(1.) != zoom && !bar::native(cx) {
            w.set_traffic_light_position(bar::lights(zoom));
        }
    }
}

pub(super) struct Frame {
    /// The level in the settings, and the one this window has instead.
    setting: f64,
    own: Option<f64>,
    title: String,
    /// Whether the list of windows knows about unsaved text here.
    edited: bool,
    fit: Fit,
    pub(super) border: Border,
    pub(super) edge: Edge,
    pub(super) ways: screen::Ways,
    /// Whether two clicks on the icon close the window.
    pub(super) icon_closes: bool,
    pub(super) navigation: bool,
    pub(super) command_center: bool,
    pub(super) layout: bool,
    pub(super) visibility: bar::Visibility,
    pub(super) controls: bar::Controls,
    /// Whether the system draws a title bar, and whether the settings want it
    /// and windows as tabs.
    pub(super) native: bool,
    wanted: Option<(bool, bool)>,
    /// Whether the app draws the menus of a right click.
    pub(super) menus: bool,
    /// The height of the drawn title bar.
    pub(super) top: f32,
    full_screen: bool,
    /// The names for the title that extensions have added.
    pub(super) variables: BTreeMap<String, String>,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            setting: 0.,
            own: None,
            title: String::new(),
            edited: false,
            fit: Fit::default(),
            border: Border::default(),
            edge: Edge::default(),
            ways: Default::default(),
            icon_closes: false,
            navigation: true,
            command_center: true,
            layout: true,
            visibility: Default::default(),
            controls: Default::default(),
            native: false,
            wanted: None,
            menus: false,
            top: bar::HEIGHT,
            full_screen: false,
            variables: BTreeMap::new(),
        }
    }
}

impl Frame {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            native: bar::native(cx),
            ..Default::default()
        }
    }

    pub(super) fn read(&mut self, settings: &Settings) {
        let on = |key: &str| settings.get(key, "") != false;
        self.navigation = on("workbench.navigationControl.enabled");
        self.command_center = on("window.commandCenter");
        self.layout = on("workbench.layoutControl.enabled");
        self.visibility = bar::Visibility::read(settings);
        self.controls = bar::Controls::read(settings);
        let style = &settings.user[bar::MENUS];
        self.menus = bar::draws_menus(style, self.native, cfg!(target_os = "macos"));
        self.border = Border::read(settings);
        self.ways = screen::Ways::read(settings);
        self.icon_closes = settings.user["window.doubleClickIconToClose"] == true;
        let level = valid(settings.get(ZOOM, "").as_f64().unwrap_or(0.));
        if self.setting != level {
            self.setting = level;
            self.own = None;
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn title(&self) -> &str {
        &self.title
    }

    pub(super) fn zoom(&self) -> f64 {
        self.own.unwrap_or(self.setting)
    }

    /// The level to save with the window, if it is not the usual one.
    pub(super) fn own_zoom(&self) -> Option<f64> {
        self.own.filter(|&own| own != self.setting)
    }

    pub(super) fn restore_zoom(&mut self, level: Option<f64>) {
        self.own = level.map(valid);
    }
}

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        ABOUT | FULL_SCREEN | MENU_BAR | ZOOM_IN | ZOOM_OUT | ZOOM_RESET
    ) || on_top::handles(id)
        || tabs::handles(id)
        || bar::handles(id)
}

impl Workbench {
    pub(super) fn frame_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let result = match id {
            FULL_SCREEN => {
                screen::toggle(self.frame.ways.own_space, w);
                Ok(())
            }
            ABOUT => {
                self.show_about(w, cx);
                Ok(())
            }
            MENU_BAR => self.toggle_menu_bar(cx),
            id if on_top::handles(id) => {
                let app = cx.weak_entity();
                on_top::command(id, w, cx, move |w, cx| {
                    let _ = app.update(cx, |app, cx| {
                        app.sync_window(w, cx);
                        cx.notify();
                    });
                })
            }
            id if tabs::handles(id) => tabs::command(id, w, self.disable_extensions, cx),
            id if bar::handles(id) => self.bar_command(id, w, cx),
            _ => self.change_zoom(id, cx),
        };
        if let Err(error) = result {
            self.message("error", format!("{error:#}"), cx);
        }
        cx.notify();
    }

    fn toggle_menu_bar(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        use view::menu_bar::{Mode, VISIBILITY};
        let next = match self.menu_bar.mode {
            Mode::Classic | Mode::Visible => "compact",
            _ => "classic",
        };
        self.write_preference(false, VISIBILITY, json!(next), cx)
    }

    fn change_zoom(&mut self, id: &str, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let alone = self.settings.get("window.zoomPerWindow", "") != false;
        let level = match id {
            ZOOM_IN => (self.frame.zoom() + 1.).round(),
            ZOOM_OUT => (self.frame.zoom() - 1.).round(),
            _ if alone => self.frame.setting,
            _ => 0.,
        };
        if !LEVELS.contains(&level) {
            return Ok(());
        }
        if !alone {
            self.write_preference(false, ZOOM, json!(level), cx)?;
        }
        self.frame.own = alone.then_some(level);
        Ok(())
    }

    pub(super) fn sync_zoom(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let level = self.frame.zoom();
        self.frame.fit.sync(level, w, cx, |app| &mut app.frame.fit);
    }

    pub(super) fn sync_title(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.frame.edge.sync(self.frame.border, w, cx);
        let title = self.seen_from(groups::MAIN, |app| app.window_title(app.active, w, cx));
        if self.frame.title != title {
            w.set_window_title(&title);
            self.frame.title = title;
        }
        let edited = self.tabs.iter().any(Tab::dirty);
        if self.frame.edited != edited {
            self.frame.edited = edited;
            cx.defer_here(w, |app, w, cx| app.sync_window(w, cx));
        }
    }

    fn show_about(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let details = format!(
            "Version: {}\nOS: {} {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
        );
        let answer = w.ask(
            gpui::PromptLevel::Info,
            APP,
            Some(&details),
            &["OK", "Copy"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(1) {
                let _ = this.update(cx, |app, cx| {
                    app.copy_text(format!("{APP}\n{details}"), cx);
                });
            }
        })
        .detach();
    }

    /// The zoom in the status bar, when it is not the usual one.
    pub(super) fn zoom_label(&self) -> Option<String> {
        let level = self.frame.own_zoom()?;
        Some(format!("{}%", (factor(level) * 100.).round()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_keeps_its_own_zoom_until_the_setting_changes() {
        let mut settings = Settings::default();
        let mut frame = Frame::default();
        let mut read = |frame: &mut Frame, level: Value| {
            settings.user[ZOOM] = level;
            frame.read(&settings);
        };
        read(&mut frame, json!(1));
        assert_eq!((frame.zoom(), frame.own_zoom()), (1., None));
        frame.restore_zoom(Some(3.));
        read(&mut frame, json!(1));
        assert_eq!((frame.zoom(), frame.own_zoom()), (3., Some(3.)));
        read(&mut frame, json!(50));
        assert_eq!((frame.zoom(), frame.own_zoom()), (8., None));
        read(&mut frame, json!("large"));
        assert_eq!(frame.zoom(), 0.);
        assert_eq!((factor(1.) * 100.).round(), 120.);
        assert_eq!((factor(-1.) * 100.).round(), 83.);
    }
}
