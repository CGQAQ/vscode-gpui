//! Cache small image tiles for the projected text only. Slider, selections
//! and diagnostics are independent GPUI layers, so scrolling within a tile
//! and moving the caret never rebuild an image or parse the document.
use super::*;
use gpui::RenderImage;
use gpui_kit::component::ActiveTheme;
use image::{Frame, Rgba, RgbaImage};
use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

const ROWS: usize = 96;
const SYNTAX_BYTES: usize = 512 * 1024;

struct Token {
    bytes: Range<usize>,
    color: u32,
}

#[derive(PartialEq)]
struct Source {
    version: u64,
    bytes: usize,
    language: String,
    palette: u64,
}

#[derive(PartialEq)]
struct Projection {
    map: usize,
    rows: usize,
    stride: usize,
    columns: usize,
    chars: bool,
    tabs: usize,
    foreground: u32,
}

#[derive(Default)]
struct Tiles {
    projection: Option<Projection>,
    images: BTreeMap<usize, Arc<RenderImage>>,
}

#[derive(Default)]
pub(super) struct Cache {
    source: Option<Source>,
    generation: usize,
    tokens: Vec<Token>,
    parse: Option<Task<()>>,
    tiles: RefCell<Tiles>,
}

impl Cache {
    pub fn new(editor: &Entity<EditorState>, cx: &mut Context<Self>) -> Self {
        cx.observe(editor, |_, _, cx| cx.notify()).detach();
        cx.on_release(|cache, cx| {
            for (_, image) in std::mem::take(&mut cache.tiles.get_mut().images) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self::default()
    }

    pub fn source(
        &mut self,
        editor: &Entity<EditorState>,
        version: u64,
        language: &str,
        cx: &mut Context<Self>,
    ) {
        let text = editor.read(cx).text();
        let mut hash = DefaultHasher::new();
        let theme = cx.theme().highlight_theme.clone();
        theme.style.syntax.hash(&mut hash);
        let source = Source {
            version,
            bytes: text.len(),
            language: language.to_owned(),
            palette: hash.finish(),
        };
        if self.source.as_ref() == Some(&source) {
            return;
        }
        self.source = Some(source);
        self.generation = self.generation.wrapping_add(1);
        self.tiles.get_mut().projection = None;
        self.tokens.clear();
        self.parse = None;
        if text.len() > SYNTAX_BYTES || text.len() == 0 || language == "plaintext" {
            return;
        }
        let snapshot = text.clone();
        let language = language.to_owned();
        let generation = self.generation;
        self.parse = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            let tokens = cx
                .background_spawn(async move {
                    let text = snapshot.to_string();
                    let mut tokens = Vec::new();
                    let mut colors = BTreeMap::new();
                    let mut start = 0;
                    let result =
                        syntax_tokens::visit(&language, &text, 0..text.len(), |span, name, _| {
                            let end = start + span.len();
                            if !name.is_empty() {
                                let color = colors.entry(name.to_owned()).or_insert_with(|| {
                                    theme
                                        .style
                                        .syntax
                                        .style(name)
                                        .and_then(|s| s.color)
                                        .map(|c| u32::from(c.to_rgb()))
                                });
                                if let Some(color) = *color {
                                    tokens.push(Token {
                                        bytes: start..end,
                                        color,
                                    });
                                }
                            }
                            start = end;
                            Some(())
                        });
                    if result.is_none() {
                        tokens.clear();
                    }
                    tokens
                })
                .await;
            let _ = this.update(cx, |cache, cx| {
                if cache.generation == generation && !tokens.is_empty() {
                    cache.tiles.get_mut().projection = None;
                    cache.tokens = tokens;
                    cx.notify();
                }
            });
        }));
    }

    pub fn paint(
        &self,
        editor: &EditorState,
        options: &Options,
        bounds: Bounds<Pixels>,
        view: View,
        window: &mut Window,
        cx: &App,
    ) {
        let map = editor.display_map();
        let columns = options
            .columns
            .min(((f32::from(bounds.size.width) - EDGE) / options.scale as f32) as usize);
        if columns == 0 {
            return;
        }
        let projection = Projection {
            map: map.version(),
            rows: map.display_row_count(),
            stride: view.stride,
            columns,
            chars: options.characters,
            tabs: options.tabs,
            foreground: (theme::palette(cx).editor_text << 8) | 255,
        };
        let height = ROWS as f64 * view.stride as f64 * view.row;
        let start = (view.first / height).floor() as usize;
        let end = (((view.first + view.track) / height).ceil() as usize)
            .min(projection.rows.div_ceil(view.stride).div_ceil(ROWS));
        let mut tiles = self.tiles.borrow_mut();
        let invalidate = tiles.projection.as_ref() != Some(&projection);
        tiles.images.retain(|index, image| {
            if !invalidate && (start..end).contains(index) {
                return true;
            }
            let _ = window.drop_image(image.clone());
            false
        });
        for index in start..end {
            let image = tiles.images.entry(index).or_insert_with(|| {
                let frame = render(editor, &projection, index, &self.tokens);
                Arc::new(RenderImage::new([Frame::new(frame)]))
            });
            let y = index as f64 * height - view.first;
            let rect = Bounds::new(
                point(bounds.left() + px(EDGE), bounds.top() + px(y as f32)),
                size(px((columns * options.scale) as f32), px(height as f32)),
            );
            let _ = window.paint_image(bounds, rect, Default::default(), image.clone(), 0, false);
        }
        tiles.projection = Some(projection);
    }
}

fn render(
    editor: &EditorState,
    projection: &Projection,
    tile: usize,
    tokens: &[Token],
) -> RgbaImage {
    let mut image = RgbaImage::new(2 * projection.columns as u32, 4 * ROWS as u32);
    let map = editor.display_map();
    let text = editor.text();
    for index in 0..ROWS {
        let row = (tile * ROWS + index) * projection.stride;
        if row >= projection.rows {
            break;
        }
        if map.is_spacer_row(row) {
            continue;
        }
        let start = map.display_row_column_to_offset(row, 0);
        let end = map.display_row_column_to_offset(row, text.len());
        if end <= start || end > text.len() {
            continue;
        }
        let mut next = tokens.partition_point(|t| t.bytes.end <= start);
        let mut column = 0;
        let mut offset = start;
        // Never allocate a string or walk to the end of a long buffer line.
        for ch in text.slice(start..end).chars() {
            if column >= projection.columns || matches!(ch, '\n' | '\r') {
                break;
            }
            while next < tokens.len() && tokens[next].bytes.end <= offset {
                next += 1;
            }
            if !ch.is_whitespace() {
                let color = tokens
                    .get(next)
                    .filter(|t| t.bytes.contains(&offset))
                    .map_or(projection.foreground, |t| t.color);
                glyph(&mut image, column, index, ch, color, projection.chars);
            }
            column = advance(column, ch, projection.tabs);
            offset += ch.len_utf8();
        }
    }
    image
}

fn advance(column: usize, ch: char, tabs: usize) -> usize {
    match ch {
        '\t' => column + tabs - column % tabs,
        '\u{0300}'..='\u{036f}' => column,
        '\u{3000}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{1f300}'..='\u{1faff}' => column + 2,
        _ => column + 1,
    }
}

// Two by four coverage masks keep the silhouette legible at one logical
// pixel per column. A separate block style fills consecutive source runs.
fn glyph(image: &mut RgbaImage, column: usize, row: usize, ch: char, color: u32, chars: bool) {
    let mask = if !chars {
        0b11111100u8
    } else {
        match ch {
            '.' | ',' | ';' => 0b00001000,
            '-' | '=' | '+' => 0b00110000,
            '_' => 0b00001100,
            '\'' | '"' | '`' => 0b11000000,
            'i' | 'l' | '!' | '|' | ':' => 0b10001000,
            'g' | 'j' | 'p' | 'q' | 'y' => 0b00110101,
            ')' | '}' | ']' => 0b10011000,
            '(' | '{' | '[' => 0b01100100,
            'a'..='z' => 0b00111000,
            _ => 0b10111100,
        }
    };
    let [red, green, blue, alpha] = color.to_be_bytes();
    let pixel = Rgba([blue, green, red, alpha.saturating_sub(alpha / 5)]);
    for bit in 0..8 {
        if mask & (128 >> bit) != 0 {
            image.put_pixel(
                (column * 2) as u32 + bit % 2,
                (row * 4) as u32 + bit / 2,
                pixel,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tabs_align_and_wide_characters_do_not_shift_blocks() {
        assert_eq!(advance(3, '\t', 4), 4);
        assert_eq!(advance(4, '\t', 4), 8);
        assert_eq!(advance(1, '中', 4), 3);
        assert_eq!(advance(5, '\u{0301}', 4), 5);
    }
    #[test]
    fn tiles_use_bgra_and_keep_a_gap_between_rows() {
        let mut image = RgbaImage::new(4, 4);
        glyph(&mut image, 0, 0, 'A', 0xef5533ff, false);
        glyph(&mut image, 1, 0, '.', 0x55dd99ff, true);
        assert_eq!(image.get_pixel(0, 0).0, [0x33, 0x55, 0xef, 204]);
        assert_eq!(image.get_pixel(0, 3).0, [0; 4]);
        assert_eq!(image.get_pixel(2, 0).0, [0; 4]);
        assert_ne!(image.get_pixel(2, 2).0, [0; 4]);
    }
}
