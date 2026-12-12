//! A product icon is a named, monochrome font outline. Convert to local SVG
//! geometry once and let GPUI apply the current foreground color at paint time.
use super::*;

type Glyphs = BTreeMap<String, Arc<Vec<u8>>>;

#[derive(Default)]
pub(in crate::workbench) struct ProductIcons {
    selected: Option<String>,
    loading: Option<Task<()>>,
    glyphs: Glyphs,
}

impl ProductIcons {
    pub(in crate::workbench) fn lookup(&self, id: &str) -> Option<&[u8]> {
        self.glyphs.get(id).map(|v| v.as_slice())
    }

    pub(in crate::workbench) fn get<'a>(&'a self, id: &str, default: &'a [u8]) -> &'a [u8] {
        self.lookup(id).unwrap_or(default)
    }
}

impl Workbench {
    pub(super) fn refresh_product_icons(&mut self, cx: &mut Context<Self>) {
        let selected = self
            .active_icon_theme(Kind::Product)
            .filter(|id| *id != DEFAULT_PRODUCT && self.host.is_some())
            .map(str::to_owned);
        if self.product_icons.selected == selected {
            return;
        }
        // Cancelling the UI task prevents a slow load replacing a newer theme.
        self.product_icons = ProductIcons {
            selected,
            ..Default::default()
        };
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
