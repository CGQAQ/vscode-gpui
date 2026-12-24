//! Tab artwork belongs to the webview panel, independently of page contents.
//! Resolve product glyphs at draw time and decode both bitmap variants once.
use super::*;

type Images = [Arc<Image>; 2];

#[derive(Default)]
pub(in crate::workbench) struct PanelIcon {
    name: Option<String>,
    fallback: Option<char>,
    images: Option<Images>,
    // Dropping the panel or replacing its icon cancels the pending UI update.
    _loading: Option<Task<()>>,
}

impl PanelIcon {
    pub(in crate::workbench) fn new(
        id: String,
        name: Option<String>,
        fallback: Option<char>,
        picture: Option<[PathBuf; 2]>,
        cx: &mut Context<Workbench>,
    ) -> Self {
        let loading = picture.map(|files| {
            let load = cx.background_spawn(async move { load_pair(&files) });
            cx.spawn(async move |this, cx| {
                let images = load.await;
                let _ = this.update(cx, |app, cx| {
                    if let Some(ix) = app.panel_index(&id)
                        && let Some(pane) = app.tabs[ix].pane_mut()
                    {
                        pane.icon.images = images;
                        cx.notify();
                    }
                });
            })
        });
        Self {
            name,
            fallback,
            images: None,
            _loading: loading,
        }
    }

    pub(in crate::workbench) fn art(&self, theme: &ProductIcons) -> Option<menus::TitleArt> {
        theme
            .glyph(self.name.as_deref(), self.fallback)
            .map(menus::TitleArt::Glyph)
            .or_else(|| self.images.clone().map(menus::TitleArt::Images))
    }
}

/// The picture of a container. Vector artwork takes the color of the bar.
pub(in crate::workbench) fn artwork(root: &Path, path: &str) -> Option<menus::TitleArt> {
    let root = root.canonicalize().ok()?;
    let file = local(&root, &root, path)?;
    let mut budget = 64 * 1024;
    let image = read_icon(&file, &mut budget)?;
    if path.to_ascii_lowercase().ends_with(".svg") {
        return fs::read(&file).ok().map(menus::TitleArt::Glyph);
    }
    Some(menus::TitleArt::Images([image.clone(), image]))
}

/// Extensions name any picture, as a page could show it.
fn load(path: &Path) -> Option<Arc<Image>> {
    const MOST: u64 = 4 * 1024 * 1024;
    let kind = mime_guess::from_path(path).first()?;
    let format = gpui::ImageFormat::from_mime_type(kind.essence_str())?;
    let info = fs::metadata(path).ok()?;
    if !info.is_file() || info.len() > MOST {
        return None;
    }
    Some(Arc::new(Image::from_bytes(format, fs::read(path).ok()?)))
}

fn load_pair([light, dark]: &[PathBuf; 2]) -> Option<Images> {
    let first = load(light)?;
    let second = if light == dark {
        first.clone()
    } else {
        load(dark)?
    };
    Some([first, second])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_of_containers_stay_in_the_folder_of_the_extension() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ext");
        fs::create_dir(&root).unwrap();
        let clipped = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g clip-path="url(#a)"><path d="M2 2h20v20H2z"/></g><defs><clipPath id="a"><path d="M0 0h24v24H0z"/></clipPath></defs></svg>"##;
        fs::write(root.join("box.svg"), clipped).unwrap();
        fs::write(root.join("box.png"), crate::registry::details::TEST_PNG).unwrap();
        fs::write(tmp.path().join("other.svg"), clipped).unwrap();
        let art = |name| artwork(&root, name);
        assert!(
            matches!(art("box.svg"), Some(menus::TitleArt::Glyph(svg)) if svg == clipped.as_bytes())
        );
        assert!(matches!(art("box.png"), Some(menus::TitleArt::Images(_))));
        assert!(art("../other.svg").is_none() && art("missing.svg").is_none());
    }

    #[test]
    fn panels_have_any_picture_that_is_not_too_large() {
        let tmp = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = tmp.path().join(name);
            fs::write(&path, bytes).unwrap();
            path
        };
        let png = file("one.png", crate::registry::details::TEST_PNG);
        let svg = file("two.svg", b"<svg/>");
        let [light, dark] = load_pair(&[png.clone(), png.clone()]).unwrap();
        assert!(Arc::ptr_eq(&light, &dark));
        let [_, dark] = load_pair(&[png.clone(), svg]).unwrap();
        assert_eq!(dark.format, gpui::ImageFormat::Svg);
        for other in [
            file("text.txt", b"text"),
            file("huge.png", &vec![0; 4 * 1024 * 1024 + 1]),
            tmp.path().join("missing.png"),
            tmp.path().to_owned(),
        ] {
            assert!(load_pair(&[png.clone(), other]).is_none());
        }
    }
}
