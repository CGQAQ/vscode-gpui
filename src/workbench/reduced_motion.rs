//! Fewer animations, if the user or the system asks for it.
use super::*;
use gpui::App;

const SETTING: &str = "workbench.reduceMotion";

#[cfg(all(windows, not(any(test, feature = "smoke"))))]
fn system() -> bool {
    use ::windows::{Win32::UI::WindowsAndMessaging as ui, core::BOOL};
    let mut animates = BOOL(1);
    let place = Some((&raw mut animates).cast());
    let asked = unsafe {
        ui::SystemParametersInfoW(ui::SPI_GETCLIENTAREAANIMATION, 0, place, Default::default())
    };
    asked.is_ok() && !animates.as_bool()
}

/// Checks must not depend on the settings of the computer.
#[cfg(not(all(windows, not(any(test, feature = "smoke")))))]
fn system() -> bool {
    false
}

fn reduces(setting: Option<&str>, system: impl Fn() -> bool) -> bool {
    match setting {
        Some("on") => true,
        Some("off") => false,
        _ => system(),
    }
}

impl Workbench {
    pub(super) fn refresh_motion(&self, cx: &mut App) {
        let setting = self.settings.get(SETTING, "");
        cx.set_reduce_motion(reduces(setting.as_str(), system));
        theme::set_page_option("motion", setting.clone(), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_decides_unless_the_user_does() {
        for (setting, results) in [
            (Some("on"), [true, true]),
            (Some("off"), [false, false]),
            (Some("auto"), [false, true]),
            (None, [false, true]),
        ] {
            assert_eq!(
                [false, true].map(|system| reduces(setting, || system)),
                results
            );
        }
    }
}
