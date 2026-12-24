//! Whole picture files in the output, as iTerm began to show them.
use super::{decode_file, sixel::SIDE};
use base64::prelude::*;
use image::RgbaImage;

/// How large someone wants a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Length {
    #[default]
    Own,
    Cells(f32),
    Pixels(f32),
    Percent(f32),
}

impl Length {
    fn read(text: &str) -> Self {
        let number = |text: &str| text.parse().ok().filter(|n: &f32| n.is_finite() && *n > 0.);
        let some = |make: fn(f32) -> Self, text| number(text).map_or(Self::Own, make);
        if let Some(text) = text.strip_suffix("px") {
            some(Self::Pixels, text)
        } else if let Some(text) = text.strip_suffix('%') {
            some(Self::Percent, text)
        } else {
            some(Self::Cells, text)
        }
    }

    fn pixels(self, cell: f32, all: f32) -> Option<f32> {
        match self {
            Self::Own => None,
            Self::Cells(count) => Some(count * cell),
            Self::Pixels(count) => Some(count),
            Self::Percent(part) => Some(part.min(100.) / 100. * all),
        }
    }
}

/// What a program says about a file before it sends it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Wish {
    inline: bool,
    /// The cursor does not move, as WezTerm has it.
    pub stays: bool,
    stretch: bool,
    wide: Length,
    high: Length,
}

impl Wish {
    fn read(text: &str) -> Self {
        let mut wish = Self::default();
        for (name, value) in text.split(';').filter_map(|part| part.split_once('=')) {
            match name {
                "inline" => wish.inline = value == "1",
                "doNotMoveCursor" => wish.stays = value == "1",
                "preserveAspectRatio" => wish.stretch = value == "0",
                "width" => wish.wide = Length::read(value),
                "height" => wish.high = Length::read(value),
                _ => {}
            }
        }
        wish
    }

    /// The size in pixels of the terminal. `cell` is the size of a cell and
    /// `room` that of the terminal.
    pub fn size(&self, own: (u32, u32), cell: (f32, f32), room: (f32, f32)) -> (f32, f32) {
        let own = (own.0 as f32, own.1 as f32);
        let wide = self.wide.pixels(cell.0, room.0);
        let high = self.high.pixels(cell.1, room.1);
        let (wide, high) = match (wide, high) {
            (Some(wide), Some(high)) if self.stretch => (wide, high),
            (Some(wide), Some(high)) => {
                let scale = (wide / own.0).min(high / own.1);
                (own.0 * scale, own.1 * scale)
            }
            (Some(wide), None) => (wide, own.1 * wide / own.0),
            (None, Some(high)) => (own.0 * high / own.1, high),
            (None, None) => own,
        };
        (wide.clamp(1., SIDE as f32), high.clamp(1., SIDE as f32))
    }
}

/// A file that comes in several sequences.
#[derive(Default)]
pub(super) struct Files {
    parts: Option<(Wish, Vec<u8>)>,
}

fn decode(wish: Wish, data: &[u8]) -> Option<(Wish, RgbaImage)> {
    // Files that nobody wants to see here would be downloads.
    let data = wish.inline.then(|| bytes(data))??;
    Some((wish, decode_file(&data)?))
}

/// Programs break the lines of long texts, and some forget the end.
pub(super) fn bytes(text: &[u8]) -> Option<Vec<u8>> {
    let text: Vec<u8> = text
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace() && *byte != b'=')
        .collect();
    BASE64_STANDARD_NO_PAD.decode(text).ok()
}

impl Files {
    pub fn read(&mut self, body: &[u8]) -> Option<(Wish, RgbaImage)> {
        let name = body.iter().position(|byte| *byte == b'=');
        let (name, rest) = match name {
            Some(at) => (&body[..at], &body[at + 1..]),
            None => (body, &[][..]),
        };
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        match name {
            b"File" => {
                let at = rest.iter().position(|byte| *byte == b':')?;
                decode(Wish::read(&text(&rest[..at])), &rest[at + 1..])
            }
            b"MultipartFile" => {
                self.parts = Some((Wish::read(&text(rest)), vec![]));
                None
            }
            b"FilePart" => {
                let (_, data) = self.parts.as_mut()?;
                if data.len() + rest.len() > super::read::MOST {
                    self.parts = None;
                    return None;
                }
                data.extend_from_slice(rest);
                None
            }
            b"FileEnd" => {
                let (wish, data) = self.parts.take()?;
                decode(wish, &data)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::png, *};

    #[test]
    fn a_picture_has_the_size_that_its_program_wants() {
        let size = |text: &str| Wish::read(text).size((100, 50), (10., 20.), (800., 400.));
        assert_eq!(size("inline=1"), (100., 50.));
        assert_eq!(size("width=20"), (200., 100.));
        assert_eq!(size("width=50%"), (400., 200.));
        assert_eq!(size("height=25px"), (50., 25.));
        assert_eq!(size("width=20;height=auto"), (200., 100.));
        assert_eq!(size("width=20;height=2"), (80., 40.));
        let stretched = size("width=20;height=2;preserveAspectRatio=0");
        assert_eq!(stretched, (200., 40.));
        assert_eq!(size("width=-3;height=NaN"), (100., 50.));
        assert_eq!(
            size("width=99999999px;height=1px;preserveAspectRatio=0").0,
            4096.
        );
    }

    #[test]
    fn files_can_come_in_one_piece_or_several() {
        let file = BASE64_STANDARD.encode(png(3, 2));
        let mut files = Files::default();
        let body = format!("File=name=eA==;inline=1;width=4:{file}");
        let (wish, image) = files.read(body.as_bytes()).unwrap();
        assert_eq!((wish.wide, image.dimensions()), (Length::Cells(4.), (3, 2)));
        // Without a wish to show it, it would be a download.
        assert!(
            files
                .read(format!("File=size=9:{file}").as_bytes())
                .is_none()
        );

        assert!(files.read(b"MultipartFile=inline=1").is_none());
        let (one, two) = file.split_at(21);
        for part in [one, two] {
            assert!(files.read(format!("FilePart={part}").as_bytes()).is_none());
        }
        assert_eq!(files.read(b"FileEnd").unwrap().1.dimensions(), (3, 2));
        assert!(files.read(b"FileEnd").is_none());
        assert!(files.read(b"FilePart=QUJD").is_none());
        assert!(files.read(b"File=inline=1:QUJD").is_none());
    }
}
