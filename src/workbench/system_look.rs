//! What the system draws for the app, such as menus, follows the settings too.
//! And how smooth letters are.
use super::*;
use gpui::{App, Global, TextRenderingMode, WindowAppearance};

const COLORS: &str = "window.systemColorTheme";
const LETTERS: &str = "workbench.fontAliasing";

/// The look that the app asked for last. Without one it is that of the system.
#[derive(Default)]
struct Asked(Option<Option<WindowAppearance>>);

impl Global for Asked {}

fn appearance(setting: Option<&str>, kind: &str) -> Option<WindowAppearance> {
    match (setting, kind) {
        (Some("light"), _) | (Some("auto"), "light") => Some(WindowAppearance::Light),
        (Some("dark"), _) | (Some("auto"), "dark") => Some(WindowAppearance::Dark),
        _ => None,
    }
}

fn letters(setting: Option<&str>, scale: f32) -> TextRenderingMode {
    match setting {
        Some("antialiased") => TextRenderingMode::Grayscale,
        Some("auto") if scale >= 2. => TextRenderingMode::Grayscale,
        _ => TextRenderingMode::PlatformDefault,
    }
}

pub(super) fn preferences() -> impl Iterator<Item = crate::host::Preference> {
    let choice = |key: &str, title: &str, help: &str, values: &[&str]| crate::host::Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "string".into(),
        scope: if key == COLORS {
            "application"
        } else {
            "window"
        }
        .into(),
        default: json!("default"),
        choices: values.iter().map(|value| json!(value)).collect(),
        ..Default::default()
    };
    let colors = (!cfg!(target_os = "linux")).then(|| {
        choice(
            COLORS,
            "Window · System Color Theme",
            "Whether menus of the system are light or dark. With default they look like the rest of the system, with auto like the color theme. This has no effect while Auto Detect Color Scheme is on.",
            &["default", "auto", "light", "dark"],
        )
    });
    let letters = (!cfg!(target_os = "macos")).then(|| {
        choice(
            LETTERS,
            "Workbench · Font Aliasing",
            "How the edges of letters are made smooth. With default they have thin colored edges, if the system uses them. With antialiased they have grey ones. With auto they are grey on displays with a scale of 200 % or more.",
            &["default", "antialiased", "auto"],
        )
    });
    [colors, letters].into_iter().flatten()
}

impl Workbench {
    pub(super) fn refresh_system_look(&self, cx: &mut App) {
        // Only a look that nobody changed tells what the system wants.
        let follows = self.settings.get(color_themes::DETECT, "") == true;
        let setting = self.settings.get(COLORS, "").as_str();
        let kind = &cx.global::<theme::Active>().kind;
        let wanted = appearance(setting.filter(|_| !follows), kind);
        if cx.default_global::<Asked>().0 == Some(wanted) {
            return;
        }
        cx.set_global(Asked(Some(wanted)));
        cx.set_window_appearance(wanted);
        #[cfg(windows)]
        native::ask(wanted);
    }

    /// Displays can have different scales, so each window sets this before it draws.
    pub(super) fn smooth_letters(&self, w: &Window, cx: &mut App) {
        if !cfg!(target_os = "macos") {
            let setting = self.settings.get(LETTERS, "").as_str();
            cx.set_text_rendering_mode(letters(setting, w.scale_factor()));
        }
    }
}

/// Windows has no documented function for this. Electron, which VS Code runs
/// in, calls the same ones.
#[cfg(windows)]
pub(super) mod native {
    use super::WindowAppearance;
    use ::windows::{
        Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        },
        core::{PCSTR, w},
    };

    type Function = unsafe extern "system" fn() -> isize;

    fn function(number: usize) -> Option<Function> {
        // SAFETY: Loads a library of the system, and asks for a function by its
        // number, which is what such a small address means.
        unsafe {
            let library =
                LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            GetProcAddress(library, PCSTR(number as *const u8))
        }
    }

    pub fn ask(look: Option<WindowAppearance>) {
        let mode = match look {
            None => 1,
            Some(WindowAppearance::Dark | WindowAppearance::VibrantDark) => 2,
            Some(_) => 3,
        };
        let (Some(prefer), Some(renew)) = (function(135), function(136)) else {
            return;
        };
        // SAFETY: The first one takes a number and returns the last one. The
        // second one takes nothing and makes menus read it again.
        unsafe {
            let prefer: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(prefer);
            prefer(mode);
            renew();
        }
    }

    /// Whether Windows draws dark menus for this program.
    #[cfg(feature = "smoke")]
    pub fn dark() -> Option<bool> {
        // SAFETY: Takes nothing and returns one byte.
        let dark: unsafe extern "system" fn() -> u8 =
            unsafe { std::mem::transmute(function(132)?) };
        Some(unsafe { dark() } != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_decides_only_if_it_is_asked() {
        use WindowAppearance::{Dark, Light};
        for (setting, looks) in [
            (None, [None; 4]),
            (Some("default"), [None; 4]),
            (Some("auto"), [Some(Light), Some(Dark), None, None]),
            (Some("light"), [Some(Light); 4]),
            (Some("dark"), [Some(Dark); 4]),
        ] {
            let kinds = ["light", "dark", "hcLight", "hcDark"];
            assert_eq!(kinds.map(|kind| appearance(setting, kind)), looks);
        }
    }

    #[test]
    fn sharp_displays_need_no_colored_edges() {
        use TextRenderingMode::{Grayscale, PlatformDefault};
        for (setting, modes) in [
            (None, [PlatformDefault; 2]),
            (Some("default"), [PlatformDefault; 2]),
            (Some("antialiased"), [Grayscale; 2]),
            (Some("auto"), [PlatformDefault, Grayscale]),
            (Some("none"), [PlatformDefault; 2]),
        ] {
            assert_eq!([1.5, 2.].map(|scale| letters(setting, scale)), modes);
        }
    }
}
