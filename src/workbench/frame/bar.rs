//! The title bar of the system and the one that the app draws: which of them
//! a window has, and when the drawn one is there.
use super::*;
use std::sync::OnceLock;

pub(in crate::workbench) const STYLE: &str = "window.titleBarStyle";
pub(in crate::workbench) const VISIBILITY: &str = "window.customTitleBarVisibility";
pub(in crate::workbench) const CONTROLS: &str = "window.controlsStyle";
pub(in crate::workbench) const MENUS: &str = "window.menuStyle";
pub(in crate::workbench) const SHOW: &str = "showCustomTitleBar";
pub(in crate::workbench) const HIDE: &str = "hideCustomTitleBar";
pub(in crate::workbench) const HIDE_FULL: &str = "hideCustomTitleBarInFullScreen";
pub(in crate::workbench) const TOGGLE: &str = "toggle.toggleCustomTitleBar";
/// The two in the menu of the title bar.
pub(in crate::workbench) const MENU_HIDE: &str = "toggle.window.customTitleBarVisibility";
pub(in crate::workbench) const MENU_HIDE_FULL: &str =
    "toggle.window.customTitleBarVisibility.windowed";

pub(in crate::workbench) const HEIGHT: f32 = 35.;
/// What a small title bar on macOS keeps, for the buttons of the window.
const LEAST: f32 = 28.;

/// How high the drawn title bar of a window is.
pub(in crate::workbench) fn height(w: &Window) -> f32 {
    match cfg!(target_os = "macos") {
        true => HEIGHT.max(LEAST / crate::webview::zoom(w) as f32),
        false => HEIGHT,
    }
}

/// Where macOS shows the buttons of a window with this zoom. They don't grow.
#[cfg(any(target_os = "macos", test))]
pub(in crate::workbench) fn lights(zoom: f32) -> gpui::Point<gpui::Pixels> {
    const BUTTON: f32 = 13.;
    let bar = (HEIGHT * zoom).max(LEAST);
    gpui::point(gpui::px(14.), gpui::px(((bar - BUTTON) / 2.).round()))
}

/// All windows of the app keep what the setting said when it started.
static NATIVE: OnceLock<bool> = OnceLock::new();

pub(in crate::workbench) fn native(cx: &App) -> bool {
    *NATIVE.get_or_init(|| tabs::on(cx) || windows::preferences(cx)[STYLE] == "native")
}

/// What a new window asks of the system.
pub(in crate::workbench) fn titlebar(cx: &App) -> gpui::TitlebarOptions {
    gpui::TitlebarOptions {
        title: Some(APP.into()),
        appears_transparent: !native(cx),
        // The system knows where they go in its own bar.
        traffic_light_position: (!native(cx)).then(|| gpui::point(gpui::px(14.), gpui::px(11.))),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) enum Visibility {
    #[default]
    Auto,
    /// Not in full screen.
    Windowed,
    /// Not while the system draws one.
    Never,
}

impl Visibility {
    pub(super) fn read(settings: &Settings) -> Self {
        match settings.user[VISIBILITY].as_str() {
            Some("windowed") => Self::Windowed,
            Some("never") => Self::Never,
            _ => Self::Auto,
        }
    }
}

/// Who draws the buttons that close, minimize and enlarge a window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) enum Controls {
    /// They look like those of the system and offer its layouts.
    #[default]
    Native,
    Custom,
    Hidden,
}

impl Controls {
    pub(super) fn read(settings: &Settings) -> Self {
        match settings.user[CONTROLS].as_str() {
            Some("custom") => Self::Custom,
            Some("hidden") => Self::Hidden,
            _ => Self::Native,
        }
    }
}

/// What decides about the drawn title bar.
#[derive(Clone, Copy, Debug)]
pub(in crate::workbench) struct Bar {
    pub visibility: Visibility,
    pub native: bool,
    pub full_screen: bool,
    /// Whether it has more than the menus and the title.
    pub filled: bool,
    /// Whether the menus are in it.
    pub menus: bool,
    /// Whether Alt has selected them.
    pub called: bool,
}

impl Bar {
    /// Whether the user wants none here.
    pub fn is_hidden(self) -> bool {
        match self.visibility {
            Visibility::Never => self.native,
            Visibility::Windowed => self.full_screen,
            Visibility::Auto => false,
        }
    }

    pub fn is_shown(self) -> bool {
        // Alt brings the menus back, wherever they are.
        if self.is_hidden() {
            return self.menus && self.called;
        }
        self.filled || self.menus || !(self.native || self.full_screen)
    }
}

/// The value that a command writes, if it has anything to do.
fn next(id: &str, now: Visibility, full_screen: bool) -> Option<&'static str> {
    Some(match id {
        SHOW => "auto",
        HIDE | MENU_HIDE => "never",
        HIDE_FULL | MENU_HIDE_FULL => "windowed",
        TOGGLE => match now {
            Visibility::Never => "auto",
            Visibility::Windowed if full_screen => "auto",
            _ => "never",
        },
        _ => return None,
    })
}

/// The switches in the menu of the title bar, with their settings and names.
const PARTS: [(&str, &str, &str); 6] = [
    (
        "toggle.window.commandCenter",
        "window.commandCenter",
        "Command Center",
    ),
    (
        "toggle.workbench.navigationControl.enabled",
        "workbench.navigationControl.enabled",
        "Navigation Controls",
    ),
    (SHARE, SHARES, "Share"),
    (
        "toggle.workbench.layoutControl.enabled",
        "workbench.layoutControl.enabled",
        "Layout Controls",
    ),
    (
        BELL,
        "workbench.notifications.showInTitleBar",
        "Notifications",
    ),
    (
        "toggle.workbench.browser.showInTitleBar",
        "workbench.browser.showInTitleBar",
        "Integrated Browser",
    ),
];
const BELL: &str = "toggle.workbench.notifications.showInTitleBar";
const SHARE: &str = "toggle.workbench.experimental.share.enabled";
const SHARES: &str = "workbench.experimental.share.enabled";

fn part(id: &str) -> Option<&'static str> {
    let part = PARTS.iter().find(|(command, ..)| *command == id)?;
    Some(part.1)
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    next(id, Visibility::Auto, false).is_some() || part(id).is_some()
}

/// Whether the app draws the menus of a right click.
pub(super) fn draws_menus(setting: &Value, native: bool, mac: bool) -> bool {
    match setting.as_str() {
        Some("custom") => true,
        Some("inherit") => !native,
        // With the title bar of the app, its menus look like it as well.
        Some("native") => !mac && !native,
        _ => !mac && !native,
    }
}

impl Workbench {
    pub(super) fn bar_command(
        &mut self,
        id: &str,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if let Some(key) = part(id) {
            let on = match self.settings.get(key, "") {
                Value::Bool(on) => *on,
                _ => key != SHARES,
            };
            return self.write_preference(false, key, json!(!on), cx);
        }
        match next(id, self.frame.visibility, screen::full(w)) {
            Some(value) => self.write_preference(false, VISIBILITY, json!(value), cx),
            None => Ok(()),
        }
    }

    /// Whether an extension can share something of this window.
    fn can_share(&self) -> bool {
        let menus = self.contributions.menus();
        menus.is_some_and(|menus| menus.shares) && !self.workspace.project.is_empty()
    }

    /// Whether the button for that is beside the command center.
    pub(in crate::workbench) fn shows_share(&self) -> bool {
        self.can_share() && self.settings.get(SHARES, "") == true
    }

    /// Whether the drawn title bar is there, and how much room it takes. Call
    /// this once for each frame, before anything asks for the room. `actions`
    /// tells whether the buttons of the editor are in it.
    pub(in crate::workbench) fn sync_title_bar(&mut self, actions: bool, w: &Window) -> bool {
        use arrangement::ActivityBar;
        use view::menu_bar::Mode;
        let place = self.activity_bar();
        let compact = self.menu_bar.mode == Mode::Compact;
        let bar = Bar {
            visibility: self.frame.visibility,
            native: self.frame.native,
            full_screen: screen::full(w),
            filled: self.frame.command_center
                || self.frame.layout
                || matches!(place, ActivityBar::Top | ActivityBar::Bottom)
                || (place == ActivityBar::Hidden && compact)
                || actions,
            menus: self
                .menu_bar
                .is_in_title(screen::full(w), place != ActivityBar::Side),
            called: self.menu_bar.active(),
        };
        // All menus go into one button beside the views. Full screen has
        // always been without them.
        self.menu_bar.aside = bar.is_hidden() && !bar.full_screen && place == ActivityBar::Side;
        let shown = bar.is_shown() && !(self.menu_bar.aside && bar.is_hidden());
        self.frame.full_screen = bar.full_screen;
        self.frame.top = if shown { height(w) } else { 0. };
        shown
    }

    /// The title bar of the system comes and goes with a new start alone, and
    /// so do windows as tabs.
    pub(in crate::workbench) fn tell_title_style(&mut self, cx: &mut Context<Self>) {
        const LATER: &str = "Quit Code GPUI and start it again to change the title bar.";
        const TABS: &str = "Quit Code GPUI and start it again to change the tabs of windows.";
        let as_tabs = cfg!(target_os = "macos") && self.settings.user[tabs::SETTING] == true;
        let wanted = (as_tabs || self.settings.user[STYLE] == "native", as_tabs);
        let before = self.frame.wanted.replace(wanted);
        if before.is_none_or(|before| before == wanted) {
            return;
        }
        self.retract(LATER);
        self.retract(TABS);
        if as_tabs != tabs::on(cx) {
            self.message("info", TABS, cx);
        } else if wanted.0 != self.frame.native {
            self.message("info", LATER, cx);
        }
    }

    /// What a right click on the title bar offers. Windows shows the menu of
    /// the window instead while the title bar belongs to the app.
    pub(in crate::workbench) fn title_bar_menu(&self, w: &mut Window, cx: &mut Context<Self>) {
        // Notifications have a button up there only next to them.
        let position = self.settings.get("workbench.notifications.position", "");
        let parts = PARTS.iter();
        let shares = self.can_share() && self.frame.command_center;
        let parts = parts.filter(|(id, ..)| match *id {
            BELL => position == "top-right",
            SHARE => shares,
            _ => true,
        });
        let mut menu = parts.fold(NativeMenu::new(), |menu, (id, key, name)| {
            let on = self.settings.get(key, "") == true;
            menu.menu_with_check(*name, on, Box::new(Cmd(id)))
        });
        if self.frame.native || screen::full(w) {
            menu = menu.separator();
        }
        if self.frame.native {
            menu = menu.menu("Hide Custom Title Bar", Box::new(Cmd(MENU_HIDE)));
        }
        if screen::full(w) {
            let title = "Hide Custom Title Bar In Full Screen";
            menu = menu.menu(title, Box::new(Cmd(MENU_HIDE_FULL)));
        }
        self.open_menu("title-bar", menu, w, cx);
    }

    /// Whether a command has nothing to do now. The palette leaves it out.
    pub(in crate::workbench) fn hides_bar_command(&self, id: &str) -> bool {
        match id {
            SHOW => self.frame.top > 0.,
            HIDE => self.frame.top == 0.,
            HIDE_FULL => self.frame.top == 0. || !self.frame.full_screen,
            // They are in menus, as in VS Code.
            _ => handles(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_of_a_window_stay_in_the_middle_of_its_title_bar() {
        let down = |zoom| f32::from(lights(zoom).y);
        assert_eq!((down(1.), down(1.44), down(2.)), (11., 19., 29.));
        // The bar is never lower than they are.
        assert_eq!((down(0.83), down(0.3)), (8., 8.));
    }

    #[test]
    fn the_drawn_title_bar_goes_away_only_where_something_else_does_its_work() {
        let bar = Bar {
            visibility: Visibility::Auto,
            native: false,
            full_screen: false,
            filled: true,
            menus: true,
            called: false,
        };
        assert!(bar.is_shown());
        let empty = Bar {
            filled: false,
            menus: false,
            ..bar
        };
        // Somebody has to be able to move and close the window.
        assert!(empty.is_shown());
        assert!(
            !Bar {
                native: true,
                ..empty
            }
            .is_shown()
        );
        assert!(
            !Bar {
                full_screen: true,
                ..empty
            }
            .is_shown()
        );
        let never = Bar {
            visibility: Visibility::Never,
            ..bar
        };
        assert!(
            never.is_shown()
                && !Bar {
                    native: true,
                    ..never
                }
                .is_shown()
        );
        assert!(
            Bar {
                native: true,
                called: true,
                ..never
            }
            .is_shown()
        );
        let windowed = Bar {
            visibility: Visibility::Windowed,
            ..bar
        };
        assert!(
            windowed.is_shown()
                && !Bar {
                    full_screen: true,
                    ..windowed
                }
                .is_shown()
        );
    }

    #[test]
    fn the_toggle_goes_back_to_auto_from_wherever_the_bar_is_hidden() {
        for (now, full_screen, wanted) in [
            (Visibility::Auto, false, "never"),
            (Visibility::Auto, true, "never"),
            (Visibility::Never, false, "auto"),
            (Visibility::Windowed, false, "never"),
            (Visibility::Windowed, true, "auto"),
        ] {
            assert_eq!(next(TOGGLE, now, full_screen), Some(wanted));
        }
        assert!(
            [SHOW, HIDE, HIDE_FULL, TOGGLE, MENU_HIDE, MENU_HIDE_FULL]
                .iter()
                .all(|id| handles(id))
        );
        assert!(!handles(STYLE));
    }

    #[test]
    fn menus_look_like_the_title_bar_unless_somebody_says_otherwise() {
        for (setting, native, mac, drawn) in [
            ("inherit", false, false, true),
            ("inherit", true, false, false),
            ("inherit", false, true, true),
            ("inherit", true, true, false),
            ("custom", true, false, true),
            ("custom", true, true, true),
            // Windows has no choice with the title bar of the app.
            ("native", false, false, true),
            ("native", true, false, false),
            ("native", false, true, false),
        ] {
            assert_eq!(
                draws_menus(&json!(setting), native, mac),
                drawn,
                "{setting} {native} {mac}"
            );
        }
        assert!(draws_menus(&Value::Null, false, false));
        assert!(!draws_menus(&Value::Null, false, true));
    }
}
