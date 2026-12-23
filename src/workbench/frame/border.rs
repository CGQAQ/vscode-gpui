//! The color of the line around a window. Only Windows 11 can change it.
use super::*;
use host::Preference;

const KEY: &str = "window.border";

/// `window.border`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) enum Border {
    /// The colors of the theme, or else what Windows uses.
    #[default]
    Theme,
    System,
    Off,
    Color(u32),
}

/// What Windows calls its own color, and no line at all.
const DEFAULT: u32 = 0xffff_ffff;
const NONE: u32 = 0xffff_fffe;

impl Border {
    pub fn read(settings: &Settings) -> Self {
        match settings.get(KEY, "").as_str() {
            None | Some("" | "default") => Self::Theme,
            Some("system") => Self::System,
            Some("off") => Self::Off,
            Some(text) => text.parse().map_or(Self::System, |color: svgtypes::Color| {
                Self::Color(u32::from_be_bytes([0, color.red, color.green, color.blue]))
            }),
        }
    }

    /// The value for Windows, which has the blue part first.
    fn value(self, active: bool, theme: [Option<u32>; 2]) -> u32 {
        let color = match self {
            Self::Off => return NONE,
            Self::System => None,
            Self::Color(color) => Some(color),
            Self::Theme if active => theme[0],
            Self::Theme => theme[0].map(|color| theme[1].unwrap_or(color)),
        };
        color.map_or(DEFAULT, |color| color.swap_bytes() >> 8)
    }
}

/// The colors for an active and for an inactive window.
fn colors(cx: &App) -> [Option<u32>; 2] {
    let contrast = cx.global::<theme::Active>().kind.starts_with("hc");
    ["window.activeBorder", "window.inactiveBorder"].map(|name| {
        theme::named_color(cx, name, theme::palette(cx).title)
            .or_else(|| contrast.then(|| theme::tint(cx, "contrastBorder", 0x6fc3df, 0x0f4a85)))
    })
}

/// Gives one window its line.
#[derive(Default)]
pub(in crate::workbench) struct Edge {
    pub(in crate::workbench) applied: Option<u32>,
}

impl Edge {
    /// Call this while drawing. It acts when something has changed.
    pub fn sync(&mut self, border: Border, w: &Window, cx: &App) {
        let value = border.value(w.is_window_active(), colors(cx));
        // A window starts with what Windows uses.
        if self.applied.unwrap_or(DEFAULT) == value {
            return;
        }
        self.applied = Some(value);
        #[cfg(windows)]
        if let Some(window) = crate::webview::handle(w) {
            use ::windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute};
            // SAFETY: the value outlives the call. Windows 10 gives an error.
            let _ = unsafe {
                DwmSetWindowAttribute(
                    window,
                    DWMWA_BORDER_COLOR,
                    (&raw const value).cast(),
                    size_of_val(&value) as u32,
                )
            };
        }
    }
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    fonts::typed(vec![(
        KEY,
        "Window · Border",
        "The line around a window: default for the color of the theme or else of Windows, system for the one of Windows, off, or a color such as #ff8800. Windows 11 only.",
        json!("default"),
        None,
    )])
}

#[test]
fn a_border_comes_from_the_setting_the_theme_or_windows() {
    let read = |value: Value| {
        let mut settings = Settings::default();
        settings.user[KEY] = value;
        Border::read(&settings)
    };
    let theme = [Some(0x112233), Some(0x445566)];
    for value in [Value::Null, json!(""), json!("default"), json!(3)] {
        assert_eq!(read(value), Border::Theme);
    }
    assert_eq!(Border::Theme.value(true, theme), 0x332211);
    assert_eq!(Border::Theme.value(false, theme), 0x665544);
    assert_eq!(Border::Theme.value(false, [theme[0], None]), 0x332211);
    // Without a color for the active window, the other one has no meaning.
    assert_eq!(Border::Theme.value(false, [None, theme[1]]), DEFAULT);
    assert_eq!(read(json!("system")).value(true, theme), DEFAULT);
    assert_eq!(read(json!("off")).value(true, theme), NONE);
    for text in [
        "#ff8800",
        "#f80",
        "rgb(255, 136, 0)",
        "rgba(255, 136, 0, 0.5)",
        "hsl(32, 100%, 50%)",
    ] {
        assert_eq!(read(json!(text)), Border::Color(0xff8800), "{text}");
    }
    assert_eq!(read(json!("#ff8800")).value(false, theme), 0x0088ff);
    assert_eq!(read(json!("no color")), Border::System);
}
