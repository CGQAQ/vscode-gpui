//! The pictures of the extensions on this computer, for their rows. Those of
//! other extensions stay on the registry until someone opens a page.
use super::{query::Filter, *};
use gpui::RenderImage;
use std::{collections::HashMap, sync::Arc};

/// All pictures together have at most this many pixels.
const PIXELS: u32 = 16 * 1024 * 1024;

#[derive(Default)]
pub(in crate::workbench) struct Icons {
    /// By ID: the version, and its picture if it has one.
    known: HashMap<String, (String, Option<Arc<RenderImage>>)>,
    task: Option<Task<()>>,
}

fn pixels(image: &RenderImage) -> u32 {
    let size = image.size(0);
    let side = |length: gpui::DevicePixels| u32::try_from(i32::from(length)).unwrap_or(0);
    side(size.width).saturating_mul(side(size.height))
}

impl Icons {
    pub fn get(&self, id: &str) -> Option<Arc<RenderImage>> {
        self.known.get(&id.to_ascii_lowercase())?.1.clone()
    }

    fn has(&self, id: &str, version: &str) -> bool {
        let known = self.known.get(&id.to_ascii_lowercase());
        known.is_some_and(|(own, _)| own == version)
    }

    fn room(&self) -> u32 {
        let images = self.known.values().filter_map(|(_, image)| image.as_ref());
        let used: u32 = images.map(|image| pixels(image)).sum();
        PIXELS.saturating_sub(used)
    }
}

impl Workbench {
    /// Read the pictures that are missing while the view is open.
    pub(in crate::workbench) fn sync_extension_icons(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let icons = &self.gallery.icons;
        if icons.task.is_some()
            || self.disable_extensions
            || !self.side_visible(Sidebar::Extensions)
        {
            return;
        }
        let own = self.gallery.builtins.iter();
        let own = own.filter(|_| self.gallery.asked.has(Filter::Builtin));
        let local = self.extensions.iter().chain(&self.gallery.inactive);
        let missing: Vec<_> = local
            .chain(own)
            .filter(|ext| !icons.has(&ext.id, &ext.version))
            .map(|ext| {
                let package = self.installed_package(&ext.id).cloned();
                let paths = package
                    .or_else(|| ext.path.clone())
                    .map_or_else(|| self.extension_paths.clone(), |path| vec![path]);
                (ext.id.clone(), ext.version.clone(), paths)
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        let renderer = cx.svg_renderer();
        let load = cx.background_spawn(async move {
            let load = |(id, version, paths): (String, String, Vec<PathBuf>)| {
                let bytes = crate::installed::details::picture(&id, &paths);
                let image = bytes.and_then(|bytes| details::decode_png(bytes, &renderer));
                (id.to_ascii_lowercase(), version, image)
            };
            missing.into_iter().map(load).collect::<Vec<_>>()
        });
        self.gallery.icons.task = Some(cx.spawn_in(w, async move |this, cx| {
            let found = load.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let icons = &mut app.gallery.icons;
                icons.task = None;
                for (id, version, image) in found {
                    if let Some((_, Some(old))) = icons.known.remove(&id) {
                        cx.drop_image(old, Some(w));
                    }
                    let room = icons.room();
                    let image = image.filter(|image| pixels(image) <= room);
                    icons.known.insert(id, (version, image));
                }
                cx.notify();
            });
        }));
    }
}
