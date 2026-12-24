//! Pictures as the terminal Kitty shows them. Programs can send one first and
//! show it later, more than once.
use super::{ROOM, decode_file, iterm, sixel::SIDE};
use image::RgbaImage;
use std::{collections::BTreeMap, sync::Arc};

/// How many pictures can wait to be shown.
const KEPT: usize = 64;

/// The letters in front of a picture.
#[derive(Clone, Debug, Default)]
struct Control(BTreeMap<u8, String>);

impl Control {
    fn read(text: &str) -> Self {
        let parts = text.split(',').filter_map(|part| part.split_once('='));
        let parts = parts.filter(|(key, _)| key.len() == 1);
        Self(
            parts
                .map(|(key, value)| (key.as_bytes()[0], value.to_owned()))
                .collect(),
        )
    }

    fn letter(&self, key: u8, usual: u8) -> u8 {
        let text = self.0.get(&key);
        text.and_then(|text| text.bytes().next()).unwrap_or(usual)
    }

    fn number(&self, key: u8) -> u32 {
        let text = self.0.get(&key);
        text.and_then(|text| text.parse().ok()).unwrap_or(0)
    }
}

/// A picture that a program wants to see now.
#[derive(Debug, PartialEq)]
pub(super) struct Show {
    pub image: Arc<RgbaImage>,
    /// Columns and rows, or zero for the size of the picture.
    pub cells: (u32, u32),
    pub moves: bool,
    /// The numbers that the program gave to the picture and to this place.
    pub name: (u32, u32),
}

#[derive(Debug, PartialEq)]
pub(super) enum Act {
    Show(Show),
    /// Take away what has these numbers. Zero means all of them.
    Hide(u32, u32),
}

#[derive(Default)]
pub(super) struct Graphics {
    known: BTreeMap<u32, Arc<RgbaImage>>,
    /// More of this picture is still to come.
    coming: Option<(Control, Vec<u8>)>,
}

type Done = Result<(Option<Act>, u32), (&'static str, u32)>;

impl Graphics {
    /// What to do, and what to answer.
    pub fn read(&mut self, body: &[u8]) -> (Option<Act>, Option<String>) {
        let at = body.iter().position(|byte| *byte == b';');
        let (head, data) = match at {
            Some(at) => (&body[..at], &body[at + 1..]),
            None => (body, &[][..]),
        };
        let head = Control::read(&String::from_utf8_lossy(head));
        let more = head.number(b'm') == 1;
        let (control, data) = match self.coming.take() {
            Some((first, mut before)) if head.letter(b'a', b't') != b'd' => {
                if before.len() + data.len() > super::read::MOST {
                    return (None, None);
                }
                before.extend_from_slice(data);
                (first, before)
            }
            _ => (head, data.to_vec()),
        };
        if more {
            self.coming = Some((control, data));
            return (None, None);
        }
        let done = self.act(&control, &data);
        let quiet = control.number(b'q');
        let (act, says) = match done {
            Ok((act, id)) => (act, (id != 0 && quiet == 0).then_some(("OK", id))),
            Err((why, id)) => (None, (id != 0 && quiet < 2).then_some((why, id))),
        };
        let place = match control.number(b'p') {
            0 => String::new(),
            place => format!(",p={place}"),
        };
        let says = says.map(|(text, id)| format!("\x1b_Gi={id}{place};{text}\x1b\\"));
        (act, says)
    }

    fn act(&mut self, control: &Control, data: &[u8]) -> Done {
        let id = control.number(b'i');
        match control.letter(b'a', b't') {
            b'q' => image(control, data)
                .map(|_| (None, id))
                .map_err(|why| (why, id)),
            b't' => {
                let image = image(control, data).map_err(|why| (why, id))?;
                self.keep(id, Arc::new(image));
                Ok((None, id))
            }
            b'T' => {
                let image = Arc::new(image(control, data).map_err(|why| (why, id))?);
                self.keep(id, image.clone());
                show(control, image, id)
            }
            b'p' => {
                let image = self.known.get(&id).cloned();
                show(control, image.ok_or(("ENOENT:unknown picture", id))?, id)
            }
            b'd' => {
                let (what, place) = (control.letter(b'd', b'a'), control.number(b'p'));
                match what {
                    b'a' | b'A' => {
                        if what == b'A' {
                            self.known.clear();
                        }
                        Ok((Some(Act::Hide(0, 0)), 0))
                    }
                    b'i' | b'I' if id != 0 => {
                        if what == b'I' {
                            self.known.remove(&id);
                        }
                        Ok((Some(Act::Hide(id, place)), 0))
                    }
                    _ => Ok((None, 0)),
                }
            }
            _ => Err(("ENOTSUP:unknown action", id)),
        }
    }

    fn keep(&mut self, id: u32, image: Arc<RgbaImage>) {
        if id != 0 {
            self.known.remove(&id);
            let size = |image: &RgbaImage| image.as_raw().len();
            let mut all =
                size(&image) + self.known.values().map(|known| size(known)).sum::<usize>();
            while (self.known.len() >= KEPT || all > ROOM)
                && let Some((_, first)) = self.known.pop_first()
            {
                all -= size(&first);
            }
            self.known.insert(id, image);
        }
    }
}

fn show(control: &Control, image: Arc<RgbaImage>, id: u32) -> Done {
    if control.number(b'U') == 1 {
        return Err(("ENOTSUP:no placeholders", id));
    }
    let [x, y, w, h] = b"xywh".map(|key| control.number(key));
    let (wide, high) = image.dimensions();
    let image = if (x, y, w, h) == (0, 0, 0, 0) {
        image
    } else {
        let (x, y) = (x.min(wide - 1), y.min(high - 1));
        let rest = |wish: u32, room: u32| if wish == 0 { room } else { wish.min(room) };
        let (w, h) = (rest(w, wide - x), rest(h, high - y));
        Arc::new(image::imageops::crop_imm(&*image, x, y, w, h).to_image())
    };
    let show = Show {
        image,
        cells: (control.number(b'c'), control.number(b'r')),
        moves: control.number(b'C') != 1,
        name: (id, control.number(b'p')),
    };
    Ok((Some(Act::Show(show)), id))
}

fn image(control: &Control, data: &[u8]) -> Result<RgbaImage, &'static str> {
    // Others would read files and memory of this computer.
    if control.letter(b't', b'd') != b'd' {
        return Err("ENOTSUP:only direct data");
    }
    if control.0.contains_key(&b'o') {
        return Err("ENOTSUP:no compression");
    }
    let bytes = iterm::bytes(data).ok_or("EINVAL:bad data")?;
    let format = match control.number(b'f') {
        0 => 32,
        format => format,
    };
    if format == 100 {
        return decode_file(&bytes).ok_or("EBADPNG:bad picture");
    }
    let (wide, high) = (control.number(b's'), control.number(b'v'));
    if !(1..=SIDE).contains(&wide) || !(1..=SIDE).contains(&high) {
        return Err("EINVAL:bad size");
    }
    let dots = wide as usize * high as usize;
    let pixels = match format {
        32 if bytes.len() == dots * 4 => bytes,
        24 if bytes.len() == dots * 3 => {
            let dots = bytes.as_chunks().0.iter();
            dots.flat_map(|&[r, g, b]| [r, g, b, 255]).collect()
        }
        24 | 32 => return Err("ENODATA:wrong length"),
        _ => return Err("EINVAL:unknown format"),
    };
    RgbaImage::from_raw(wide, high, pixels).ok_or("EINVAL:bad size")
}

#[cfg(test)]
mod tests {
    use super::{super::tests::png, *};
    use base64::prelude::*;

    fn read(graphics: &mut Graphics, text: &str) -> (Option<Act>, Option<String>) {
        graphics.read(text.as_bytes())
    }

    fn shown(act: Option<Act>) -> Show {
        match act {
            Some(Act::Show(show)) => show,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_picture_can_be_sent_first_and_shown_later() {
        let mut graphics = Graphics::default();
        let dots = BASE64_STANDARD.encode([255, 0, 0, 0, 0, 255]);
        let (act, says) = read(&mut graphics, &format!("a=t,f=24,s=2,v=1,i=7;{dots}"));
        assert_eq!((act, says.as_deref()), (None, Some("\x1b_Gi=7;OK\x1b\\")));
        let (act, says) = read(&mut graphics, "a=p,i=7,p=3,c=4,r=2,C=1");
        let show = shown(act);
        assert_eq!((show.cells, show.moves, show.name), ((4, 2), false, (7, 3)));
        assert_eq!(show.image.get_pixel(1, 0).0, [0, 0, 255, 255]);
        assert_eq!(says.as_deref(), Some("\x1b_Gi=7,p=3;OK\x1b\\"));
        // Only a part of it.
        let show = shown(read(&mut graphics, "a=p,i=7,x=1,q=1").0);
        assert_eq!(show.image.dimensions(), (1, 1));
        let (act, _) = read(&mut graphics, "a=d,d=I,i=7");
        assert_eq!(act, Some(Act::Hide(7, 0)));
        let (act, says) = read(&mut graphics, "a=p,i=7");
        assert_eq!(act, None);
        assert!(says.unwrap().contains("ENOENT"));
        assert_eq!(read(&mut graphics, "a=d").0, Some(Act::Hide(0, 0)));
    }

    #[test]
    fn files_can_come_in_pieces() {
        let mut graphics = Graphics::default();
        let file = BASE64_STANDARD.encode(png(5, 4));
        let (one, two) = file.split_at(24);
        assert_eq!(
            read(&mut graphics, &format!("a=T,f=100,m=1;{one}")),
            (None, None)
        );
        let (act, says) = read(&mut graphics, &format!("m=0;{two}"));
        assert_eq!(shown(act).image.dimensions(), (5, 4));
        // It has no number, so nobody waits for an answer.
        assert_eq!(says, None);
    }

    #[test]
    fn pictures_that_wait_have_only_so_much_room() {
        let mut graphics = Graphics::default();
        let side = SIDE;
        for id in 1..=3 {
            graphics.keep(id, Arc::new(RgbaImage::new(side, side)));
        }
        let kept: Vec<_> = graphics.known.keys().copied().collect();
        assert_eq!(kept, [2, 3]);
        for id in 10..200 {
            graphics.keep(id, Arc::new(RgbaImage::new(1, 1)));
        }
        assert_eq!(graphics.known.len(), KEPT);
    }

    #[test]
    fn programs_learn_what_does_not_work() {
        let mut graphics = Graphics::default();
        let path = BASE64_STANDARD.encode("/etc/passwd");
        for (text, why) in [
            (format!("a=q,i=1,t=f,f=100;{path}"), "ENOTSUP"),
            ("a=q,i=1,f=24,s=1,v=1;AAAA".to_owned(), "OK"),
            ("a=q,i=1,f=24,s=2,v=1;AAAA".to_owned(), "ENODATA"),
            ("a=q,i=1,f=32,s=99999,v=1;AAAA".to_owned(), "EINVAL"),
            ("a=q,i=1,f=100;AAAA".to_owned(), "EBADPNG"),
            ("a=q,i=1,o=z,f=24,s=1,v=1;AAAA".to_owned(), "ENOTSUP"),
            ("a=f,i=1".to_owned(), "ENOTSUP"),
        ] {
            let (act, says) = read(&mut graphics, &text);
            assert_eq!(act, None);
            assert!(says.unwrap().contains(why), "{text}");
        }
        assert_eq!(read(&mut graphics, "a=q,i=1,q=2,f=100;AAAA").1, None);
        assert!(graphics.known.is_empty());
    }
}
