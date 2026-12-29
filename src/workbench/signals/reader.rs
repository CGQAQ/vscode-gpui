//! Whether the editor should serve a screen reader.
use super::*;
use crate::workbench::notices::model::{Act, Button, Level, Notice, Owner};
use crate::workbench::notices::text::Text;
use std::time::Instant;

pub(in crate::workbench) const SETTING: &str = "editor.accessibilitySupport";
pub(in crate::workbench) const TOGGLE: &str = "editor.action.toggleScreenReaderAccessibilityMode";

/// Asks whether to serve it from now on.
pub(in crate::workbench) const ASK: &str = "showEditorScreenReaderNotification";
/// A reader that has just been found says other things first.
const PAUSE: Duration = Duration::from_millis(100);
const HELP: &str = "https://code.visualstudio.com/docs/editor/accessibility#_screen-readers";

/// The system is asked again after this time.
const REST: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Reader {
    running: bool,
    asked: Option<Instant>,
    /// The mode of the last frame, and the setting.
    mode: Option<(bool, String)>,
    /// The question comes once by itself.
    prompted: bool,
    #[cfg(feature = "smoke")]
    pub pretended: bool,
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
    pub(in crate::workbench) fn sync_reader(&mut self, w: &Window, cx: &mut Context<Self>) {
        let reader = &mut self.signals.reader;
        if reader.asked.is_none_or(|asked| asked.elapsed() > REST) {
            reader.running = system(w);
            reader.asked = Some(Instant::now());
        }
        #[cfg(feature = "smoke")]
        (reader.running |= reader.pretended);
        let optimized = self.reader_optimized();
        let setting = self.settings.get(SETTING, "").as_str().unwrap_or("auto");
        let mode = Some((optimized, setting.to_owned()));
        if self.signals.reader.mode == mode {
            return;
        }
        // An answer that is no longer needed goes away.
        self.drop_owned(Owner::Reader, cx);
        let is_new = !self.signals.reader.prompted;
        let asks = is_new && matches!(&mode, Some((true, setting)) if setting == "auto");
        let last = std::mem::replace(&mut self.signals.reader.mode, mode);
        if last.map(|(optimized, _)| optimized) != Some(optimized) {
            self.send(json!({"type":"windowState","reader":optimized}));
        }
        if asks {
            self.signals.reader.prompted = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                let _ = this.update(cx, |app, cx| app.ask_about_reader(cx));
            })
            .detach();
        }
    }

    pub(in crate::workbench) fn ask_about_reader(&mut self, cx: &mut Context<Self>) {
        let text = format!(
            "Screen reader usage detected. Do you want to enable {SETTING} to optimize the editor for screen reader usage?"
        );
        let text = phrase(&text).into_owned();
        let button = |label: &str, answer| Button {
            label: label.into(),
            act: Act::Reader(answer),
        };
        let mut notice = Notice::new(Level::Info, Text::plain(text)).with_buttons(vec![
            button("Yes", "on"),
            button("No", "off"),
            button("Learn More", "help"),
        ]);
        notice.sticky = true;
        self.replace_notice(notice, Owner::Reader, cx);
    }

    pub(in crate::workbench) fn answer_about_reader(
        &mut self,
        answer: &str,
        cx: &mut Context<Self>,
    ) {
        match answer {
            "help" => crate::external::open(HELP, cx),
            _ => self.set_preference(false, SETTING, json!(answer), cx),
        }
    }

    pub(in crate::workbench) fn reader_optimized(&self) -> bool {
        let setting = self.settings.get(SETTING, "").as_str();
        optimized(setting, self.signals.reader.running)
    }

    pub(in crate::workbench) fn toggle_reader(&mut self, cx: &mut Context<Self>) {
        let (next, text) = match self.reader_optimized() {
            true => ("off", "Screen Reader Optimized Mode disabled."),
            false => ("on", "Screen Reader Optimized Mode enabled."),
        };
        // Also while the window doesn't serve a screen reader yet, or no more.
        self.signals.texts.say(locale::say(text).to_owned());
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
