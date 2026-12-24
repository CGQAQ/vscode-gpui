//! The icons that extensions bring for their languages. They are for files
//! that the chosen theme has no icon for.
use super::*;

/// The bright and the dark icon of each language.
pub(super) type Languages = BTreeMap<String, [Art; 2]>;

/// A theme can say whether it wants them. Others do if they know some files.
fn wanted(rules: &Value) -> bool {
    let knows = |section: &Value| {
        ["languageIds", "fileNames", "fileExtensions"]
            .iter()
            .any(|key| {
                section[key]
                    .as_object()
                    .is_some_and(|list| !list.is_empty())
            })
    };
    rules["showLanguageModeIcons"]
        .as_bool()
        .unwrap_or_else(|| knows(rules) || knows(&rules["light"]) || knows(&rules["highContrast"]))
}

pub(super) fn load(roots: &[PathBuf], rules: &Value) -> Languages {
    let mut result = Languages::new();
    if !wanted(rules) {
        return result;
    }
    let mut budget = 4 * 1024 * 1024;
    for root in roots.iter().filter_map(|root| root.canonicalize().ok()) {
        let Some(package) = local(&root, &root, "package.json")
            .and_then(|path| settings::read(&path, Value::Null).ok())
        else {
            continue;
        };
        let entries = package["contributes"]["languages"].as_array();
        for entry in entries.into_iter().flatten().take(256) {
            let Some(id) = entry["id"].as_str().map(str::to_lowercase) else {
                continue;
            };
            let mut read = |key: &str| {
                let path = local(&root, &root, entry["icon"][key].as_str()?)?;
                let image = Some(read_icon(&path, &mut budget)?);
                Some(Art { image, mask: None })
            };
            // The first one that an extension names counts.
            if !result.contains_key(&id)
                && let (Some(light), Some(dark)) = (read("light"), read("dark"))
            {
                result.insert(id, [light, dark]);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn icons_of_languages_stand_in_for_those_that_a_theme_lacks() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("birds");
        fs::create_dir(&root).unwrap();
        for (name, color) in [("light.svg", "#111111"), ("dark.svg", "#eeeeee")] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="{color}"/></svg>"#
            );
            fs::write(root.join(name), svg).unwrap();
        }
        let icon = json!({ "light": "./light.svg", "dark": "./dark.svg" });
        let package = json!({ "contributes": { "languages": [
            { "id": "Bird", "icon": icon }, { "id": "rust", "icon": icon }, { "id": "egg", "icon": { "light": "./light.svg" } },
        ] } });
        fs::write(root.join("package.json"), package.to_string()).unwrap();
        let roots = [root];
        let own = Art {
            image: Some(Arc::new(Image::from_bytes(gpui::ImageFormat::Png, vec![1]))),
            mask: None,
        };
        let with = |rules: Value| {
            let icons = BTreeMap::from([("own".to_owned(), own.clone())]);
            let mut theme = Theme::new(rules, icons);
            theme.languages = load(&roots, &theme.rules);
            theme
        };
        let color = |theme: &Theme, name: &str, language: &str, kind: &str| {
            let image = theme
                .file(Path::new(name), language, kind)?
                .image
                .as_ref()?;
            let pixels = tiny_skia::Pixmap::decode_png(image.bytes()).ok()?;
            Some(pixels.data()[0])
        };
        let theme = with(json!({ "file": "own", "languageIds": { "rust": "own" } }));
        assert_eq!(color(&theme, "a.bird", "bird", "light"), Some(0x11));
        assert_eq!(color(&theme, "a.bird", "Bird", "hcDark"), Some(0xee));
        // The icons of the theme come first. An icon needs both colors.
        for (name, language) in [("a.rs", "rust"), ("a.egg", "egg")] {
            let found = theme.file(Path::new(name), language, "dark").unwrap();
            assert!(Arc::ptr_eq(
                found.image.as_ref().unwrap(),
                own.image.as_ref().unwrap()
            ));
        }
        // Some themes are simple on purpose.
        assert!(with(json!({ "file": "own" })).languages.is_empty());
        assert!(
            !with(json!({ "file": "own", "showLanguageModeIcons": true }))
                .languages
                .is_empty()
        );
        let rules = json!({ "fileNames": { "a": "own" }, "showLanguageModeIcons": false });
        assert!(with(rules).languages.is_empty());
    }
}
