//! The addresses and the pictures in texts of extensions.
use super::*;
use crate::workbench::decorations::pictures::Loader;
use gpui::{Image, ImageCacheError, ImageFormat, ImageSource, SharedString};
use std::sync::Arc;

/// An address in a text, from the folder that the text is about.
pub fn address(link: &str, base: Option<&str>) -> String {
    let scheme = link.split_once(':').map(|(scheme, _)| scheme);
    let is_whole = scheme.is_some_and(|scheme| {
        let sign = |c: char| c.is_ascii_alphanumeric() || "+.-".contains(c);
        !scheme.is_empty() && scheme.chars().all(sign)
    });
    let base = base.filter(|_| !is_whole && !link.starts_with('#'));
    let base = base.and_then(|base| url::Url::parse(base).ok());
    let whole = base.and_then(|base| base.join(link).ok());
    whole.map_or_else(|| link.to_owned(), String::from)
}

/// An icon in a text, for which the host writes `icon:name/code`.
#[derive(Debug, PartialEq)]
pub struct Icon<'a> {
    pub address: &'a str,
    pub id: &'a str,
    pub glyph: char,
    /// It has the color of the link that it is in.
    pub in_link: bool,
}

pub fn icons(text: &str) -> impl Iterator<Item = Icon<'_>> {
    text.split("](").skip(1).filter_map(|rest| {
        let address = rest.split(')').next()?;
        let mut parts = address.strip_prefix("icon:")?.split('/');
        let id = parts.next()?;
        let glyph = u32::from_str_radix(parts.next()?, 16).ok()?;
        Some(Icon {
            address,
            id,
            glyph: char::from_u32(glyph)?,
            in_link: parts.next() == Some("link"),
        })
    })
}

/// The outline of an icon with a color and a size.
pub fn inked(svg: &[u8], color: u32, size: f32) -> Option<Arc<Image>> {
    let svg = std::str::from_utf8(svg).ok()?;
    let start = format!(r##"<svg width="{size}" height="{size}" fill="#{color:06x}" "##);
    let svg = svg.replacen("<svg ", &start, 1).into_bytes();
    Some(Arc::new(Image::from_bytes(ImageFormat::Svg, svg)))
}

/// A picture from this computer or from the text itself. Nothing is loaded
/// from the network.
pub fn picture(address: &str) -> ImageSource {
    let is_inside = address.starts_with("data:");
    let path = document_links::local_target(address).map(|(path, _)| path);
    stored(match path {
        Some(path) => path
            .to_str()
            .map(|path| SharedString::from(path.to_owned())),
        None => is_inside.then(|| SharedString::from(address.to_owned())),
    })
}

/// A picture by its path or with its content, as the extension host sends it.
pub fn stored(source: Option<SharedString>) -> ImageSource {
    ImageSource::from(move |w: &mut Window, cx: &mut App| {
        let error = || ImageCacheError::Asset("There is no such picture.".into());
        let Some(source) = &source else {
            return Some(Err(error()));
        };
        let loaded = w.use_asset::<Loader>(source, cx)?;
        Some(loaded.map(|picture| picture.image).ok_or_else(error))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_start_in_the_folder_of_their_text() {
        let base = Some("file:///c%3A/tools/blame/");
        let at = |link| address(link, base);
        assert_eq!(at("media/a.png"), "file:///c%3A/tools/blame/media/a.png");
        assert_eq!(at("../a.md#L3"), "file:///c%3A/tools/a.md#L3");
        assert_eq!(at("https://a.example/b"), "https://a.example/b");
        assert_eq!(at("command:a.b?1"), "command:a.b?1");
        assert_eq!(at("data:image/png;base64,AA"), "data:image/png;base64,AA");
        assert_eq!(at("#part"), "#part");
        assert_eq!(address("media/a.png", None), "media/a.png");
    }

    #[test]
    fn icons_are_found_with_their_colors() {
        let text =
            "![](icon:git-commit/eafc) by [![](icon:edit/ea73/link) me](command:a) ![](a.png)";
        let found: Vec<_> = icons(text).map(|i| (i.id, i.glyph, i.in_link)).collect();
        let expected = [
            ("git-commit", '\u{eafc}', false),
            ("edit", '\u{ea73}', true),
        ];
        assert_eq!(found, expected);
        let glyph = icons::codicon('\u{ea73}').unwrap();
        let image = inked(&glyph, 0x123456, 14.).unwrap();
        let svg = String::from_utf8(image.bytes().to_vec()).unwrap();
        assert!(svg.starts_with(r##"<svg width="14" height="14" fill="#123456" xmlns"##));
    }
}
