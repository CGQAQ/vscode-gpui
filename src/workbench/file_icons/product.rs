//! A product icon is a named, monochrome font outline. Convert to local SVG
//! geometry once and let GPUI apply the current foreground color at paint time.
use super::*;

type Glyphs = BTreeMap<String, Arc<Vec<u8>>>;

#[derive(Default)]
pub(in crate::workbench) struct ProductIcons {
    contributions: Contributions,
    registration: Option<Task<()>>,
    selected: Option<String>,
    loading: Option<Task<()>>,
    glyphs: Glyphs,
}

impl ProductIcons {
    pub(in crate::workbench) fn glyph(
        &self,
        id: Option<&str>,
        fallback: Option<char>,
    ) -> Option<Vec<u8>> {
        id.and_then(|name| self.lookup(name))
            .map(<[u8]>::to_vec)
            .or_else(|| fallback.and_then(icons::codicon))
    }

    pub(in crate::workbench) fn command(&self, id: &str) -> Option<&[Arc<Image>; 2]> {
        self.contributions.commands.get(id)
    }

    pub(in crate::workbench) fn lookup(&self, id: &str) -> Option<&[u8]> {
        let mut name = id;
        for _ in 0..32 {
            if let Some(svg) = self
                .glyphs
                .get(name)
                .or_else(|| self.contributions.glyphs.get(name))
            {
                return Some(svg.as_slice());
            }
            name = self.contributions.aliases.get(name)?;
        }
        None
    }

    pub(in crate::workbench) fn get<'a>(&'a self, id: &str, default: &'a [u8]) -> &'a [u8] {
        self.lookup(id).unwrap_or(default)
    }
}

impl Workbench {
    pub(super) fn refresh_product_icons(&mut self, cx: &mut Context<Self>) {
        if self
            .host
            .as_ref()
            .is_none_or(|host| host.extension_roots.is_empty())
        {
            self.product_icons = ProductIcons::default();
            return;
        }
        let selected = self
            .active_icon_theme(Kind::Product)
            .filter(|id| *id != DEFAULT_PRODUCT)
            .map(str::to_owned);
        if self.product_icons.selected == selected {
            return;
        }
        // Cancelling the UI task prevents a slow load replacing a newer theme.
        self.product_icons.loading = None;
        self.product_icons.glyphs.clear();
        self.product_icons.selected = selected;
        if let (Some(host), Some(id)) = (&self.host, self.product_icons.selected.clone()) {
            let roots = host.extension_roots.clone();
            let task =
                cx.background_spawn(async move { roots.iter().find_map(|root| load(root, &id)) });
            self.product_icons.loading = Some(cx.spawn(async move |this, cx| {
                let glyphs = task.await.unwrap_or_default();
                let _ = this.update(cx, |app, cx| {
                    app.product_icons.glyphs = glyphs;
                    cx.notify();
                });
            }));
        }
    }
}

#[derive(Default)]
struct Contributions {
    commands: BTreeMap<String, [Arc<Image>; 2]>,
    aliases: BTreeMap<String, String>,
    glyphs: Glyphs,
}

impl Workbench {
    pub(in crate::workbench) fn register_icons(
        &mut self,
        items: Vec<host::ContributedIcon>,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else {
            return;
        };
        self.product_icons.registration = None;
        self.product_icons.contributions = Contributions::default();
        if items.is_empty() {
            return;
        }
        let roots = host.extension_roots.clone();
        let task = cx.background_spawn(async move { contributed(&roots, items) });
        self.product_icons.registration = Some(cx.spawn(async move |this, cx| {
            let icons = task.await;
            let _ = this.update(cx, |app, cx| {
                app.product_icons.contributions = icons;
                cx.notify();
            });
        }));
    }
}

// Resolve only against the original launch roots. Never accept an absolute
// font location from the extension host. Decode each face and glyph once.
fn contributed(roots: &[PathBuf], items: Vec<host::ContributedIcon>) -> Contributions {
    use host::ContributedIcon;
    let mut result = Contributions::default();
    let mut groups = BTreeMap::new();
    let mut image_budget = 4 * 1024 * 1024;
    let mut images = BTreeMap::new();
    for item in items.into_iter().take(2048) {
        match item {
            ContributedIcon::Command {
                id,
                root,
                light,
                dark,
            } if images.len() < 256 => {
                let Some(root) = roots.get(root).and_then(|p| p.canonicalize().ok()) else {
                    continue;
                };
                let mut load = |relative: &str| {
                    let path = local(&root, &root, relative)?;
                    images
                        .entry(path.clone())
                        .or_insert_with(|| read_icon(&path, &mut image_budget))
                        .clone()
                };
                if let (Some(light), Some(dark)) = (load(&light), load(&dark)) {
                    result.commands.insert(id, [light, dark]);
                }
            }
            ContributedIcon::Alias { id, alias } if valid_name(&id) && valid_name(&alias) => {
                result.aliases.insert(id, alias);
            }
            ContributedIcon::Font {
                id,
                root,
                path,
                character,
            } if valid_name(&id) => {
                if let Some(ch) = font::character(&character) {
                    groups
                        .entry((root, path))
                        .or_insert_with(Vec::new)
                        .push((id, ch));
                }
            }
            _ => {}
        }
    }
    let mut budget = 12 * 1024 * 1024;
    let mut svg_budget: usize = 8 * 1024 * 1024;
    for ((index, path), entries) in groups.into_iter().take(64) {
        let Some(root) = roots.get(index).and_then(|p| p.canonicalize().ok()) else {
            continue;
        };
        let font = json!({"id":"custom","src":[{"path":path}]});
        font::visit(&root, &root, &[font], &mut budget, |_, _, _, face| {
            let mut cache = BTreeMap::new();
            for (id, ch) in &entries {
                if let Some(svg) = cache.entry(*ch).or_insert_with(|| {
                    let svg = icons::glyph(face, *ch)?;
                    svg_budget = svg_budget.checked_sub(svg.len())?;
                    Some(Arc::new(svg))
                }) {
                    result.glyphs.insert(id.clone(), svg.clone());
                }
            }
        });
    }
    result
}

fn valid_name(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn load(root: &Path, id: &str) -> Option<Glyphs> {
    let root = root.canonicalize().ok()?;
    let (_, path) = contributions(&root, Kind::Product)
        .into_iter()
        .find(|(entry, _)| entry.id.as_deref() == Some(id))?;
    let rules = settings::read(&path, Value::Null).ok()?;
    let definitions = rules["iconDefinitions"].as_object()?;
    let fonts = rules["fonts"].as_array()?;
    let mut glyphs = Glyphs::new();
    let mut font_budget = 12 * 1024 * 1024;
    let mut svg_budget: usize = 8 * 1024 * 1024;
    font::visit(
        &root,
        path.parent()?,
        fonts,
        &mut font_budget,
        |index, id, _, face| {
            if !valid_name(id) {
                return;
            }
            let mut cache = BTreeMap::new();
            for (name, definition) in definitions.iter().take(2048) {
                if svg_budget == 0 {
                    break;
                }
                let matches_font = match definition.get("fontId") {
                    None => index == 0,
                    Some(value) => value.as_str() == Some(id),
                };
                if !matches_font || !valid_name(name) || glyphs.contains_key(name) {
                    continue;
                }
                let Some(ch) = definition["fontCharacter"]
                    .as_str()
                    .and_then(font::character)
                else {
                    continue;
                };
                if let Some(svg) = cache.entry(ch).or_insert_with(|| {
                    let svg = icons::glyph(face, ch)?;
                    svg_budget = svg_budget.checked_sub(svg.len())?;
                    Some(Arc::new(svg))
                }) {
                    glyphs.insert(name.clone(), svg.clone());
                }
            }
        },
    );
    Some(glyphs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_artwork_stays_inside_its_extension_and_reuses_images() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ext");
        fs::create_dir(&root).unwrap();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="7"/></svg>"#;
        fs::write(root.join("ok.svg"), svg).unwrap();
        fs::write(tmp.path().join("outside.svg"), svg).unwrap();
        let image = |id: &str, dark: &str| host::ContributedIcon::Command {
            id: id.into(),
            root: 0,
            light: "ok.svg".into(),
            dark: dark.into(),
        };
        let icons = contributed(
            &[root],
            vec![image("good", "./ok.svg"), image("bad", "../outside.svg")],
        );
        assert_eq!(icons.commands.len(), 1);
        let [light, dark] = &icons.commands["good"];
        assert!(Arc::ptr_eq(light, dark));
    }

    #[test]
    fn alias_chain_obeys_product_overrides_and_scoped_font_paths() {
        use host::ContributedIcon::*;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ext");
        fs::create_dir(&root).unwrap();
        let font = include_bytes!("../../../assets/codicons/codicon.ttf");
        fs::write(root.join("ok.ttf"), font).unwrap();
        fs::write(tmp.path().join("outside.ttf"), font).unwrap();
        let contributions = contributed(
            &[root],
            vec![
                Font {
                    id: "test-icon".into(),
                    root: 0,
                    path: "ok.ttf".into(),
                    character: r"\ea60".into(),
                },
                Font {
                    id: "test-invalid".into(),
                    root: 0,
                    path: "../outside.ttf".into(),
                    character: r"\ea60".into(),
                },
                Alias {
                    id: "test-alias".into(),
                    alias: "test-icon".into(),
                },
                Alias {
                    id: "test-cycle".into(),
                    alias: "test-cycle".into(),
                },
            ],
        );
        let mut icons = ProductIcons {
            contributions,
            ..Default::default()
        };
        assert!(icons.lookup("test-cycle").is_none());
        assert!(icons.lookup("test-invalid").is_none());
        assert_eq!(
            icons.lookup("test-alias"),
            icons::codicon('\u{ea60}').as_deref()
        );
        icons
            .glyphs
            .insert("test-icon".into(), Arc::new(icons::ADD.to_vec()));
        assert_eq!(icons.lookup("test-alias"), Some(icons::ADD));
        icons
            .glyphs
            .insert("test-alias".into(), Arc::new(icons::HISTORY.to_vec()));
        assert_eq!(icons.lookup("test-alias"), Some(icons::HISTORY));
    }

    #[test]
    fn localized_themes_with_scoped_fonts_and_default_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("extension");
        let art = root.join("art");
        fs::create_dir_all(&art).unwrap();
        let font = include_bytes!("../../../assets/codicons/codicon.ttf");
        fs::write(root.join("test.ttf"), font).unwrap();
        fs::write(tmp.path().join("outside.ttf"), font).unwrap();
        fs::write(root.join("package.json"),json!({"contributes":{
            "productIconThemes":[{"id":"test","label":"%label%","path":"art/icons.json"},{"id":"Default","path":"art/icons.json"}]
        }}).to_string()).unwrap();
        fs::write(
            root.join("package.nls.json"),
            br#"{"label":{"message":"My icons"}}"#,
        )
        .unwrap();
        fs::write(art.join("icons.json"),json!({
            "fonts":[
                {"id":"base","src":[{"path":"https://invalid.example/font.ttf"},{"path":"../test.ttf"}]},
                {"id":"second","src":[{"path":"../test.ttf"}]},
                {"id":"bad","src":[{"path":"../../outside.ttf"}]}
            ],
            "iconDefinitions":{
                "add":{"fontCharacter":r"\ea60"},
                "alias":{"fontCharacter":"\u{ea60}"},
                "search":{"fontId":"second","fontCharacter":r"\ea82"},
                "malformed":{"fontCharacter":"ab"},
                "invalid":{"fontCharacter":r"\110000"},
                "escape":{"fontId":"bad","fontCharacter":r"\ea60"},
                "missing":{"fontId":"unknown","fontCharacter":r"\ea60"}
            }
        }).to_string()).unwrap();
        let entries = contributions(&root.canonicalize().unwrap(), Kind::Product);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0.label, "My icons");
        assert!(contributions(&root.canonicalize().unwrap(), Kind::File).is_empty());
        let icons = ProductIcons {
            glyphs: load(&root, "test").unwrap(),
            ..Default::default()
        };
        assert_eq!(icons.glyphs.len(), 3);
        assert!(Arc::ptr_eq(&icons.glyphs["alias"], &icons.glyphs["add"]));
        assert_eq!(
            icons.lookup("search"),
            icons::codicon('\u{ea82}').as_deref()
        );
        assert_eq!(icons.get("escape", icons::REFRESH), icons::REFRESH);
        assert!(load(&root, "Default").is_none());
    }
}
