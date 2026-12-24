//! Pictures in the output, in the forms of Sixel, iTerm and Kitty.
//!
//! The text of the terminal keeps their places. Each cell of a picture has a
//! letter that nobody else uses, and its colors say which part of which
//! picture belongs there. So pictures scroll away, go to another screen and
//! get overwritten together with the text around them.
mod console;
mod graphics;
mod iterm;
mod read;
mod sixel;

use super::buffer::Buffer;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use read::Kind;
use std::{collections::BTreeMap, io::Cursor, ops::Range, sync::Arc};
use vt100::{Cell, Color};

pub(super) use read::Part;

/// The last private letter that there is.
const LETTER: char = '\u{10fffd}';
/// What the pictures of a terminal can take of the memory.
const ROOM: usize = 128 << 20;

/// A picture in its place.
#[derive(Clone)]
pub(super) struct Shown {
    pub image: Arc<RenderImage>,
    /// How many cells it is wide and high.
    pub cells: (f32, f32),
    /// The numbers that a program gave to the picture and to this place.
    name: (u32, u32),
    /// The console does not know about its rows, except the first one.
    takes_rows: bool,
    bytes: usize,
}

/// The pictures of a terminal by their numbers.
pub(super) type Gallery = Arc<BTreeMap<u32, Shown>>;

pub(super) struct Pictures {
    pub on: bool,
    /// The console of Windows is between the programs and this terminal.
    pub through_console: bool,
    console: Option<console::Console>,
    /// Width and height of a cell.
    pub cell: (f32, f32),
    reader: read::Reader,
    files: iterm::Files,
    graphics: graphics::Graphics,
    shown: Gallery,
    last: u32,
    /// The graphics card still has them.
    gone: Vec<Arc<RenderImage>>,
}

impl Default for Pictures {
    fn default() -> Self {
        Self {
            on: false,
            through_console: false,
            console: None,
            cell: (8., 16.),
            reader: Default::default(),
            files: Default::default(),
            graphics: Default::default(),
            shown: Default::default(),
            last: 0,
            gone: vec![],
        }
    }
}

/// A part of a picture that a cell shows: its number, row and column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tile {
    pub number: u32,
    pub row: u16,
    pub col: u16,
}

impl Tile {
    pub fn of(cell: &Cell) -> Option<Self> {
        if !holds(cell.contents()) {
            return None;
        }
        let number = |color| match color {
            Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
            _ => 0,
        };
        let place = number(cell.bgcolor());
        Some(Self {
            number: number(cell.fgcolor()),
            row: (place >> 12) as u16,
            col: (place & 0xfff) as u16,
        })
    }

    /// Whether a cell shows what comes right of the cells in a range, which
    /// begins with this one.
    pub fn leads_to(self, next: Self, range: &Range<u16>) -> bool {
        let col = u32::from(self.col) + range.len() as u32;
        (self.number, self.row, col) == (next.number, next.row, next.col.into())
    }

    fn colors(self) -> String {
        let color = |kind, number: u32| {
            let [_, r, g, b] = number.to_be_bytes();
            format!("\x1b[{kind};2;{r};{g};{b}m")
        };
        let place = u32::from(self.row) << 12 | u32::from(self.col);
        color(38, self.number) + &color(48, place)
    }
}

fn holds(text: &str) -> bool {
    text.starts_with(LETTER)
}

/// Text of cells without the letters of pictures.
pub(super) fn without(text: String) -> String {
    if !text.contains(LETTER) {
        return text;
    }
    let text = text.replace(LETTER, " ");
    text.trim_end_matches(' ').to_owned()
}

/// Where the cursor goes after a picture.
#[derive(Clone, Copy, PartialEq)]
enum After {
    /// The last row, in the column where the picture begins.
    Below,
    /// The last row, behind the picture.
    Behind,
    /// Where it was.
    Stay,
}

impl Pictures {
    pub fn read<'a>(&mut self, bytes: &'a [u8]) -> Vec<Part<'a>> {
        self.reader.read(bytes)
    }

    pub fn shown(&self) -> Gallery {
        self.shown.clone()
    }

    /// Those that nobody sees any more, for the graphics card.
    pub fn take_gone(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.gone)
    }

    pub fn clear(&mut self) {
        self.hide((0, 0));
    }

    fn takes_rows(&self, tile: Tile) -> bool {
        let shown = self.shown.get(&tile.number);
        shown.is_some_and(|shown| shown.takes_rows)
    }

    /// All that the graphics card can have.
    pub fn end(&mut self) -> Vec<Arc<RenderImage>> {
        self.clear();
        self.take_gone()
    }

    fn hide(&mut self, name: (u32, u32)) {
        let hit = |shown: &Shown| match name {
            (0, _) => true,
            (id, 0) => shown.name.0 == id,
            name => shown.name == name,
        };
        if self.shown.values().any(hit) {
            let gone = &mut self.gone;
            Arc::make_mut(&mut self.shown).retain(|_, shown| {
                let leaves = hit(shown);
                if leaves {
                    gone.push(shown.image.clone());
                }
                !leaves
            });
        }
    }

    fn add(&mut self, mut image: RgbaImage, cells: (f32, f32), name: (u32, u32)) -> u32 {
        let bytes = image.as_raw().len();
        let shown = Arc::make_mut(&mut self.shown);
        let mut all = bytes + shown.values().map(|shown| shown.bytes).sum::<usize>();
        while all > ROOM
            && let Some((_, oldest)) = shown.pop_first()
        {
            all -= oldest.bytes;
            self.gone.push(oldest.image);
        }
        // GPUI has blue first.
        for pixel in image.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        self.last = self.last % 0xff_ffff + 1;
        let shown = Shown {
            image: Arc::new(RenderImage::new([Frame::new(image)])),
            cells,
            name,
            takes_rows: false,
            bytes,
        };
        Arc::make_mut(&mut self.shown).insert(self.last, shown);
        self.last
    }
}

/// One of the usual kinds of files. The first picture of a moving one.
fn decode_file(bytes: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes));
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(sixel::SIDE);
    limits.max_image_height = Some(sixel::SIDE);
    limits.max_alloc = Some(ROOM as u64);
    reader.limits(limits);
    let image = reader.with_guessed_format().ok()?.decode().ok()?;
    Some(image.into_rgba8())
}

impl Buffer {
    /// Show what came in a sequence for pictures.
    pub(super) fn picture(&mut self, kind: Kind, body: &[u8]) {
        let (rows, cols) = self.screen().size();
        let cell = self.pictures.cell;
        let (image, cells, after, name) = match kind {
            Kind::Sixel => {
                let Some(image) = sixel::decode(body) else {
                    return;
                };
                let (wide, high) = image.dimensions();
                let cells = (wide as f32 / cell.0, high as f32 / cell.1);
                (image, cells, After::Below, (0, 0))
            }
            Kind::Iterm => {
                let Some((wish, image)) = self.pictures.files.read(body) else {
                    return;
                };
                let room = (f32::from(cols) * cell.0, f32::from(rows) * cell.1);
                let size = wish.size(image.dimensions(), cell, room);
                let cells = (size.0 / cell.0, size.1 / cell.1);
                let after = if wish.stays {
                    After::Stay
                } else {
                    After::Below
                };
                (image, cells, after, (0, 0))
            }
            Kind::Kitty => {
                let (act, says) = self.pictures.graphics.read(body);
                if let Some(says) = says {
                    let _ = self.callbacks().input.send(says);
                }
                let show = match act {
                    Some(graphics::Act::Show(show)) => show,
                    Some(graphics::Act::Hide(id, place)) => return self.pictures.hide((id, place)),
                    None => return,
                };
                if show.name.0 != 0 && show.name.1 != 0 {
                    self.pictures.hide(show.name);
                }
                let (wide, high) = show.image.dimensions();
                let own = (wide as f32 / cell.0, high as f32 / cell.1);
                let cells = match (show.cells.0 as f32, show.cells.1 as f32) {
                    (0., 0.) => own,
                    (wide, 0.) => (wide, own.1 * wide / own.0),
                    (0., high) => (own.0 * high / own.1, high),
                    cells => cells,
                };
                let after = if show.moves {
                    After::Behind
                } else {
                    After::Stay
                };
                (Arc::unwrap_or_clone(show.image), cells, after, show.name)
            }
        };
        self.put(image, cells, after, name);
    }

    fn put(&mut self, image: RgbaImage, cells: (f32, f32), after: After, name: (u32, u32)) {
        let ((rows, cols), (row, col)) = (self.screen().size(), self.screen().cursor_position());
        let col = col.min(cols - 1);
        let wide = (cells.0.ceil() as u16).clamp(1, cols - col);
        let mut high = (cells.1.ceil() as u16).clamp(1, 1000);
        if after == After::Stay {
            // It must not scroll then.
            high = high.min(rows - row);
        }
        let number = self.pictures.add(image, cells, name);
        if after != After::Stay && self.pictures.through_console {
            self.begin_console(number);
        }
        let look = self.screen().attributes_formatted();
        let mut out = String::from("\x1b[m");
        for y in 0..high {
            if y > 0 {
                out += &format!("\n\x1b[{}G", col + 1);
            }
            for x in 0..wide {
                let tile = Tile {
                    number,
                    row: y,
                    col: x,
                };
                out += &tile.colors();
                out.push(LETTER);
            }
        }
        out += &match after {
            After::Below => format!("\x1b[{}G", col + 1),
            After::Behind => String::new(),
            After::Stay => format!("\x1b[{};{}H", row + 1, col + 1),
        };
        self.print(out.as_bytes());
        self.print(&look);
    }
}

#[cfg(feature = "smoke")]
impl super::Terminal {
    pub fn picture_count(&self) -> usize {
        self.buffer().pictures.shown.len()
    }

    pub fn key_wishes(&self) -> u8 {
        self.buffer().key_wishes()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A file with a red picture.
    pub fn png(wide: u32, high: u32) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        let image = RgbaImage::from_pixel(wide, high, image::Rgba([255, 0, 0, 255]));
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn buffer(rows: u16, cols: u16) -> (Buffer, mpsc::Receiver<String>) {
        let (input, said) = mpsc::channel();
        let mut buffer = Buffer::new(rows, cols, 100, input);
        buffer.pictures.on = true;
        buffer.pictures.cell = (10., 20.);
        (buffer, said)
    }

    fn tiles(buffer: &Buffer) -> Vec<(u16, u16, Tile)> {
        let (rows, cols) = buffer.screen().size();
        let cells = (0..rows).flat_map(|row| (0..cols).map(move |col| (row, col)));
        let tile = |(row, col)| Some((row, col, Tile::of(buffer.screen().cell(row, col)?)?));
        cells.filter_map(tile).collect()
    }

    fn tile(number: u32, row: u16, col: u16) -> Tile {
        Tile { number, row, col }
    }

    /// Two cells wide and two high.
    const SIXEL: &str = "\x1bPq\"1;1;20;40#1~\x1b\\";

    #[test]
    fn a_picture_takes_cells_and_leaves_the_colors_alone() {
        let (mut b, _) = buffer(5, 10);
        b.process(format!("\x1b[1;32mab{SIXEL}\r\nend").as_bytes());
        let place = [(0, 2), (0, 3), (1, 2), (1, 3)];
        let parts = [(0, 0), (0, 1), (1, 0), (1, 1)];
        let expected = place.iter().zip(parts);
        let expected: Vec<_> = expected
            .map(|(at, part)| (at.0, at.1, tile(1, part.0, part.1)))
            .collect();
        assert_eq!(tiles(&b), expected);
        let cell = b.screen().cell(2, 0).unwrap();
        assert_eq!((cell.contents(), cell.bold()), ("e", true));
        assert_eq!(
            (cell.fgcolor(), cell.bgcolor()),
            (Color::Idx(2), Color::Default)
        );
        assert_eq!(b.pictures.shown()[&1].cells, (2., 2.));
        // Nobody wants to copy the letters.
        assert_eq!(b.text((0, 0)..(2, 9)).replace("\r\n", "\n"), "ab\n\nend");
    }

    #[test]
    fn pictures_scroll_and_get_overwritten_like_text() {
        let (mut b, _) = buffer(3, 10);
        b.process(format!("one\r\ntwo\r\n{SIXEL}").as_bytes());
        assert_eq!(tiles(&b)[0], (1, 0, tile(1, 0, 0)));
        assert_eq!((b.top(), b.screen().cursor_position()), (1, (2, 0)));
        b.process(b"\x1b[2;1Hx");
        assert_eq!(tiles(&b)[0], (1, 1, tile(1, 0, 1)));
        b.process(b"\x1b[2J");
        assert!(tiles(&b).is_empty());
        // Wide ones end at the edge.
        b.process(b"\x1b[H\x1b[9G\x1bPq\"1;1;400;20#1~\x1b\\");
        assert_eq!(tiles(&b).len(), 2);
    }

    #[test]
    fn programs_that_know_kitty_show_and_hide() {
        use base64::prelude::*;
        let file = BASE64_STANDARD.encode(png(20, 20));
        let (mut b, said) = buffer(5, 10);
        b.process(format!("\x1b_Ga=T,f=100,i=4,p=1;{file}\x1b\\x").as_bytes());
        assert_eq!(tiles(&b).len(), 2);
        assert_eq!(b.screen().cell(0, 2).unwrap().contents(), "x");
        assert_eq!(said.try_recv().unwrap(), "\x1b_Gi=4,p=1;OK\x1b\\");
        // The same place again moves the picture there.
        b.process(b"\x1b[3;1H\x1b_Ga=p,i=4,p=1,c=3,r=1,C=1\x1b\\");
        assert_eq!(b.screen().cursor_position(), (2, 0));
        assert_eq!(b.pictures.shown().keys().collect::<Vec<_>>(), [&2]);
        assert_eq!(b.pictures.shown()[&2].cells, (3., 1.));
        assert_eq!(b.pictures.take_gone().len(), 1);
        b.process(b"\x1b_Ga=d\x1b\\");
        assert!(b.pictures.shown().is_empty());
    }

    #[test]
    fn nothing_is_shown_unless_someone_wants_it() {
        let (mut b, _) = buffer(5, 10);
        b.pictures.on = false;
        b.process(format!("a{SIXEL}\x1b_Ga=T;AAAA\x1b\\b").as_bytes());
        assert!(tiles(&b).is_empty());
        assert_eq!(b.screen().contents(), "ab");
    }

    #[test]
    fn old_pictures_make_room_for_new_ones() {
        let mut pictures = Pictures::default();
        for _ in 0..5 {
            // 36 MB each.
            pictures.add(RgbaImage::new(3000, 3000), (1., 1.), (0, 0));
        }
        assert_eq!(pictures.shown.keys().collect::<Vec<_>>(), [&3, &4, &5]);
        assert_eq!(pictures.take_gone().len(), 2);
        pictures.last = 0xff_ffff;
        assert_eq!(pictures.add(RgbaImage::new(1, 1), (1., 1.), (0, 0)), 1);
    }
}
