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
        images: Option<(&PathBuf, (String, String))>,
        cx: &mut Context<Workbench>,
    ) -> Self {
        let loading = images.map(|(root, (light, dark))| {
            let root = root.clone();
            let load = cx.background_spawn(async move { load_pair(&root, &light, &dark) });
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

fn load_pair(root: &Path, light: &str, dark: &str) -> Option<Images> {
    let root = root.canonicalize().ok()?;
    let first = local(&root, &root, light)?;
    let second = local(&root, &root, dark)?;
    let mut budget = 128 * 1024;
    let light = read_icon(&first, &mut budget)?;
    let dark = if first == second {
        light.clone()
    } else {
        read_icon(&second, &mut budget)?
    };
    Some([light, dark])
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
    fn require_a_complete_bounded_extension_local_pair() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ext");
        fs::create_dir(&root).unwrap();
        let png = crate::registry::details::TEST_PNG;
        fs::write(root.join("one.png"), png).unwrap();
        fs::write(tmp.path().join("other.png"), png).unwrap();
        fs::write(root.join("huge.png"), vec![0u8; 65537]).unwrap();
        let [light, dark] = load_pair(&root, "one.png", "one.png").unwrap();
        assert!(Arc::ptr_eq(&light, &dark));
        for name in ["../other.png", "missing.png", "huge.png", "file:///one.png"] {
            assert!(load_pair(&root, "one.png", name).is_none());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(tmp.path().join("other.png"), root.join("outside.png"))
                .unwrap();
            assert!(load_pair(&root, "one.png", "outside.png").is_none());
        }
    }
}
