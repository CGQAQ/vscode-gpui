//! On macOS the title of a window has a menu with the folders of its file, as
//! the titles of the system have.
use super::*;
use gpui::{Div, MouseButton, MouseDownEvent, Pixels, div};

/// Show one part of the path in Finder.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct ShowPart(pub PathBuf);

/// Desktop checks also try this on other systems.
#[cfg(feature = "smoke")]
pub(in crate::workbench) static TRIES: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn has_menu() -> bool {
    #[cfg(feature = "smoke")]
    if TRIES.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    cfg!(target_os = "macos")
}

/// The file and its folders up to the root, each with what Finder shows. A
/// folder opens with the next part of the path selected.
fn parts(file: &Path) -> Vec<(String, PathBuf)> {
    let name = |path: &Path| match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => "/".into(),
    };
    let mut shown = file;
    let mut parts = vec![(name(file), file.to_owned())];
    for folder in file.ancestors().skip(1) {
        parts.push((name(folder), shown.to_owned()));
        shown = folder;
    }
    parts
}

impl Workbench {
    /// The title of a window, which has this menu.
    pub(in crate::workbench) fn with_path_menu(
        &self,
        title: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = |app: &mut Self, event: &MouseDownEvent, w: &mut Window, cx: &mut Context<_>| {
            w.prevent_default();
            cx.stop_propagation();
            app.title_path_menu(event.position, w, cx);
        };
        div()
            .flex()
            .items_center()
            .min_w_0()
            .child(title)
            .when(has_menu(), |s| {
                s.on_mouse_down(MouseButton::Right, cx.listener(open))
                    // The field for a search must not open.
                    .capture_any_mouse_down(cx.listener(
                        move |app, event: &MouseDownEvent, w, cx| {
                            if event.button == MouseButton::Left && event.modifiers.platform {
                                open(app, event, w, cx);
                            }
                        },
                    ))
            })
    }

    fn title_path_menu(&self, at: gpui::Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let file = self.front_tab().and_then(|tab| match tab {
            Tab::Notebook(_) | Tab::Twin(_) => tab.decoration_path().map(Path::to_owned),
            tab => self.file_of(tab),
        });
        // Finder knows nothing about other computers. The bar of the system
        // has a menu of its own.
        let Some(file) = file.filter(|file| !crate::remote::is(file) && !self.frame.native) else {
            return;
        };
        let menu = parts(&file)
            .into_iter()
            .fold(NativeMenu::new(), |menu, (name, shown)| {
                menu.menu(name, Box::new(ShowPart(shown)))
            });
        self.open_menu_at("title-path", menu, at, w, cx);
    }

    pub(in crate::workbench) fn show_part(
        &mut self,
        part: &ShowPart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal_in_system(part.0.clone(), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_opens_with_the_next_part_selected() {
        let parts = parts(Path::new("/Users/sam/notes.txt"));
        let parts: Vec<_> = parts
            .iter()
            .map(|(name, path)| (name.as_str(), path.as_path()))
            .collect();
        let file = Path::new("/Users/sam/notes.txt");
        assert_eq!(
            parts,
            [
                ("notes.txt", file),
                ("sam", file),
                ("Users", Path::new("/Users/sam")),
                ("/", Path::new("/Users")),
            ]
        );
    }
}
