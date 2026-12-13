//! One native extension preview, independent of the document and extension host.
use super::*;
use crate::registry::{Listing, details::Details};
use gpui_kit::component::text::TextViewState;
use std::{collections::HashMap, sync::Arc};

mod readme;
type Images = Arc<HashMap<gpui::SharedUri, Arc<gpui::RenderImage>>>;

pub(super) struct ExtensionPage {
    pub title: String,
    pub listing: Listing,
    pub local: bool,
    pub info: bool,
    pub state: PageState,
}

pub(super) enum PageState {
    Loading {
        _task: Task<()>,
    },
    Failed(String),
    Ready {
        metadata: Box<Details>,
        readme: Option<Entity<TextViewState>>,
        images: Images,
        icon: Option<Arc<gpui::RenderImage>>,
    },
}

impl ExtensionPage {
    fn matches(&self, id: &str, local: bool) -> bool {
        self.local == local && self.listing.id.eq_ignore_ascii_case(id)
    }

    pub fn icon(&self) -> Option<Arc<gpui::RenderImage>> {
        match &self.state {
            PageState::Ready { icon, .. } => icon.clone(),
            _ => None,
        }
    }

    fn loaded(
        &mut self,
        item: Listing,
        mut metadata: Details,
        icon: Option<Arc<gpui::RenderImage>>,
        images: Images,
        cx: &mut Context<Workbench>,
    ) {
        self.title = format!("Extension: {}", item.display_name);
        self.listing = item;
        let readme = metadata
            .readme
            .take()
            .filter(|s| !s.trim().is_empty())
            .map(|text| cx.new(|cx| TextViewState::markdown(&text, cx)));
        self.state = PageState::Ready {
            metadata: Box::new(metadata),
            readme,
            images,
            icon,
        };
    }
}

impl Workbench {
    pub(super) fn previewing(&self, id: &str, local: bool) -> bool {
        matches!(self.tabs.get(self.active), Some(Tab::Extension(page)) if page.matches(id, local))
    }

    pub(super) fn preview_local(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let loaded = self.local_info(id);
        let item = Listing {
            id: id.to_owned(),
            display_name: loaded.map_or_else(|| id.to_owned(), |ext| ext.name.clone()),
            version: loaded.map(|ext| ext.version.clone()).unwrap_or_default(),
            description: String::new(),
            downloads: 0,
        };
        self.open_preview(item, true, false, window, cx);
    }

    pub(super) fn preview_listing(
        &mut self,
        item: Listing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_preview(item, false, false, window, cx);
    }

    pub(super) fn reload_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Tab::Extension(page)) = self.tabs.get(self.active) {
            self.open_preview(page.listing.clone(), page.local, true, window, cx);
        }
    }

    fn open_preview(
        &mut self,
        listing: Listing,
        local: bool,
        refresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Extension(_)))
            .unwrap_or(self.tabs.len());
        if !refresh
            && let Some(Tab::Extension(page)) = self.tabs.get(index)
            && page.matches(&listing.id, local)
            && (page.listing.version == listing.version || listing.version.is_empty())
        {
            self.activate(index, false, window, cx);
            return;
        }

        // Each preview owns its task. Closing or replacing it drops the receiver,
        // so even a slow response cannot update a newer preview or steal focus.
        let item = listing.clone();
        let paths = local.then(|| {
            self.installed
                .iter()
                .chain(&self.extension_paths)
                .cloned()
                .collect::<Vec<_>>()
        });
        let renderer = cx.svg_renderer();
        let load = cx.background_spawn(async move {
            let (item, mut metadata, package) = match paths {
                Some(paths) => {
                    let (item, metadata, path) =
                        crate::installed::details::fetch_with_path(&item.id, &paths)?;
                    (item, metadata, Some(path))
                }
                None => {
                    let metadata = crate::registry::details::fetch(&item)?;
                    (item, metadata, None)
                }
            };
            // Never let a README URI reach GPUI's network or filesystem loader.
            let decode = |bytes| {
                gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes)
                    .to_image_data(renderer.clone())
                    .ok()
            };
            let icon = metadata.icon.take().and_then(decode);
            let mut images = HashMap::new();
            if let Some(text) = &mut metadata.readme {
                let sources = readme::prepare(text);
                if let Some(path) = package {
                    for (source, bytes) in crate::installed::details::readme_images(&path, sources)
                    {
                        if let Some(image) = decode(bytes) {
                            images.insert(gpui::SharedUri::from(source), image);
                        }
                    }
                }
            }
            Ok::<_, anyhow::Error>((item, metadata, icon, Arc::new(images)))
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = load.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(Tab::Extension(page)) = app
                    .tabs
                    .iter_mut()
                    .find(|tab| matches!(tab, Tab::Extension(_)))
                else {
                    return;
                };
                match result {
                    Ok((listing, metadata, icon, images)) => {
                        page.loaded(listing, metadata, icon, images, cx)
                    }
                    Err(error) => page.state = PageState::Failed(format!("{error:#}")),
                }
                app.title(w);
                cx.notify();
            });
        });
        let tab = Tab::Extension(Box::new(ExtensionPage {
            title: format!("Extension: {}", listing.display_name),
            listing,
            local,
            info: false,
            state: PageState::Loading { _task: task },
        }));
        if let Some(preview) = self.tabs.get_mut(index) {
            preview.release_preview_images(window, cx);
            *preview = tab;
        } else {
            self.tabs.push(tab);
        }
        self.activate(index, false, window, cx);
    }
}

impl Tab {
    pub(super) fn release_preview_images(&self, window: &mut Window, cx: &mut gpui::App) {
        if let Tab::Extension(page) = self
            && let PageState::Ready { icon, images, .. } = &page.state
        {
            for image in icon.iter().chain(images.values()) {
                cx.drop_image(image.clone(), Some(window));
            }
        }
    }
}
