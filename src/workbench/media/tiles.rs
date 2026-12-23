//! Draw the part of a picture that is in sight. It goes to the graphics card
//! in small tiles, so that large pictures and high zoom levels cost little.
use super::decode::Levels;
use gpui::{Bounds, ContentMask, Pixels, RenderImage, Window, point, px, size};
use image::{Frame, RgbaImage};
use std::{collections::BTreeMap, ops::Range, sync::Arc};

/// The side of a tile, together with the pixels around it.
const SIDE: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    level: usize,
    /// How often each pixel is repeated.
    repeat: u32,
    x: u32,
    y: u32,
}

#[derive(Default)]
pub struct Tiles {
    source: Option<Arc<Levels>>,
    images: BTreeMap<Key, Arc<RenderImage>>,
}

/// Which copy of a picture to draw at a scale, and how to cut it.
fn cut(scale: f32, levels: usize, sharp: bool) -> (usize, u32) {
    if sharp && scale >= 2. {
        return (0, (scale.round() as u32).min(64));
    }
    // Shrinking to less than half would leave out pixels.
    let steps = (1. / scale.max(0.0001)).log2().floor().max(0.);
    ((steps as usize).min(levels - 1), 1)
}

/// The tiles between two edges, which are measured in pixels of the picture.
fn between(from: f32, to: f32, side: u32, all: u32) -> Range<u32> {
    let last = all.div_ceil(side);
    let start = (from.max(0.) / side as f32).floor() as u32;
    let end = (to.max(0.) / side as f32).ceil() as u32;
    start.min(last)..end.min(last)
}

impl Tiles {
    pub fn take(&mut self) -> impl Iterator<Item = Arc<RenderImage>> + use<> {
        self.source = None;
        std::mem::take(&mut self.images).into_values()
    }

    /// \`place\` is where the whole picture would be.
    pub fn paint(
        &mut self,
        levels: &Arc<Levels>,
        sharp: bool,
        place: Bounds<Pixels>,
        view: Bounds<Pixels>,
        w: &mut Window,
    ) {
        if !(self.source.as_ref()).is_some_and(|source| Arc::ptr_eq(source, levels)) {
            for image in self.take() {
                let _ = w.drop_image(image);
            }
            self.source = Some(levels.clone());
        }
        let seen = view.intersect(&place);
        let across = levels.maps[0].width() as f32;
        let wide = f32::from(place.size.width);
        if seen.size.width <= px(0.) || seen.size.height <= px(0.) || wide <= 0. {
            return;
        }
        let scale = wide * w.scale_factor() / across;
        let (level, repeat) = cut(scale, levels.maps.len(), sharp);
        let map = &levels.maps[level];
        let side = ((SIDE - 2) / repeat).max(1);
        let shrunk = (1u32 << level) as f32;
        let unit = [
            wide / across * shrunk,
            f32::from(place.size.height) / levels.maps[0].height() as f32 * shrunk,
        ];
        let edge = |axis: usize, at: u32| {
            let start = if axis == 0 { place.left() } else { place.top() };
            start + px(at as f32 * unit[axis])
        };
        let columns = between(
            f32::from(seen.left() - place.left()) / unit[0],
            f32::from(seen.right() - place.left()) / unit[0],
            side,
            map.width(),
        );
        let rows = between(
            f32::from(seen.top() - place.top()) / unit[1],
            f32::from(seen.bottom() - place.top()) / unit[1],
            side,
            map.height(),
        );
        self.images.retain(|key, image| {
            let keep = key.level == level
                && key.repeat == repeat
                && columns.contains(&key.x)
                && rows.contains(&key.y);
            if !keep {
                let _ = w.drop_image(image.clone());
            }
            keep
        });
        w.with_content_mask(Some(ContentMask { bounds: seen }), |w| {
            for y in rows {
                for x in columns.clone() {
                    let key = Key {
                        level,
                        repeat,
                        x,
                        y,
                    };
                    let part = [
                        x * side..((x + 1) * side).min(map.width()),
                        y * side..((y + 1) * side).min(map.height()),
                    ];
                    let image = self.images.entry(key).or_insert_with(|| {
                        let tile = tile(map, &part, repeat, levels.opaque);
                        Arc::new(RenderImage::new([Frame::new(tile)]))
                    });
                    let inside = Bounds::from_corners(
                        point(edge(0, part[0].start), edge(1, part[1].start)),
                        point(edge(0, part[0].end), edge(1, part[1].end)),
                    );
                    // The row of pixels around a tile hides the seams.
                    let rim = [0, 1].map(|axis| px(unit[axis] / repeat as f32));
                    let around = Bounds::new(
                        inside.origin - point(rim[0], rim[1]),
                        inside.size + size(rim[0] * 2., rim[1] * 2.),
                    );
                    let corners = Default::default();
                    let _ = w.paint_image(inside, around, corners, image.clone(), 0, false);
                }
            }
        });
    }
}

/// A part of the picture in the order of colors that GPUI wants, with one more
/// pixel on each side.
fn tile(map: &RgbaImage, [x, y]: &[Range<u32>; 2], repeat: u32, opaque: bool) -> RgbaImage {
    let source = |at: u32, part: &Range<u32>, all: u32| {
        // The rim of the first tile repeats the edge of the picture.
        let at = (part.start * repeat + at).saturating_sub(1) / repeat;
        at.min(all - 1)
    };
    let (w, h) = map.dimensions();
    RgbaImage::from_fn(
        x.len() as u32 * repeat + 2,
        y.len() as u32 * repeat + 2,
        |across, down| {
            let (from_x, from_y) = (source(across, x, w), source(down, y, h));
            let mut pixel = *map.get_pixel(from_x, from_y);
            if !opaque && pixel[3] == 0 {
                // The color shows where the graphics card mixes neighbors.
                pixel = bleed(map, from_x, from_y);
            }
            pixel.0.swap(0, 2);
            pixel
        },
    )
}

/// The color of the pixels next to a transparent one.
fn bleed(map: &RgbaImage, x: u32, y: u32) -> image::Rgba<u8> {
    let mut sum = [0u32; 4];
    let near = [
        (x.wrapping_sub(1), y),
        (x + 1, y),
        (x, y.wrapping_sub(1)),
        (x, y + 1),
    ];
    for pixel in near
        .into_iter()
        .filter_map(|(x, y)| map.get_pixel_checked(x, y))
    {
        if pixel[3] > 0 {
            for channel in 0..3 {
                sum[channel] += u32::from(pixel[channel]);
            }
            sum[3] += 1;
        }
    }
    let [red, green, blue, count] = sum;
    let mean = |sum: u32| sum.checked_div(count).unwrap_or(0) as u8;
    image::Rgba([mean(red), mean(green), mean(blue), 0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn small_scales_use_smaller_copies() {
        assert_eq!(cut(1., 4, true), (0, 1));
        assert_eq!(cut(0.6, 4, true), (0, 1));
        assert_eq!(cut(0.5, 4, true), (1, 1));
        assert_eq!(cut(0.2, 4, false), (2, 1));
        assert_eq!(cut(0.01, 4, false), (3, 1));
        assert_eq!(cut(4.6, 1, true), (0, 5));
        assert_eq!(cut(4.6, 1, false), (0, 1));
    }

    #[test]
    fn only_tiles_in_sight_are_drawn() {
        assert_eq!(between(0., 100., 510, 2000), 0..1);
        assert_eq!(between(500., 520., 510, 2000), 0..2);
        assert_eq!(between(1530., 9000., 510, 2000), 3..4);
        assert_eq!(between(-5., 0., 510, 2000), 0..0);
    }

    #[test]
    fn tiles_have_their_neighbors_around_them() {
        let map = RgbaImage::from_fn(4, 1, |x, _| Rgba([x as u8 * 10, 0, 7, 255]));
        let blues = |tile: &RgbaImage| -> Vec<u8> {
            (0..tile.width()).map(|x| tile.get_pixel(x, 1)[2]).collect()
        };
        let first = tile(&map, &[0..2, 0..1], 1, true);
        assert_eq!(
            (first.dimensions(), blues(&first)),
            ((4, 3), vec![0, 0, 10, 20])
        );
        assert_eq!(first.get_pixel(0, 0)[0], 7);
        let last = tile(&map, &[2..4, 0..1], 1, true);
        assert_eq!(blues(&last), [10, 20, 30, 30]);
        let large = tile(&map, &[1..2, 0..1], 3, true);
        assert_eq!(blues(&large), [0, 10, 10, 10, 20]);
    }

    #[test]
    fn transparent_pixels_take_the_color_of_their_neighbors() {
        let mut map = RgbaImage::from_pixel(3, 1, Rgba([9, 9, 9, 0]));
        map.put_pixel(0, 0, Rgba([200, 100, 50, 255]));
        let tile = tile(&map, &[0..3, 0..1], 1, false);
        assert_eq!(tile.get_pixel(2, 1), &Rgba([50, 100, 200, 0]));
        assert_eq!(tile.get_pixel(3, 1), &Rgba([0, 0, 0, 0]));
    }
}
