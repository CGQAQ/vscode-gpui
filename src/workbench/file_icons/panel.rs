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
