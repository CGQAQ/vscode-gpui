//! AVIF pictures, which only the system can decode. Windows can if the AV1
//! extension from its store is there, as it usually is. It leaves out the
//! transparency and mixes the colors of most files a little wrong, so the
//! file is asked for both.
use super::decode::{Loaded, Trouble, check};
use image::RgbaImage;
use std::ops::Range;
use windows::Win32::{
    Graphics::Imaging::*,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
};

/// Call this on a thread of its own.
pub fn decode(bytes: &[u8]) -> Loaded<RgbaImage> {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return Err(Trouble::Broken);
        }
        let picture = layers(bytes);
        CoUninitialize();
        picture
    }
}

unsafe fn layers(bytes: &[u8]) -> Loaded<RgbaImage> {
    let mut picture = unsafe { frame(bytes)? };
    let Some(layout) = Layout::read(bytes) else {
        return Ok(picture);
    };
    if layout.older_colors {
        picture.pixels_mut().for_each(|pixel| mix(&mut pixel.0));
    }
    // The transparency is a picture of its own. Name it as the main one.
    if let Some((at, id)) = layout.alpha {
        let mut bytes = bytes.to_vec();
        bytes[at].copy_from_slice(&id);
        let alpha = unsafe { frame(&bytes) };
        if let Some(alpha) = alpha
            .ok()
            .filter(|a| a.dimensions() == picture.dimensions())
        {
            for (pixel, alpha) in picture.pixels_mut().zip(alpha.pixels()) {
                pixel[3] = alpha[0];
            }
        }
    }
    Ok(picture)
}

unsafe fn frame(bytes: &[u8]) -> Loaded<RgbaImage> {
    let broken = |_| Trouble::Broken;
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(broken)?;
        let stream = factory.CreateStream().map_err(broken)?;
        stream.InitializeFromMemory(bytes).map_err(broken)?;
        let nobody = std::ptr::null();
        let decoder = factory
            .CreateDecoderFromStream(&stream, nobody, WICDecodeMetadataCacheOnDemand)
            .map_err(broken)?;
        let frame = decoder.GetFrame(0).map_err(broken)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).map_err(broken)?;
        check((width, height))?;
        let picture = factory.CreateFormatConverter().map_err(broken)?;
        picture
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(broken)?;
        let mut pixels = vec![0; width as usize * height as usize * 4];
        let all = std::ptr::null();
        picture
            .CopyPixels(all, width * 4, &mut pixels)
            .map_err(broken)?;
        RgbaImage::from_raw(width, height, pixels).ok_or(Trouble::Broken)
    }
}

/// Windows reads the colors of every file as BT.709. Go back to what the file
/// has and read it as BT.601.
fn mix(pixel: &mut [u8; 4]) {
    let [r, g, b, _] = pixel.map(f32::from);
    let light = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let blue = (b - light) / 1.8556;
    let red = (r - light) / 1.5748;
    pixel[0] = (light + 1.402 * red).round() as u8;
    pixel[1] = (light - 0.344_14 * blue - 0.714_14 * red).round() as u8;
    pixel[2] = (light + 1.772 * blue).round() as u8;
}

/// What the header of a file says about its pictures.
#[derive(Debug, PartialEq)]
struct Layout {
    /// Where the number of the main picture is, and that of its transparency.
    alpha: Option<(Range<usize>, Vec<u8>)>,
    older_colors: bool,
}

fn number(bytes: &[u8]) -> Option<usize> {
    (bytes.len() <= 4).then(|| {
        bytes
            .iter()
            .fold(0, |all, &byte| all << 8 | usize::from(byte))
    })
}

/// The boxes in a part of a file, as their names and where their contents are.
fn boxes(bytes: &[u8], mut within: Range<usize>) -> Vec<(&[u8], Range<usize>)> {
    let mut found = vec![];
    while let Some(head) = bytes.get(within.start..within.end.min(within.start + 8)) {
        let (Some(len), Some(name)) = (head.get(..4).and_then(number), head.get(4..8)) else {
            break;
        };
        let len = if len == 0 { within.len() } else { len };
        if len < 8 || len > within.len() {
            break;
        }
        found.push((name, within.start + 8..within.start + len));
        within.start += len;
    }
    found
}

impl Layout {
    fn read(bytes: &[u8]) -> Option<Self> {
        let find = |name: &[u8], within, skip: usize| {
            let mut all = boxes(bytes, within).into_iter();
            let (_, at) = all.find(|(found, _)| *found == name)?;
            Some(at.start + skip..at.end.max(at.start + skip))
        };
        let meta = find(b"meta", 0..bytes.len(), 4)?;
        let main = find(b"pitm", meta.clone(), 0)?;
        let wide = |at: &Range<usize>| Some(if *bytes.get(at.start)? == 0 { 2 } else { 4 });
        let main = main.start + 4..main.start + 4 + wide(&main)?;
        let id = number(bytes.get(main.clone())?)?;
        let traits = find(b"iprp", meta.clone(), 0)?;
        let listed = boxes(bytes, find(b"ipco", traits.clone(), 0)?);
        let of = |id| Self::traits(bytes, find(b"ipma", traits.clone(), 0)?, id);
        let has = |id, name: &[u8], accepts: fn(&[u8]) -> bool| {
            of(id).into_iter().flatten().any(|index| {
                let one = index.checked_sub(1).and_then(|index| listed.get(index));
                one.is_some_and(|(found, at)| *found == name && accepts(&bytes[at.clone()]))
            })
        };
        // Files that say nothing about their colors have the older ones.
        let newer = has(id, b"colr", |colors| {
            colors.starts_with(b"nclx") && !matches!(colors.get(8..10), Some([0, 2 | 5 | 6]))
        });
        let alpha = find(b"iref", meta, 0).and_then(|links| {
            let size = wide(&links)?;
            let links = boxes(bytes, links.start + 4..links.end);
            links.into_iter().find_map(|(name, at)| {
                let link = bytes.get(at)?;
                let (from, to) = (link.get(..size)?, link.get(size + 2..size * 2 + 2)?);
                let fits = name == b"auxl"
                    && size == main.len()
                    && number(to) == Some(id)
                    && has(number(from)?, b"auxC", |kind| {
                        kind.get(4..).is_some_and(|kind| {
                            kind.starts_with(b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha")
                        })
                    });
                fits.then(|| (main.clone(), from.to_vec()))
            })
        });
        Some(Self {
            alpha,
            older_colors: !newer,
        })
    }

    /// The numbers of what is true for a picture.
    fn traits(bytes: &[u8], at: Range<usize>, wanted: usize) -> Option<Vec<usize>> {
        let list = bytes.get(at)?;
        let (size, large) = (if list.first()? == &0 { 2 } else { 4 }, list.get(3)? & 1);
        let step = 1 + usize::from(large);
        let mut rest = list.get(8..)?;
        while !rest.is_empty() {
            let (id, count) = (number(rest.get(..size)?)?, usize::from(*rest.get(size)?));
            let links = rest.get(size + 1..size + 1 + count * step)?;
            if id == wanted {
                let mask = if large == 1 { 0x7fff } else { 0x7f };
                return Some(
                    links
                        .chunks(step)
                        .filter_map(|x| Some(number(x)? & mask))
                        .collect(),
                );
            }
            rest = &rest[size + 1 + count * step..];
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::prelude::*;

    /// 64 × 48, red on the left and transparent on the right.
    fn sample() -> Vec<u8> {
        let sample = "\
AAAAGGZ0eXBhdmlmAAAAAG1pZjFtaWFmAAABaG1ldGEAAAAAAAAAIWhkbHIAAAAAAAAAAHBpY3QAAAAAAAAA\
AAAAAAAAAAAADnBpdG0AAAAAAAEAAAAsaWxvYwAAAABEAAACAAIAAAABAAABiAAAACkAAQAAAAEAAAGxAAAA\
QwAAADhpaW5mAAAAAAACAAAAFWluZmUCAAAAAAEAAGF2MDEAAAAAFWluZmUCAAAAAAIAAGF2MDEAAAAAGmly\
ZWYAAAAAAAAADmF1eGwAAgABAAEAAACvaXBycAAAAIppcGNvAAAAFGlzcGUAAAAAAAAAQAAAADAAAAAMYXYx\
Q4E/AAAAAAAQcGl4aQAAAAADCAgIAAAADGF2MUOBHxwAAAAADnBpeGkAAAAAAQgAAAA4YXV4QwAAAAB1cm46\
bXBlZzptcGVnQjpjaWNwOnN5c3RlbXM6YXV4aWxpYXJ5OmFscGhhAAAAAB1pcG1hAAAAAAAAAAIAAQMBggMA\
AgQBhAYFAAAAdG1kYXQSAAoGH9V/vLVAMh1kqiGAAEAAIAAAAAAAAAAAAAEAMZNlhxTls21SQBIACgk/1X+8\
tAQ0G0AyNGSqI0kvFQTAACAAEAAAAAAAAAAAAAAioAZENo/IvwI9vwMxQrLU3/3QNbCwczLPpKm37hg=";
        BASE64_STANDARD.decode(sample).unwrap()
    }

    #[test]
    fn a_file_tells_where_its_transparency_is() {
        let sample = sample();
        let layout = Layout::read(&sample).unwrap();
        let (at, id) = layout.alpha.unwrap();
        assert_eq!((&sample[at], &id[..]), (&[0, 1][..], &[0, 2][..]));
        assert!(layout.older_colors);
        // Damaged files must not confuse it.
        for end in 0..sample.len() {
            Layout::read(&sample[..end]);
            let mut other = sample.clone();
            other[end] ^= 0xff;
            Layout::read(&other);
        }
    }

    #[test]
    fn avif_pictures_keep_their_colors_and_transparency() {
        let sample = sample();
        // Not every Windows has the extension.
        if let Ok(picture) = decode(&sample) {
            assert_eq!(picture.dimensions(), (64, 48));
            let [r, g, b, a] = picture.get_pixel(8, 8).0;
            assert!(r.abs_diff(220) < 4 && g.abs_diff(40) < 4 && b.abs_diff(40) < 4 && a == 255);
            assert_eq!(picture.get_pixel(50, 8)[3], 0);
        }
        assert!(decode(&sample[..90]).is_err());
    }
}
