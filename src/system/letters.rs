//! Space between letters. Neither GPUI nor the systems have a font with it. So
//! a font carries it to here like a feature, with a name that only the app
//! knows. It gets a number of its own here, and its letters are moved apart.
use anyhow::Result;
use gpui::*;
use std::{
    borrow::Cow,
    sync::{Arc, RwLock},
};
use unicode_segmentation::UnicodeSegmentation;

/// Fonts have no feature of this name.
const NAME: &str = "cg_s";
/// The systems count their fonts from zero.
const FIRST: usize = 1 << (usize::BITS - 2);

/// Puts space after each letter of a font, as a share of its size.
pub fn space(font: &mut Font, share: f32) {
    if share != 0. {
        let mut list = (*font.features.0).clone();
        list.push((NAME.to_owned(), share.to_bits()));
        font.features = FontFeatures(Arc::new(list));
    }
}

/// What GPUI takes for the text system.
pub(super) fn system(inner: Arc<dyn PlatformTextSystem>) -> Arc<dyn PlatformTextSystem> {
    Arc::new(Spaced {
        inner,
        fonts: RwLock::default(),
    })
}

struct Spaced {
    inner: Arc<dyn PlatformTextSystem>,
    /// The fonts with space, each with its number in the system.
    fonts: RwLock<Vec<(FontId, f32)>>,
}

impl Spaced {
    fn of(&self, font: FontId) -> (FontId, f32) {
        match font.0.checked_sub(FIRST) {
            Some(at) => self.fonts.read().unwrap()[at],
            None => (font, 0.),
        }
    }

    fn plain(&self, font: FontId) -> FontId {
        self.of(font).0
    }

    fn glyph(&self, params: &RenderGlyphParams) -> RenderGlyphParams {
        RenderGlyphParams {
            font_id: self.plain(params.font_id),
            ..params.clone()
        }
    }
}

impl PlatformTextSystem for Spaced {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.inner.add_fonts(fonts)
    }

    fn set_missing_glyph_sink(&self, sink: Option<Arc<dyn MissingGlyphSink>>) {
        self.inner.set_missing_glyph_sink(sink);
    }

    fn all_font_names(&self) -> Vec<String> {
        self.inner.all_font_names()
    }

    fn font_id(&self, font: &Font) -> Result<FontId> {
        let mut list = font.features.0.iter();
        let Some((_, share)) = list.find(|(name, _)| name == NAME) else {
            return self.inner.font_id(font);
        };
        let list = font.features.0.iter().filter(|(name, _)| name != NAME);
        let plain = Font {
            features: FontFeatures(Arc::new(list.cloned().collect())),
            ..font.clone()
        };
        let own = (self.inner.font_id(&plain)?, f32::from_bits(*share));
        let mut fonts = self.fonts.write().unwrap();
        let at = fonts.iter().position(|known| *known == own);
        let at = at.unwrap_or_else(|| {
            fonts.push(own);
            fonts.len() - 1
        });
        Ok(FontId(FIRST + at))
    }

    fn prewarm_fonts(&self, fonts: &[FontId]) {
        let fonts: Vec<_> = fonts.iter().map(|font| self.plain(*font)).collect();
        self.inner.prewarm_fonts(&fonts);
    }

    fn font_metrics(&self, font: FontId) -> FontMetrics {
        self.inner.font_metrics(self.plain(font))
    }

    fn typographic_bounds(&self, font: FontId, glyph: GlyphId) -> Result<Bounds<f32>> {
        self.inner.typographic_bounds(self.plain(font), glyph)
    }

    fn advance(&self, font: FontId, glyph: GlyphId) -> Result<Size<f32>> {
        let (font, share) = self.of(font);
        let mut size = self.inner.advance(font, glyph)?;
        if share != 0. {
            size.width += share * self.inner.font_metrics(font).units_per_em as f32;
        }
        Ok(size)
    }

    fn glyph_for_char(&self, font: FontId, letter: char) -> Option<GlyphId> {
        self.inner.glyph_for_char(self.plain(font), letter)
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.inner.glyph_raster_bounds(&self.glyph(params))
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        area: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.inner.rasterize_glyph(&self.glyph(params), area)
    }

    fn layout_line(&self, text: &str, size: Pixels, runs: &[FontRun]) -> LineLayout {
        if runs.iter().all(|run| run.font_id.0 < FIRST) {
            return self.inner.layout_line(text, size, runs);
        }
        let (mut end, mut spaces) = (0, vec![]);
        let plain = runs.iter().map(|run| {
            let (font_id, share) = self.of(run.font_id);
            end += run.len;
            spaces.push((end, size * share));
            FontRun {
                len: run.len,
                font_id,
            }
        });
        let plain: Vec<_> = plain.collect();
        let mut line = self.inner.layout_line(text, size, &plain);
        spread(&mut line, text, &spaces);
        line
    }

    fn recommended_rendering_mode(&self, font: FontId, size: Pixels) -> TextRenderingMode {
        self.inner
            .recommended_rendering_mode(self.plain(font), size)
    }

    fn glyph_dilation_for_color(&self, color: Hsla) -> u8 {
        self.inner.glyph_dilation_for_color(color)
    }
}

/// Moves the letters of a line apart. Each one goes to the right by the space
/// of all letters left of it, whichever way the text runs. The spaces are those
/// of parts of the text, each with the end of its part.
fn spread(line: &mut LineLayout, text: &str, spaces: &[(usize, Pixels)]) {
    // A letter with an accent stays in one piece.
    let starts = (!text.is_ascii()).then(|| {
        let letters = text.grapheme_indices(true).map(|(start, _)| start);
        letters.collect::<Vec<_>>()
    });
    let letter = |index: usize| match &starts {
        Some(starts) => match starts.partition_point(|start| *start <= index) {
            0 => index,
            after => starts[after - 1],
        },
        None => index,
    };
    let glyphs = line.runs.iter().flat_map(|run| run.glyphs.iter());
    let mut letters: Vec<_> = glyphs
        .map(|glyph| (letter(glyph.index), f32::from(glyph.position.x)))
        .collect();
    letters.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    letters.dedup_by_key(|(start, _)| *start);
    letters.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut moved = px(0.);
    let mut ways: Vec<_> = letters
        .iter()
        .map(|(start, _)| {
            let way = moved;
            let part = spaces.partition_point(|(end, _)| end <= start);
            moved += spaces.get(part).map_or(px(0.), |(_, space)| *space);
            (*start, way)
        })
        .collect();
    ways.sort_by_key(|(start, _)| *start);
    for run in &mut line.runs {
        let mut glyphs = std::mem::take(&mut run.glyphs).into_vec();
        for glyph in &mut glyphs {
            let start = letter(glyph.index);
            if let Ok(at) = ways.binary_search_by_key(&start, |(start, _)| *start) {
                glyph.position.x += ways[at].1;
            }
        }
        run.glyphs = ShapedGlyphs::from_vec(glyphs);
    }
    line.width += moved;
}

#[cfg(test)]
mod tests {
    use super::*;
    // GPUI has one of the same name.
    use std::prelude::v1::test;

    /// A line whose letters are ten pixels wide, in the order of their places.
    fn line(indices: &[usize]) -> LineLayout {
        let glyphs = indices.iter().enumerate().map(|(at, index)| ShapedGlyph {
            id: GlyphId(1),
            position: point(px(at as f32 * 10.), px(0.)),
            index: *index,
            is_emoji: false,
        });
        LineLayout {
            width: px(indices.len() as f32 * 10.),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs: glyphs.collect(),
            }],
            ..Default::default()
        }
    }

    fn places(line: &LineLayout) -> Vec<f32> {
        let glyphs = line.runs.iter().flat_map(|run| run.glyphs.iter());
        glyphs.map(|glyph| glyph.position.x.into()).collect()
    }

    #[test]
    fn letters_move_apart_and_the_line_gets_longer() {
        let mut text = line(&[0, 1, 2]);
        spread(&mut text, "abc", &[(3, px(2.))]);
        assert_eq!(places(&text), [0., 12., 24.]);
        assert_eq!(text.width, px(36.));
        // They can also come closer, and only a part of them can.
        let mut text = line(&[0, 1, 2]);
        spread(&mut text, "abc", &[(1, px(-3.)), (3, px(0.))]);
        assert_eq!(places(&text), [0., 7., 17.]);
        assert_eq!(text.width, px(27.));
    }

    #[test]
    fn an_accent_stays_on_its_letter_and_hebrew_starts_at_the_right() {
        // The accent of this é is a character of its own.
        let mut text = line(&[0, 1, 2, 4]);
        spread(&mut text, "ae\u{301}b", &[(5, px(2.))]);
        assert_eq!(places(&text), [0., 12., 22., 34.]);
        assert_eq!(text.width, px(46.));
        let mut text = line(&[4, 2, 0]);
        spread(&mut text, "שלם", &[(6, px(2.))]);
        assert_eq!(places(&text), [0., 12., 24.]);
    }

    #[test]
    fn a_font_with_space_is_the_same_font_for_the_system() {
        let system = system(Arc::new(NoopTextSystem::new()));
        let plain = font("Menlo");
        let mut wide = plain.clone();
        space(&mut wide, 0.);
        assert_eq!(wide, plain);
        space(&mut wide, 0.25);
        let id = system.font_id(&wide).unwrap();
        assert_eq!(system.font_id(&wide).unwrap(), id);
        let other = system.font_id(&plain).unwrap();
        assert_ne!(id, other);
        let run = |font_id| [FontRun { len: 3, font_id }];
        let (before, after) = (
            system.layout_line("abc", px(20.), &run(other)),
            system.layout_line("abc", px(20.), &run(id)),
        );
        assert_eq!(after.width - before.width, px(15.));
        assert_eq!(after.runs[0].font_id, before.runs[0].font_id);
        let glyph = system.glyph_for_char(id, 'a').unwrap();
        let [wide, usual] = [id, other].map(|font| system.advance(font, glyph).unwrap().width);
        let em = system.font_metrics(id).units_per_em as f32;
        assert_eq!((wide - usual) / em, 0.25);
    }
}
