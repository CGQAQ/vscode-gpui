//! Native file and product icon themes from the host’s extracted extensions.
//! Discover themes and decode selected artwork off the UI thread.
use super::*;
use gpui::{AnyElement, App, Div, Image, img, px};
use resvg::{tiny_skia, usvg};
use std::{fs, io::Read, sync::Arc};

mod font;
mod languages;
mod panel;
pub(super) use panel::{PanelIcon, artwork};
mod product;
mod woff;
pub(super) use product::ProductIcons;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    File,
    Product,
}

const PRODUCT_SETTING: &str = "workbench.productIconTheme";
const DEFAULT_PRODUCT: &str = "Default";
const SETTING: &str = "workbench.iconTheme";
const DEFAULT: &str = "vs-seti";
/// The small set of icons that needs no files.
const SIMPLE: &str = "";
/// Folders with the icon themes of Code - OSS, next to the extension host.
const BUNDLED: [&str; 3] = ["theme-seti", "theme-defaults", "theme-modern-icons"];

/// The value of a setting for icons that needs no entry.
pub(super) fn usual(key: &str) -> Option<&'static str> {
    match key {
        SETTING => Some(DEFAULT),
        PRODUCT_SETTING => Some(DEFAULT_PRODUCT),
        _ => None,
    }
}

fn bundled() -> Vec<PathBuf> {
    let Some(dir) = host::script().and_then(|file| Some(file.parent()?.join("icons"))) else {
        return vec![];
    };
    BUNDLED.map(|name| dir.join(name)).into()
}

pub(super) struct Entry {
    pub id: Option<String>,
    pub label: String,
    pub detail: String,
}

fn contributions(root: &Path, kind: Kind) -> Vec<(Entry, PathBuf)> {
    let Some(package) =
        local(root, root, "package.json").and_then(|p| settings::read(&p, Value::Null).ok())
    else {
        return vec![];
    };
    let key = match kind {
        Kind::File => "iconThemes",
        Kind::Product => "productIconThemes",
    };
    let Some(entries) = package["contributes"][key].as_array() else {
        return vec![];
    };
    let messages = local(root, root, "package.nls.json")
        .and_then(|file| settings::read(&file, Value::Null).ok())
        .unwrap_or_default();
    entries
        .iter()
        .take(128)
        .filter_map(|item| {
            let id = item["id"].as_str()?.trim();
            let path = local(root, root, item["path"].as_str()?)?;
            if id.is_empty() || (kind == Kind::Product && id == DEFAULT_PRODUCT) || !path.is_file()
            {
                return None;
            }
            let label = item["label"]
                .as_str()
                .filter(|label| !label.is_empty())
                .unwrap_or(id);
            let label = label
                .strip_prefix('%')
                .and_then(|key| key.strip_suffix('%'))
                .and_then(|key| {
                    messages[key]
                        .as_str()
                        .or_else(|| messages[key]["message"].as_str())
                })
                .unwrap_or(label);
            let detail = if label == id { "" } else { id }.to_owned();
            Some((
                Entry {
                    id: Some(id.to_owned()),
                    label: label.to_owned(),
                    detail,
                },
                path,
            ))
        })
        .collect()
}

#[derive(Default)]
pub(super) struct FileIcons {
    selected: Option<String>,
    roots: Vec<PathBuf>,
    hidden: bool,
    theme: Option<Theme>,
    loading: Option<Task<()>>,
}

impl Workbench {
    /// The folders of all extensions with icons. Those of Code - OSS are
    /// there without an extension host too.
    fn icon_roots(&self, kind: Kind) -> Vec<PathBuf> {
        let mut roots = if kind == Kind::File {
            bundled()
        } else {
            vec![]
        };
        if let Some(host) = &self.host {
            roots.extend(host.extension_roots.iter().cloned());
        }
        roots
    }

    pub(super) fn pick_icon_theme(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = match kind {
            Kind::Product => vec![Entry {
                id: Some(DEFAULT_PRODUCT.into()),
                label: DEFAULT_PRODUCT.into(),
                detail: String::new(),
            }],
            Kind::File => vec![
                Entry {
                    id: None,
                    label: "None".into(),
                    detail: "Disable File Icons".into(),
                },
                Entry {
                    id: Some(SIMPLE.into()),
                    label: "Simple (Code GPUI)".into(),
                    detail: "Icons for a few kinds of files".into(),
                },
            ],
        };
        self.pick_icons_from(kind, self.icon_roots(kind), items, window, cx);
    }

    /// Open the list with the themes of one extension.
    pub(super) fn pick_icon_theme_of(
        &mut self,
        kind: Kind,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.local_info(id).map(|ext| ext.root);
        let host = self.host.as_ref();
        let root = root.and_then(|root| host?.extension_roots.get(root).cloned());
        self.pick_icons_from(kind, root.into_iter().collect(), vec![], window, cx);
    }

    fn pick_icons_from(
        &mut self,
        kind: Kind,
        roots: Vec<PathBuf>,
        items: Vec<Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = items.len().min(1);
        let load = cx.background_spawn(async move {
            let mut seen = std::collections::BTreeSet::new();
            let entries: Vec<_> = roots
                .iter()
                .filter_map(|root| root.canonicalize().ok())
                .flat_map(|root| contributions(&root, kind))
                .filter_map(|(entry, _)| seen.insert(entry.id.clone()).then_some(entry))
                .collect();
            entries
        });
        let task = cx.spawn(async move |this, cx| {
            let entries = load.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(Picker::IconThemes { items, .. }) = &mut app.picker {
                    items.extend(entries);
                    // "None" and the usual product icons stay at the top.
                    items[first..].sort_by_cached_key(|item| item.label.to_lowercase());
                    app.filter(cx);
                }
            });
        });
        self.pick(
            Picker::IconThemes {
                kind,
                items,
                _load: task,
            },
            window,
            cx,
        );
    }

    /// The icon theme of the settings. No theme hides the icons of files.
    fn icon_theme(&self, kind: Kind) -> Option<&str> {
        let get = |key| {
            let workspace = self.settings.workspace.get(key);
            workspace.or_else(|| self.settings.user.get(key))
        };
        match kind {
            Kind::File => match get(SETTING) {
                Some(Value::Null) => None,
                Some(Value::String(id)) => Some(id),
                _ => Some(DEFAULT),
            },
            Kind::Product => get(PRODUCT_SETTING)
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .or(Some(DEFAULT_PRODUCT)),
        }
    }

    /// The icon theme that is shown, which may be a preview.
    fn active_icon_theme(&self, kind: Kind) -> Option<&str> {
        match &self.icon_preview {
            Some((shown, id)) if *shown == kind => id.as_deref(),
            _ => self.icon_theme(kind),
        }
    }

    pub(super) fn active_file_icons(&self) -> Option<&str> {
        self.active_icon_theme(Kind::File)
    }

    /// The row to start at.
    pub(super) fn current_icons(&self, kind: Kind, items: &[Entry]) -> Option<usize> {
        let id = self.icon_theme(kind);
        items.iter().position(|item| item.id.as_deref() == id)
    }

    pub(super) fn choose_icons(
        &mut self,
        kind: Kind,
        entry: Option<&Entry>,
        cx: &mut Context<Self>,
    ) {
        let key = match kind {
            Kind::File => SETTING,
            Kind::Product => PRODUCT_SETTING,
        };
        if let Some(entry) = entry {
            self.save_theme(key, json!(entry.id), cx);
        }
        self.end_theme_preview(cx);
    }

    pub(super) fn refresh_file_icons(&mut self, cx: &mut Context<Self>) {
        self.refresh_product_icons(cx);
        self.file_icons.hidden = self.active_file_icons().is_none();
        let selected = self.active_file_icons().filter(|id| *id != SIMPLE);
        let selected = selected.map(str::to_owned);
        let roots = self.icon_roots(Kind::File);
        let icons = &mut self.file_icons;
        if icons.selected == selected && (selected.is_none() || icons.roots == roots) {
            return;
        }
        // Dropping the task on host shutdown or a new selection also prevents
        // stale results from replacing the new theme.
        icons.loading = None;
        icons.selected = selected;
        icons.roots = roots.clone();
        let Some(id) = icons.selected.clone() else {
            icons.theme = None;
            cx.notify();
            return;
        };
        let task = cx.background_spawn(async move {
            let load = |id: &str| roots.iter().find_map(|root| Theme::load(root, id));
            // An extension with the theme may be gone, or not there yet.
            let mut theme = load(&id).or_else(|| load(DEFAULT))?;
            theme.languages = languages::load(&roots, &theme.rules);
            Some(theme)
        });
        // The icons of before stay until the new ones are there.
        icons.loading = Some(cx.spawn(async move |this, cx| {
            let theme = task.await;
            let _ = this.update(cx, |app, cx| {
                app.file_icons.theme = theme;
                app.file_icons.loading = None;
                cx.notify();
            });
        }));
    }
}

impl FileIcons {
    #[cfg(feature = "smoke")]
    pub(super) fn is_ready(&self) -> bool {
        self.loading.is_none()
    }

    /// Icons of the theme that could not be read.
    #[cfg(feature = "smoke")]
    pub(super) fn missing(&self) -> Vec<&String> {
        let Some(theme) = &self.theme else {
            return vec![];
        };
        let all = theme.rules["iconDefinitions"].as_object().unwrap().keys();
        all.filter(|key| !theme.icons.contains_key(*key)).collect()
    }

    pub(super) fn has_file(&self, path: &Path) -> bool {
        self.theme
            .as_ref()
            .and_then(|theme| theme.file(path, document::language(path), "dark"))
            .is_some()
    }

    pub(super) fn file(&self, path: &Path, language: &str, cx: &App) -> AnyElement {
        if self.hidden {
            return gpui::div().into_any_element();
        }
        let Some(theme) = &self.theme else {
            return match self.loading {
                Some(_) => space().into_any_element(),
                None => view::default_file_icon(path).into_any_element(),
            };
        };
        theme
            .file(path, language, &cx.global::<theme::Active>().kind)
            .map_or_else(space, |art| art.element(cx))
            .into_any_element()
    }

    pub(super) fn folder(&self, path: &Path, root: bool, expanded: bool, cx: &App) -> Option<Div> {
        let theme = self.theme.as_ref().filter(|_| !self.hidden)?;
        theme
            .folder(path, root, expanded, &cx.global::<theme::Active>().kind)
            .map(|art| art.element(cx))
    }
}

fn space() -> Div {
    gpui::div().relative().size(px(16.)).flex_shrink_0()
}

/// An image, and a shape above it in the color of the text.
#[derive(Clone, Default)]
struct Art {
    image: Option<Arc<Image>>,
    mask: Option<Arc<Vec<u8>>>,
}

impl Art {
    fn element(&self, cx: &App) -> Div {
        let image = |image: &Arc<Image>| img(image.clone()).absolute().size_full();
        let mask = |shape: &Arc<Vec<u8>>| {
            let color = theme::palette(cx).text;
            view::icon(shape, 16., color).absolute().size_full()
        };
        space()
            .children(self.image.as_ref().map(image))
            .children(self.mask.as_ref().map(mask))
    }
}

struct Theme {
    rules: Value,
    icons: BTreeMap<String, Art>,
    light_glyphs: BTreeMap<String, Art>,
    languages: languages::Languages,
}

fn local(root: &Path, dir: &Path, relative: &str) -> Option<PathBuf> {
    if relative.contains(':') || Path::new(relative).is_absolute() {
        return None;
    }
    let file = dir.join(relative).canonicalize().ok()?;
    file.starts_with(root).then_some(file)
}

impl Theme {
    fn load(root: &Path, id: &str) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        let (_, path) = contributions(&root, Kind::File)
            .into_iter()
            .find(|(entry, _)| entry.id.as_deref() == Some(id))?;
        let rules = settings::read(&path, Value::Null).ok()?;
        let definitions = rules["iconDefinitions"].as_object()?;
        let mut icons = BTreeMap::new();
        let mut budget = 12 * 1024 * 1024;
        let mut images = BTreeMap::new();
        let mut masks = BTreeMap::new();
        let shapes = rules["usesCurrentColor"] == true;
        for (key, value) in definitions.iter().take(2048) {
            if budget == 0 {
                break;
            }
            let find = |field: &str| local(&root, path.parent()?, value[field].as_str()?);
            let [image, mask] = match shapes {
                true => [None, find("iconPath").or_else(|| find("iconMaskPath"))],
                false => ["iconPath", "iconMaskPath"].map(find),
            };
            let image = image.and_then(|file| {
                let load = |path: &PathBuf| read_icon(path, &mut budget);
                images.entry(file).or_insert_with_key(load).clone()
            });
            let mask = mask.and_then(|file| {
                let load = |path: &PathBuf| read_mask(path, &mut budget);
                masks.entry(file).or_insert_with_key(load).clone()
            });
            if image.is_some() || mask.is_some() {
                icons.insert(key.clone(), Art { image, mask });
            }
        }
        let mut glyphs = BTreeMap::new();
        let light = font::load(&root, path.parent()?, &rules, &mut budget, &mut glyphs);
        let art = |(key, image)| {
            let image = Some(image);
            (key, Art { image, mask: None })
        };
        icons.extend(glyphs.into_iter().map(art));
        let mut theme = Self::new(rules, icons);
        theme.light_glyphs = light.into_iter().map(art).collect();
        Some(theme)
    }

    fn new(mut rules: Value, icons: BTreeMap<String, Art>) -> Self {
        for variant in [None, Some("light"), Some("highContrast")] {
            let section = match variant {
                Some(key) => rules.get_mut(key),
                None => Some(&mut rules),
            };
            let Some(section) = section else {
                continue;
            };
            for key in [
                "languageIds",
                "fileNames",
                "fileExtensions",
                "folderNames",
                "folderNamesExpanded",
                "rootFolderNames",
                "rootFolderNamesExpanded",
            ] {
                if let Some(entries) = section.get_mut(key).and_then(Value::as_object_mut) {
                    *entries = std::mem::take(entries)
                        .into_iter()
                        .map(|(key, value)| (key.to_lowercase(), value))
                        .collect();
                }
            }
        }
        Self {
            rules,
            icons,
            light_glyphs: BTreeMap::new(),
            languages: BTreeMap::new(),
        }
    }

    fn lookup(&self, kind: &str, field: &str, key: Option<&str>) -> Option<&Art> {
        let find = |section: &Value| {
            let rule = section.get(field)?;
            let id = match key {
                Some(key) => rule.get(key)?,
                None => rule,
            };
            let id = id.as_str()?;
            if matches!(kind, "light" | "hcLight")
                && let Some(image) = self.light_glyphs.get(id)
            {
                return Some(image);
            }
            self.icons.get(id)
        };
        let variant = match kind {
            "light" => Some("light"),
            "hcDark" | "hcLight" => Some("highContrast"),
            _ => None,
        };
        variant
            .and_then(|v| self.rules.get(v))
            .and_then(find)
            .or_else(|| find(&self.rules))
    }

    fn named(&self, kind: &str, field: &str, path: &Path, key: &str) -> Option<&Art> {
        if let Some(parent) = path.parent().and_then(Path::file_name) {
            let qualified = format!("{}/{}", parent.to_string_lossy().to_lowercase(), key);
            if let Some(icon) = self.lookup(kind, field, Some(&qualified)) {
                return Some(icon);
            }
        }
        self.lookup(kind, field, Some(key))
    }

    fn file(&self, path: &Path, language: &str, kind: &str) -> Option<&Art> {
        let name = name(path).to_lowercase();
        let language = language.to_lowercase();
        let dark = !matches!(kind, "light" | "hcLight");
        self.named(kind, "fileNames", path, &name)
            .or_else(|| {
                name.match_indices('.').find_map(|(index, _)| {
                    self.named(kind, "fileExtensions", path, &name[index + 1..])
                })
            })
            .or_else(|| self.lookup(kind, "languageIds", Some(&language)))
            .or_else(|| Some(&self.languages.get(&language)?[usize::from(dark)]))
            .or_else(|| self.lookup(kind, "file", None))
    }

    fn folder(&self, path: &Path, root: bool, expanded: bool, kind: &str) -> Option<&Art> {
        let name = name(path).to_lowercase();
        let fields = [
            (root && expanded, "rootFolderNamesExpanded"),
            (root, "rootFolderNames"),
            (expanded, "folderNamesExpanded"),
            (true, "folderNames"),
        ];
        fields
            .into_iter()
            .filter(|(enabled, _)| *enabled)
            .find_map(|(_, field)| self.named(kind, field, path, &name))
            .or_else(|| {
                [
                    (root && expanded, "rootFolderExpanded"),
                    (root, "rootFolder"),
                    (expanded, "folderExpanded"),
                    (true, "folder"),
                ]
                .into_iter()
                .filter(|(enabled, _)| *enabled)
                .find_map(|(_, field)| self.lookup(kind, field, None))
            })
    }
}

fn read_asset(path: &Path, max: usize, budget: &mut usize) -> Option<Vec<u8>> {
    let limit = (*budget).min(max);
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    *budget = budget.saturating_sub(bytes.len());
    if bytes.len() > limit {
        return None;
    }
    Some(bytes)
}

fn read_icon(path: &Path, budget: &mut usize) -> Option<Arc<Image>> {
    let bytes = read_asset(path, 64 * 1024, budget)?;
    let pixmap = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "svg" => raster_svg(&bytes)?,
        "png" => {
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")
                || bytes
                    .get(16..24)?
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|v| !(1..=128).contains(&u32::from_be_bytes(*v)))
            {
                return None;
            }
            tiny_skia::Pixmap::decode_png(&bytes).ok()?
        }
        _ => return None,
    };
    png(pixmap)
}

/// A shape that is painted in one color. It must be as simple as an image.
fn read_mask(path: &Path, budget: &mut usize) -> Option<Arc<Vec<u8>>> {
    let bytes = read_asset(path, 64 * 1024, budget)?;
    raster_svg(&bytes)?;
    Some(Arc::new(bytes))
}

fn png(pixmap: tiny_skia::Pixmap) -> Option<Arc<Image>> {
    let png = pixmap.encode_png().ok()?;
    Some(Arc::new(Image::from_bytes(gpui::ImageFormat::Png, png)))
}

// Only simple vector artwork. Reject DTDs, references, filters, nested images
// and recursive groups before rasterizing into a fixed 2x icon surface.
fn raster_svg(bytes: &[u8]) -> Option<tiny_skia::Pixmap> {
    use usvg::roxmltree::{Document, ParsingOptions};
    let xml = Document::parse_with_options(
        std::str::from_utf8(bytes).ok()?,
        ParsingOptions {
            nodes_limit: 768,
            ..Default::default()
        },
    )
    .ok()?;
    for node in xml.descendants().filter(|n| n.is_element()) {
        if !matches!(
            node.tag_name().name(),
            "svg"
                | "g"
                | "defs"
                | "clipPath"
                | "mask"
                | "style"
                | "title"
                | "desc"
                | "path"
                | "circle"
                | "ellipse"
                | "rect"
                | "line"
                | "polyline"
                | "polygon"
                | "linearGradient"
                | "radialGradient"
                | "stop"
        ) || node.ancestors().count() > 24
            || node.attributes().any(|a| a.name() == "href")
        {
            return None;
        }
    }
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&xml, &options).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(32, 32)?;
    let size = tree.size();
    let scale = 32. / size.width().max(size.height());
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(
        (32. - size.width() * scale) / 2.,
        (32. - size.height() * scale) / 2.,
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn rules(data: Value) -> Theme {
        let icons = ["one", "two", "three", "four", "five"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| {
                let image = Image::from_bytes(gpui::ImageFormat::Png, vec![i as u8]);
                let image = Some(Arc::new(image));
                (id.to_string(), Art { image, mask: None })
            })
            .collect();
        Theme::new(data, icons)
    }

    fn same(one: Option<&Art>, other: &Art) -> bool {
        let image = |art: &Art| art.image.as_ref().map(Arc::as_ptr);
        one.is_some_and(|one| image(one) == image(other))
    }

    #[test]
    fn names_then_longest_suffix_then_language_then_file() {
        let theme = rules(json!({
            "fileNames":{"Main.D.ts":"one", "src/main.d.ts":"two"},
            "fileExtensions":{"d.ts":"three", "ts":"four", "src/ts":"one"},
            "languageIds":{"TypeScript":"five"},
            "file":"two",
            "light":{"fileExtensions":{"d.ts":"four"}},
            "highContrast":{"file":"one"}
        }));
        for (path, language, kind, expected) in [
            ("SRC/Main.D.TS", "typescript", "dark", "two"),
            ("lib/main.d.ts", "typescript", "dark", "one"),
            ("lib/foo.d.ts", "typescript", "dark", "three"),
            ("lib/foo.d.ts", "typescript", "light", "four"),
            ("src/foo.ts", "typescript", "light", "one"),
            ("lib/foo.ts", "typescript", "dark", "four"),
            ("untitled", "typescript", "dark", "five"),
            ("untitled", "unknown", "light", "two"),
            ("untitled", "unknown", "hcDark", "one"),
        ] {
            assert!(
                same(
                    theme.file(Path::new(path), language, kind),
                    &theme.icons[expected]
                ),
                "{path}"
            );
        }
    }

    #[test]
    fn named_root_and_expanded_folders_fall_back_to_generic_icons() {
        let theme = rules(json!({
            "rootFolderNamesExpanded":{"Project":"one"},
            "rootFolder":"two",
            "folderNames":{"src":"three"},
            "folderNamesExpanded":{"app/src":"four"},
            "folderExpanded":"five",
            "folder":"one"
        }));
        for (path, root, expanded, expected) in [
            ("project", true, true, "one"),
            ("project", true, false, "two"),
            ("app/src", false, true, "four"),
            ("app/src", false, false, "three"),
            ("tests", false, true, "five"),
            ("tests", false, false, "one"),
        ] {
            assert!(
                same(
                    theme.folder(Path::new(path), root, expanded, "dark"),
                    &theme.icons[expected]
                ),
                "{path}"
            );
        }
    }

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="#ee1122" d="M0 0 H16 V16 H0Z"/></svg>"##;

    #[test]
    fn jsonc_theme_resolves_relative_assets_and_rejects_escapes() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("extension");
        fs::create_dir_all(root.join("themes")).unwrap();
        fs::write(
            root.join("package.json"),
            r#"{"contributes":{"iconThemes":[{"id":"sample","path":"themes/icons.json"}]}}"#,
        )
        .unwrap();
        fs::write(
            root.join("themes/icons.json"),
            r#"{
            // Local extension assets
            "iconDefinitions":{
                "svg":{"iconPath":"../icon.svg"},
                "png":{"iconPath":"../icon.png"},
                "dup":{"iconPath":"../icon.svg"},
                "escape":{"iconPath":"../../outside.svg"},
                "link":{"iconPath":"../link.svg"},
                "network":{"iconPath":"https://example.com/remote.png"},
                "huge":{"iconPath":"../large.svg"},
                "invalid":{"iconPath":"../broken.png"},
            },
            "file":"svg",
            "folder":"png",
        }"#,
        )
        .unwrap();
        fs::write(root.join("icon.svg"), SVG).unwrap();
        fs::write(
            root.join("icon.png"),
            tiny_skia::Pixmap::new(16, 16)
                .unwrap()
                .encode_png()
                .unwrap(),
        )
        .unwrap();
        fs::write(root.join("broken.png"), b"not a png").unwrap();
        fs::write(
            root.join("large.svg"),
            format!("{SVG}{}", " ".repeat(65_536)),
        )
        .unwrap();
        fs::write(tmp.path().join("outside.svg"), SVG).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(tmp.path().join("outside.svg"), root.join("link.svg")).unwrap();
        assert!(Theme::load(&root, "wrong").is_none());
        let theme = Theme::load(&root, "sample").unwrap();
        assert_eq!(theme.icons.len(), 3);
        assert!(same(theme.icons.get("svg"), &theme.icons["dup"]));
        let pixels = |id: &str| {
            let image = theme.icons[id].image.as_ref().unwrap();
            tiny_skia::Pixmap::decode_png(image.bytes()).unwrap()
        };
        let svg = pixels("svg");
        assert_eq!((svg.width(), svg.height()), (32, 32));
        assert_eq!(&svg.data()[..4], &[0xee, 0x11, 0x22, 0xff]);
        assert_eq!(pixels("png").width(), 16);
        let oversized = root.join("oversized.png");
        fs::write(
            &oversized,
            tiny_skia::Pixmap::new(129, 16)
                .unwrap()
                .encode_png()
                .unwrap(),
        )
        .unwrap();
        let mut budget = 65_536;
        assert!(read_icon(&oversized, &mut budget).is_none());
        let mut budget = SVG.len() - 1;
        assert!(read_icon(&root.join("icon.svg"), &mut budget).is_none());
    }

    #[test]
    fn svg_rejects_unsafe_or_recursive_content() {
        for element in [
            r#"<image href="file:///tmp/data"/>"#,
            r##"<use href="#x"/>"##,
            "<script/>",
            "<filter/>",
            "<foreignObject/>",
        ] {
            let svg = SVG.replace("</svg>", &format!("{element}</svg>"));
            assert!(raster_svg(svg.as_bytes()).is_none());
        }
        assert!(raster_svg(format!("<!DOCTYPE svg>{SVG}").as_bytes()).is_none());
    }
}
