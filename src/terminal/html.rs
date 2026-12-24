//! Text of a terminal with its colors, for programs that can show them.
use super::{buffer::Line, pictures::Tile, *};
use crate::theme::Active;
use std::fmt::Write as _;
use vt100::Color;

/// The color of a cell, unless it is the usual one.
type Find<'a> = &'a dyn Fn(Color) -> Option<u32>;

/// A part of a row.
type Cells = (Line, Range<u16>);

/// How letters look. Colors are only there if a program chose them, because
/// the page has a background of its own.
#[derive(Clone, Copy, Default, PartialEq)]
struct Style {
    color: Option<u32>,
    back: Option<u32>,
    bold: bool,
    italic: bool,
    underline: bool,
    dim: bool,
}

impl Style {
    fn of(cell: &vt100::Cell, find: Find) -> Self {
        let mut style = Self {
            color: find(cell.fgcolor()),
            back: find(cell.bgcolor()),
            bold: cell.bold(),
            italic: cell.italic(),
            underline: cell.underline(),
            dim: cell.dim(),
        };
        if cell.inverse() {
            (style.color, style.back) = (
                Some(style.back.unwrap_or(0xffffff)),
                Some(style.color.unwrap_or(0)),
            );
        }
        style
    }

    fn css(self) -> String {
        let mut css = String::new();
        let mut color = |name, color: Option<u32>| {
            if let Some(color) = color {
                let _ = write!(css, "{name}: #{color:06x};");
            }
        };
        color("color", self.color);
        color("background-color", self.back);
        for (on, text) in [
            (self.bold, "font-weight: bold;"),
            (self.italic, "font-style: italic;"),
            (self.underline, "text-decoration: underline;"),
            (self.dim, "opacity: 0.5;"),
        ] {
            css.push_str(if on { text } else { "" });
        }
        css
    }
}

fn escape(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            ch => out.push(ch),
        }
    }
}

/// Some cells of a row. Empty ones at the end only count if they are colored.
fn row(screen: &Screen, row: u16, cols: Range<u16>, find: Find) -> String {
    let mut parts: Vec<(Style, String)> = vec![];
    for col in cols {
        let Some(cell) = screen.cell(row, col) else {
            break;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        let (style, text) = match cell.contents() {
            _ if Tile::of(cell).is_some() => (Style::default(), " "),
            "" => (Style::of(cell, find), " "),
            text => (Style::of(cell, find), text),
        };
        match parts.last_mut() {
            Some((last, letters)) if *last == style => letters.push_str(text),
            _ => parts.push((style, text.to_owned())),
        }
    }
    if let Some((style, text)) = parts.last_mut()
        && style.back.is_none()
        && !style.underline
    {
        text.truncate(text.trim_end().len());
        if text.is_empty() {
            parts.pop();
        }
    }
    let mut out = String::new();
    for (style, text) in parts {
        let css = style.css();
        match css.is_empty() {
            true => out.push_str("<span>"),
            false => {
                let _ = write!(out, "<span style=\"{css}\">");
            }
        }
        escape(&text, &mut out);
        out.push_str("</span>");
    }
    out
}

fn page(buffer: &mut Buffer, cells: Vec<Cells>, look: (&str, f32), find: Find) -> String {
    let (font, size) = look;
    let mut name = String::new();
    escape(&font.replace('\'', ""), &mut name);
    let mut out = format!(
        "<pre><div style=\"color: #000000; background-color: #ffffff; font-family: '{name}', monospace; font-size: {size}px;\">"
    );
    for (line, cols) in cells {
        let text = buffer.row(line, |screen, at| row(screen, at, cols, find));
        let _ = write!(out, "<div>{text}</div>");
    }
    out + "</div></pre>"
}

impl Terminal {
    fn colored(&self, cells: impl FnOnce(&mut Buffer) -> Vec<Cells>, cx: &App) -> Option<String> {
        let colors = cx.global::<Active>().terminal;
        let find = |color| match color {
            Color::Default => None,
            color => Some(colors.resolve(color, colors.fg, false)),
        };
        let look = (&*self.look.font.family, f32::from(self.look.size));
        let mut buffer = self.buffer();
        let cells = cells(&mut buffer);
        (!cells.is_empty()).then(|| page(&mut buffer, cells, look, &find))
    }

    pub fn selected_html(&self, cx: &App) -> Option<String> {
        self.colored(|buffer| buffer.selected_cells(), cx)
    }

    pub fn output_html(&self, command: &Command, cx: &App) -> Option<String> {
        let lines = command.output_rows()?;
        self.colored(
            |buffer| {
                let cols = buffer.screen().size().1;
                let lines = lines.start.max(buffer.oldest())..lines.end;
                lines.map(|line| (line, 0..cols)).collect()
            },
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> Buffer {
        let mut buffer = Buffer::new(4, 20, 10, mpsc::channel().0);
        buffer.process(text.as_bytes());
        buffer
    }

    fn html(buffer: &mut Buffer) -> String {
        let find = |color| match color {
            Color::Idx(slot) => Some(u32::from(slot)),
            _ => None,
        };
        let cells = buffer.selected_cells();
        let page = page(buffer, cells, ("Cas'cadia <", 14.), &find);
        let (head, rows) = page.split_once("\"><div>").unwrap();
        assert!(head.ends_with("font-family: 'Cascadia &lt;', monospace; font-size: 14px;"));
        rows.strip_suffix("</div></div></pre>").unwrap().to_owned()
    }

    #[test]
    fn colors_and_letters_that_mean_something_stay() {
        let text = "a <b> \x1b[1;31mred\x1b[m & \x1b[7mturned\x1b[m\r\n\x1b[42m  \x1b[m  \r\nlast";
        let mut buffer = buffer(text);
        buffer.select((0, 2)..(2, 2));
        let rows = [
            "<span>&lt;b&gt; </span><span style=\"color: #000001;font-weight: bold;\">red</span><span> &amp; </span><span style=\"color: #ffffff;background-color: #000000;\">turned</span>",
            "<span style=\"background-color: #000002;\">  </span>",
            "<span>la</span>",
        ];
        assert_eq!(html(&mut buffer), rows.join("</div><div>"));
    }

    #[test]
    fn a_block_has_the_same_columns_in_all_rows() {
        let mut buffer = buffer("abcdef\r\nghijkl\r\nmn");
        buffer.select_block((0, 1), (2, 3));
        let page = html(&mut buffer);
        assert_eq!(
            page,
            "<span>bc</span></div><div><span>hi</span></div><div><span>n</span>"
        );
        buffer.clear_selection();
        assert!(buffer.selected_cells().is_empty());
    }
}
