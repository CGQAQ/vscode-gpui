//! The icon of the app. Its files come from scripts/app-icon.mjs. Windows takes
//! the icon of a window from the program and macOS from the app.
use gpui::{Image, ImageFormat};
use std::sync::{Arc, LazyLock};

/// For the title bar.
pub(in crate::workbench) static SMALL: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let drawing = include_bytes!("../../../assets/icon/code-gpui-small.svg");
    Arc::new(Image::from_bytes(ImageFormat::Svg, drawing.to_vec()))
});

/// For a card.
pub(in crate::workbench) static LARGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let drawing = include_bytes!("../../../assets/icon/code-gpui.svg");
    Arc::new(Image::from_bytes(ImageFormat::Svg, drawing.to_vec()))
});

/// The name of `code-gpui.desktop`, by which a desktop of Linux knows what a
/// window belongs to. Wayland brings no window to the front without it.
pub(in crate::workbench) const ID: &str = "code-gpui";

/// What the task bar of Linux shows for a window.
pub(in crate::workbench) fn window() -> Option<Arc<image::RgbaImage>> {
    #[cfg(target_os = "linux")]
    {
        let picture = include_bytes!("../../../assets/icon/code-gpui.png");
        let picture = image::load_from_memory(picture).ok()?;
        Some(Arc::new(picture.into_rgba8()))
    }
    #[cfg(not(target_os = "linux"))]
    None
}
