//! Whether the editor should serve a screen reader.
use super::*;
use std::time::Instant;

pub(in crate::workbench) const SETTING: &str = "editor.accessibilitySupport";
pub(in crate::workbench) const TOGGLE: &str = "editor.action.toggleScreenReaderAccessibilityMode";

/// The system is asked again after this time.
const REST: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Reader {
    running: bool,
    asked: Option<Instant>,
}

/// Other programs read windows as well, such as tools that arrange them. Only
/// a screen reader leaves one of these signs.
#[cfg(all(windows, not(any(test, feature = "smoke"))))]
fn system(_: &Window) -> bool {
    use ::windows::{
        Win32::{System::Registry as reg, UI::WindowsAndMessaging as ui},
        core::{BOOL, w},
    };
    let mut runs = BOOL(0);
    let place = Some((&raw mut runs).cast());
    let asked =
        unsafe { ui::SystemParametersInfoW(ui::SPI_GETSCREENREADER, 0, place, Default::default()) };
    if asked.is_ok() && runs.as_bool() {
        return true;
    }
    // Narrator doesn't tell in that way.
    let (mut state, mut size) = (0_u32, 4_u32);
    let found = unsafe {
        reg::RegGetValueW(
            reg::HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Narrator\NoRoam"),
            w!("RunningState"),
            reg::RRF_RT_REG_DWORD,
            None,
            Some((&raw mut state).cast()),
            Some(&raw mut size),
        )
    };
    found.is_ok() && state != 0
}

#[cfg(all(not(windows), not(any(test, feature = "smoke"))))]
fn system(w: &Window) -> bool {
    w.is_a11y_active()
}

/// Checks must not depend on the programs of the computer.
#[cfg(any(test, feature = "smoke"))]
fn system(_: &Window) -> bool {
    false
}

fn optimized(setting: Option<&str>, running: bool) -> bool {
    match setting {
        Some("on") => true,
        Some("off") => false,
        _ => running,
    }
}

impl Workbench {
    /// Notice a screen reader that has started or ended.
    pub(in crate::workbench) fn sync_reader(&mut self, w: &Window) {
        let reader = &mut self.signals.reader;
        if reader.asked.is_none_or(|asked| asked.elapsed() > REST) {
            reader.running = system(w);
            reader.asked = Some(Instant::now());
        }
    }

    pub(in crate::workbench) fn reader_optimized(&self) -> bool {
        let setting = self.settings.get(SETTING, "").as_str();
        optimized(setting, self.signals.reader.running)
    }

    pub(in crate::workbench) fn toggle_reader(&mut self, cx: &mut Context<Self>) {
        let next = if self.reader_optimized() { "off" } else { "on" };
        self.set_preference(false, SETTING, json!(next), cx);
        cx.notify();
    }
}

#[test]
fn the_setting_decides_before_the_system() {
    for (setting, expected) in [
        (Some("on"), [true, true]),
        (Some("off"), [false, false]),
        (Some("auto"), [false, true]),
        (None, [false, true]),
    ] {
        let found = [false, true].map(|running| optimized(setting, running));
        assert_eq!(found, expected);
    }
}
