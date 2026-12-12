//! Rasterize individual glyphs off-thread. A file icon theme's private fonts
//! never enter the editor's font database or affect text fallback.
use super::{Arc, BTreeMap, Image, Path, Value, local, png, read_asset, tiny_skia, woff::Woff};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
use ttf_parser::{Face, OutlineBuilder};

type Images = BTreeMap<String, Arc<Image>>;
const MAX_FONT: usize = 4 * 1024 * 1024;
const MAX_COMMANDS: usize = 8192;

pub(super) fn character(value: &str) -> Option<char> {
    if let Some(escaped) = value.strip_prefix('\\') {
        let code = escaped.trim_end();
        if code.len() > 6 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return char::from_u32(u32::from_str_radix(code, 16).ok()?);
    }
    let mut chars = value.chars();
    let ch = chars.next()?;
    chars.next().is_none().then_some(ch)
}

fn color(value: &str) -> Option<[u8; 4]> {
    let hex = value.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut result = [255; 4];
    let width = match hex.len() {
        3 | 4 => 1,
        6 | 8 => 2,
        _ => return None,
    };
    for (channel, bytes) in result.iter_mut().zip(hex.as_bytes().chunks(width)) {
        let n = u8::from_str_radix(std::str::from_utf8(bytes).ok()?, 16).ok()?;
        *channel = if width == 1 { n * 17 } else { n };
    }
    Some(result)
}

// The file icon stylesheet uses 13px as its reference text size.
fn size(value: &Value) -> Option<f32> {
    let value = value.as_str()?.trim();
    let pixels = if let Some(percent) = value.strip_suffix('%') {
        percent.parse::<f32>().ok()? * 0.13
    } else if let Some(em) = value.strip_suffix("em") {
        em.parse::<f32>().ok()? * 13.
    } else {
        value.strip_suffix("px")?.parse::<f32>().ok()?
    };
    (pixels.is_finite() && pixels > 0.).then_some(pixels.min(64.))
}

#[derive(Default)]
struct Outline(PathBuilder);
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.0.len() <= MAX_COMMANDS {
            self.0.move_to(x, y);
        }
    }
    fn line_to(&mut self, x: f32, y: f32) {
        if self.0.len() <= MAX_COMMANDS {
            self.0.line_to(x, y);
        }
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if self.0.len() <= MAX_COMMANDS {
            self.0.quad_to(x1, y1, x, y);
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if self.0.len() <= MAX_COMMANDS {
            self.0.cubic_to(x1, y1, x2, y2, x, y);
        }
    }
    fn close(&mut self) {
        if self.0.len() <= MAX_COMMANDS {
            self.0.close();
        }
    }
}

fn draw(face: &Face<'_>, ch: char, pixels: f32, [r, g, b, a]: [u8; 4]) -> Option<Pixmap> {
    let glyph = face.glyph_index(ch)?;
    let mut outline = Outline::default();
    face.outline_glyph(glyph, &mut outline)?;
    if outline.0.len() > MAX_COMMANDS {
        return None;
    }
    let path = outline.0.finish()?;
    let bounds = path.bounds();
    let scale = (2. * pixels / f32::from(face.units_per_em()))
        .min(30. / bounds.width().max(bounds.height()));
    // Font outlines are y-up. Center the visible artwork, not the advance box.
    let x = 16. - (bounds.left() + bounds.right()) * 0.5 * scale;
    let y = 16. + (bounds.top() + bounds.bottom()) * 0.5 * scale;
    let mut surface = Pixmap::new(32, 32)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, a);
    surface.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::from_row(scale, 0., 0., -scale, x, y),
        None,
    );
    Some(surface)
}

// Read at most one valid face per CSS font, trying alternative sources in order.
// Keep the original index so a missing primary face never promotes a fallback.
pub(super) fn visit(
    root: &Path,
    dir: &Path,
    fonts: &[Value],
    budget: &mut usize,
    mut apply: impl FnMut(usize, &str, &Value, &Face<'_>),
) {
    for (index, font) in fonts.iter().take(16).enumerate() {
        let (Some(id), Some(sources)) = (font["id"].as_str(), font["src"].as_array()) else {
            continue;
        };
        for src in sources.iter().take(8) {
            let Some(file) = src["path"].as_str().and_then(|path| local(root, dir, path)) else {
                continue;
            };
            let Some(bytes) = read_asset(&file, MAX_FONT, budget) else {
                continue;
            };
            let compressed;
            let face = if bytes.starts_with(b"wOFF") {
                let Some(woff) = Woff::parse(&bytes, (*budget).min(MAX_FONT)) else {
                    continue;
                };
                *budget -= woff.size();
                compressed = woff;
                compressed.face()
            } else {
                Face::parse(&bytes, 0).ok()
            };
            let Some(face) = face else {
                continue;
            };
            apply(index, id, font, &face);
            break;
        }
    }
}

pub(super) fn load(
    root: &Path,
    dir: &Path,
    rules: &Value,
    budget: &mut usize,
    icons: &mut Images,
) -> Images {
    let mut light = Images::new();
    let (Some(fonts), Some(definitions)) = (
        rules["fonts"].as_array(),
        rules["iconDefinitions"].as_object(),
    ) else {
        return light;
    };
    let default_size = fonts
        .first()
        .and_then(|font| size(&font["size"]))
        .unwrap_or(19.5);
    visit(root, dir, fonts, budget, |index, id, font, face| {
        let default_size = size(&font["size"]).unwrap_or(default_size);
        let mut cache = BTreeMap::new();
        for (key, value) in definitions.iter().take(2048) {
            if value["iconPath"].is_string()
                || value["fontId"]
                    .as_str()
                    .map_or(index != 0, |name| name != id)
            {
                continue;
            }
            let Some(ch) = value["fontCharacter"].as_str().and_then(character) else {
                continue;
            };
            let pixels = size(&value["fontSize"]).unwrap_or(default_size);
            let mut render = |rgba| {
                cache
                    .entry((ch, pixels.to_bits(), rgba))
                    .or_insert_with(|| png(draw(face, ch, pixels, rgba)?))
                    .clone()
            };
            let rgba = value["fontColor"].as_str().and_then(color);
            if let Some(image) = render(rgba.unwrap_or([204, 204, 204, 255])) {
                icons.insert(key.clone(), image);
            }
            if rgba.is_none()
                && let Some(image) = render([59, 59, 59, 255])
            {
                light.insert(key.clone(), image);
            }
        }
    });
    light
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    const FONT: &[u8] = include_bytes!("../../../assets/codicons/codicon.ttf");

    #[test]
    fn glyph_metrics_colors_and_escapes() {
        assert_eq!(character(r"\EBA0 "), Some('\u{eba0}'));
        assert_eq!(character("😀"), Some('😀'));
        for s in [r"\d800", r"\xyz", r"\1234567", "xx", ""] {
            assert_eq!(character(s), None);
        }
        assert_eq!(color("#35a"), Some([51, 85, 170, 255]));
        assert_eq!(color("#FF231266"), Some([255, 35, 18, 102]));
        assert!(color("abcdef").is_none());
        assert_eq!(size(&json!("100%")), Some(13.));
        assert_eq!(size(&json!("14px")), Some(14.));
        assert!(size(&json!("-1em")).is_none());
        let face = Face::parse(FONT, 0).unwrap();
        let draw_pin = |px| draw(&face, '\u{eba0}', px, [255, 0, 0, 255]).unwrap();
        let red = |image: Pixmap| {
            image
                .pixels()
                .iter()
                .filter(|p| p.red() == 255 && p.green() == 0)
                .count()
        };
        assert!(red(draw_pin(16.)) > red(draw_pin(8.)));
    }

    #[test]
    fn local_font_sources_default_ids_overrides_variants_and_asset_limits() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("theme");
        let dir = root.join("icons");
        fs::create_dir_all(&dir).unwrap();
        let root = root.canonicalize().unwrap();
        fs::write(root.join("font.ttf"), FONT).unwrap();
        fs::write(tmp.path().join("outside.ttf"), FONT).unwrap();
        fs::write(dir.join("broken.woff"), b"wOFF").unwrap();
        let rules = json!({
            "fonts":[
                {"id":"base", "size":"100%", "src":[{"path":"broken.woff"},{"path":"../font.ttf"}]},
                {"id":"alt", "src":[{"path":"../font.ttf"}]},
                {"id":"escape", "src":[{"path":"../../outside.ttf"}]},
            ],
            "iconDefinitions":{
                "base":{"fontCharacter":"\\EBA0"},
                "same":{"fontCharacter":"\u{eba0}","fontId":"base"},
                "pin":{"fontCharacter":"\\eba0","fontId":"alt","fontColor":"#1741ef","fontSize":"80%"},
                "unknown":{"fontCharacter":"\\eba0","fontId":"absent"},
                "escape":{"fontCharacter":"\\eba0","fontId":"escape"},
                "image":{"iconPath":"icon.svg","fontCharacter":"\\eba0"},
            }
        });
        let mut icons = Images::new();
        let mut budget = FONT.len() * 3;
        let light = load(&root, &dir, &rules, &mut budget, &mut icons);
        assert_eq!(icons.len(), 3);
        assert!(icons.contains_key("pin") && !light.contains_key("pin"));
        assert!(Arc::ptr_eq(&icons["base"], &icons["same"]));
        assert!(!Arc::ptr_eq(&icons["base"], &light["base"]));
        assert_eq!(budget, FONT.len() - 4);
        let mut tiny = Images::new();
        let mut budget = 100;
        load(&root, &dir, &rules, &mut budget, &mut tiny);
        assert!(tiny.is_empty());
    }
}
