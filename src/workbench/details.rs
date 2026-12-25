//! One native extension preview, independent of the document and extension host.
use super::*;
use crate::registry::{Listing, details::Details};
use gpui_kit::component::text::TextViewState;
use std::{collections::HashMap, sync::Arc};

pub(super) mod features;
pub(super) mod find;
pub(super) mod readme;
pub(super) type Images = Arc<HashMap<gpui::SharedUri, Arc<gpui::RenderImage>>>;

pub(super) struct ExtensionPage {
    pub title: String,
    pub listing: Listing,
    pub local: bool,
    pub section: Section,
    pub state: PageState,
    pub find: Option<find::Find>,
    pub features: features::Features,
    /// The table to show first, when an extension asked for one.
    pub wanted: Option<&'static str>,
    #[cfg(feature = "smoke")]
    pub button_bounds: HashMap<String, gpui::Bounds<gpui::Pixels>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Details,
    Info,
    Features,
    Changelog,
    Dependencies,
    Pack,
}

impl Section {
    pub fn from_link(link: &str) -> Option<Self> {
        // Only these sibling links navigate inside the extension editor.
        // Do not interpret arbitrary README links as paths on disk.
        match link
            .strip_prefix("./")
            .unwrap_or(link)
            .to_ascii_lowercase()
            .as_str()
        {
            "changelog" | "changelog.md" | "changelog.txt" => Some(Self::Changelog),
            "readme.md" => Some(Self::Details),
            _ => None,
        }
    }
}

pub(super) enum Changelog {
    Unloaded,
    Loading {
        _task: Task<()>,
    },
    Missing,
    Failed(String),
    Ready {
        body: Entity<TextViewState>,
        images: Images,
    },
}

pub(super) fn decode_png(
    bytes: Vec<u8>,
    renderer: &gpui::SvgRenderer,
) -> Option<Arc<gpui::RenderImage>> {
    gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes)
        .to_image_data(renderer.clone())
        .ok()
}

fn prepare_markdown(
    text: &mut String,
    package: Option<&Path>,
    renderer: &gpui::SvgRenderer,
) -> Images {
    let sources = readme::prepare(text);
    let Some(path) = package else {
        return Images::default();
    };
    let images = crate::installed::details::readme_images(path, sources)
        .into_iter()
        .filter_map(|(source, bytes)| {
            Some((gpui::SharedUri::from(source), decode_png(bytes, renderer)?))
        })
        .collect();
    Arc::new(images)
}

pub(super) enum PageState {
    Loading {
        _task: Task<()>,
    },
    Failed(String),
    Ready {
        metadata: Box<Details>,
        package: Option<PathBuf>,
        changelog: Changelog,
        readme: Option<Entity<TextViewState>>,
        images: Images,
        icon: Option<Arc<gpui::RenderImage>>,
    },
}

impl ExtensionPage {
    fn matches(&self, id: &str, local: bool) -> bool {
        self.local == local && self.listing.id.eq_ignore_ascii_case(id)
    }

    pub fn pre_release(&self) -> bool {
        let listing = &self.listing;
        listing.pre_release
            || listing.version.contains('-')
            || matches!(&self.state, PageState::Ready { metadata, .. } if metadata.pre_release)
    }

    /// Whether the registry says that it has pre-releases.
    pub fn previews(&self) -> bool {
        matches!(&self.state, PageState::Ready { metadata, .. } if metadata.previews)
    }

    pub fn icon(&self) -> Option<Arc<gpui::RenderImage>> {
        match &self.state {
            PageState::Ready { icon, .. } => icon.clone(),
            _ => None,
        }
    }

    fn load_changelog(&mut self, window: &mut Window, cx: &mut Context<Workbench>) {
        let PageState::Ready {
            changelog, package, ..
        } = &mut self.state
        else {
            return;
        };
        if !matches!(changelog, Changelog::Unloaded | Changelog::Failed(_)) {
            return;
        }
        let package = package.clone();
        let item = self.listing.clone();
        let renderer = cx.svg_renderer();
        let load = cx.background_spawn(async move {
            let text = match package.as_deref() {
                Some(path) => crate::installed::changelog::fetch(&item, path),
                None => crate::registry::changelog::fetch(&item),
            };
            text.map(|opt| {
                opt.map(|mut text| {
                    let images = prepare_markdown(&mut text, package.as_deref(), &renderer);
                    (text, images)
                })
            })
        });
        // Keep the in-flight request on this preview. Switching sections
        // preserves the result. Replacing or closing the tab cancels delivery.
        *changelog = Changelog::Loading {
            _task: cx.spawn_in(window, async move |this, cx| {
                let result = load.await;
                let _ = this.update_here(cx, |app, _, cx| {
                    let Some(Tab::Extension(page)) = app
                        .tabs
                        .iter_mut()
                        .find(|tab| matches!(tab, Tab::Extension(_)))
                    else {
                        return;
                    };
                    let PageState::Ready { changelog, .. } = &mut page.state else {
                        return;
                    };
                    *changelog = match result {
                        Ok(Some((text, images))) => Changelog::Ready {
                            body: cx.new(|cx| TextViewState::markdown(&text, cx)),
                            images,
                        },
                        Ok(None) => Changelog::Missing,
                        Err(error) => {
                            Changelog::Failed(format!("Changelog unavailable. {error:#}"))
                        }
                    };
                    cx.notify();
                });
            }),
        };
    }

    fn loaded(
        &mut self,
        item: Listing,
        mut metadata: Details,
        package: Option<PathBuf>,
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
            package,
            changelog: Changelog::Unloaded,
            readme,
            images,
            icon,
        };
    }
}

impl Workbench {
    pub(super) fn extension_section(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Tab::Extension(page)) = self.tabs.get_mut(self.active) {
            if page.section != section && page.end_find(cx) {
                window.focus(&self.focus, cx);
            }
            page.section = section;
            if section == Section::Changelog {
                page.load_changelog(window, cx);
            }
            if section == Section::Features {
                page.load_features(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn previewing(&self, id: &str, local: bool) -> bool {
        matches!(self.tabs.get(self.active), Some(Tab::Extension(page)) if page.matches(id, local))
    }

    pub(super) fn preview_local(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let loaded = self.local_info(id);
        let item = Listing {
            id: id.to_owned(),
            display_name: loaded.map_or_else(|| id.to_owned(), |ext| ext.name.clone()),
            version: loaded.map(|ext| ext.version.clone()).unwrap_or_default(),
            description: loaded.map_or_else(String::new, |ext| ext.description.clone()),
            downloads: 0,
            ..Default::default()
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
        if !refresh {
            self.keep_trail(&listing.id, local);
        }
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
            self.activate(index, window, cx);
            return;
        }

        // Each preview owns its task. Closing or replacing it drops the receiver,
        // so even a slow response cannot update a newer preview or steal focus.
        let item = listing.clone();
        let paths = local.then(|| {
            self.installed
                .iter()
                .chain(&self.extension_paths)
                .chain(
                    self.gallery
                        .builtins
                        .iter()
                        .filter_map(|ext| ext.path.as_ref()),
                )
                .chain(self.far_roots())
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
            let icon = metadata
                .icon
                .take()
                .and_then(|bytes| decode_png(bytes, &renderer));
            let images = metadata
                .readme
                .as_mut()
                .map(|text| prepare_markdown(text, package.as_deref(), &renderer))
                .unwrap_or_default();
            Ok::<_, anyhow::Error>((item, metadata, package, icon, images))
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = load.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let Some(Tab::Extension(page)) = app
                    .tabs
                    .iter_mut()
                    .find(|tab| matches!(tab, Tab::Extension(_)))
                else {
                    return;
                };
                match result {
                    Ok((listing, metadata, package, icon, images)) => {
                        page.loaded(listing, metadata, package, icon, images, cx);
                        if page.section == Section::Changelog {
                            page.load_changelog(w, cx);
                        }
                        if page.section == Section::Features {
                            page.load_features(cx);
                        }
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
            section: if refresh && let Some(Tab::Extension(page)) = self.tabs.get(index) {
                page.section
            } else {
                Section::Details
            },
            state: PageState::Loading { _task: task },
            find: None,
            features: features::Features::Unloaded,
            wanted: None,
            #[cfg(feature = "smoke")]
            button_bounds: HashMap::new(),
        }));
        if let Some(preview) = self.tabs.get_mut(index) {
            preview.release_preview_images(window, cx);
            *preview = tab;
        } else {
            self.tabs.push(tab);
        }
        self.activate(index, window, cx);
    }
}

impl Tab {
    pub(super) fn release_preview_images(&self, window: &mut Window, cx: &mut gpui::App) {
        if let Tab::Extension(page) = self
            && let PageState::Ready {
                icon,
                images,
                changelog,
                ..
            } = &page.state
        {
            if let Changelog::Ready { images, .. } = changelog {
                for image in images.values() {
                    cx.drop_image(image.clone(), Some(window));
                }
            }
            for image in icon.iter().chain(images.values()) {
                cx.drop_image(image.clone(), Some(window));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Section;

    #[test]
    fn only_known_sibling_links_navigate_between_sections() {
        assert_eq!(
            Section::from_link("./ChangeLog.md"),
            Some(Section::Changelog)
        );
        assert_eq!(Section::from_link("CHANGELOG"), Some(Section::Changelog));
        assert_eq!(Section::from_link("README.md"), Some(Section::Details));
        for path in [
            "../README.md",
            "file:///CHANGELOG.md",
            "././changelog",
            "command:README.md",
            "/README.md",
            "notes/Changelog.md",
            "https://example.org/README.md",
        ] {
            assert_eq!(Section::from_link(path), None);
        }
    }
}
