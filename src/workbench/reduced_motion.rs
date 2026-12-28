//! Fewer animations, if the user or the system asks for it. The library for
//! the controls knows how to ask each system.
use super::*;
use gpui::App;
use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};

const SETTING: &str = "workbench.reduceMotion";
/// Checks must not depend on the settings of the computer.
const SYSTEM: ReduceMotionPreference = match cfg!(any(test, feature = "smoke")) {
    true => ReduceMotionPreference::Allow,
    false => ReduceMotionPreference::System,
};

fn preference(setting: Option<&str>) -> ReduceMotionPreference {
    match setting {
        Some("on") => ReduceMotionPreference::Reduce,
        Some("off") => ReduceMotionPreference::Allow,
        _ => SYSTEM,
    }
}

impl Workbench {
    pub(super) fn refresh_motion(&self, cx: &mut App) {
        let setting = self.settings.get(SETTING, "");
        let pages = cx.try_global::<crate::webview::WebTheme>();
        // Some desktops say nothing. Then the setting of before would stay.
        if pages.is_some_and(|page| page.0["motion"] == "on") && setting != "on" {
            set_reduce_motion_preference(ReduceMotionPreference::Allow, cx);
        }
        self.look_at_motion(cx);
        theme::set_page_option("motion", setting.clone(), cx);
    }

    /// Windows and macOS don't tell when it changes, but then another window
    /// was in front.
    pub(super) fn look_at_motion(&self, cx: &mut App) {
        let setting = self.settings.get(SETTING, "");
        set_reduce_motion_preference(preference(setting.as_str()), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_decides_unless_the_user_does() {
        for (setting, wanted) in [
            (Some("on"), ReduceMotionPreference::Reduce),
            (Some("off"), ReduceMotionPreference::Allow),
            (Some("auto"), SYSTEM),
            (None, SYSTEM),
        ] {
            assert_eq!(preference(setting), wanted);
        }
    }
}
