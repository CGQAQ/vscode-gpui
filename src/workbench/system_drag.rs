//! Drags between this app and other programs. GPUI brings files in, and takes
//! files out on macOS and Wayland. The rest is here, for Windows and macOS.
use super::*;
use gpui::{ExternalDragPayload, FileDragPaths, Pixels, Point};
use view::file_drop::FileDrag;

#[cfg(windows)]
#[path = "system_drag/windows.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "system_drag/cocoa.rs"]
mod system;
#[cfg(all(any(windows, target_os = "macos"), feature = "smoke"))]
pub(super) use system::check;
pub(super) use system::{is_out, is_stale, leave, watch};

/// What another program can get.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Load {
    Files(Vec<PathBuf>),
    Text(String),
}

/// Text that another program lets go here.
#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Texts {
    pub plain: String,
    pub page: Option<String>,
    pub link: Option<String>,
}

#[cfg(any(windows, target_os = "macos"))]
impl Texts {
    /// As extensions see it.
    pub fn by_type(&self) -> Value {
        let mut all = serde_json::Map::new();
        all.insert("text/plain".into(), json!(self.plain));
        if let Some(page) = &self.page {
            all.insert("text/html".into(), json!(page));
        }
        if let Some(link) = &self.link {
            all.insert("text/uri-list".into(), json!(link));
        }
        all.into()
    }
}

/// Other programs only know the files on a disk of this computer.
pub(super) fn on_disk(paths: &[PathBuf]) -> Option<Load> {
    let paths = paths.iter().filter(|path| {
        path.is_absolute() && !crate::remote::is(path) && path.symlink_metadata().is_ok()
    });
    let paths: Vec<_> = paths.cloned().collect();
    (!paths.is_empty()).then_some(Load::Files(paths))
}

/// What GPUI gives to other programs on macOS and Wayland.
pub(super) fn payload(
    drag: &FileDrag,
    _: &mut Window,
    _: &mut gpui::App,
) -> Option<ExternalDragPayload> {
    let Load::Files(paths) = on_disk(drag.paths())? else {
        return None;
    };
    let paths = paths.into_iter().map(|path| {
        let is_folder = path.is_dir();
        (path, is_folder)
    });
    Some(ExternalDragPayload::Files(FileDragPaths::new(paths)))
}

/// GPUI does all of this itself there.
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;

    pub fn is_out() -> bool {
        false
    }

    pub fn is_stale() -> bool {
        false
    }

    pub fn watch(_: &Window, _: &gpui::App) {}

    pub fn leave(_: Point<Pixels>, _: &Window, _: &gpui::App, _: impl FnOnce() -> Option<Load>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_on_a_disk_leave_the_app() {
        let folder = std::env::temp_dir();
        let far = crate::remote::path("test+box", "/work/a.txt").unwrap();
        let gone = folder.join("code-gpui-was-never-here.txt");
        let all = [folder.clone(), far.clone(), gone, "a.txt".into()];
        assert_eq!(on_disk(&all), Some(Load::Files(vec![folder])));
        assert_eq!(on_disk(&[far]), None);
    }
}
