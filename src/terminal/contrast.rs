//! Text that is hard to read gets a lighter or darker color. The steps are
//! those of xterm, so programs look the same as in VS Code.

fn luminance(color: u32) -> f64 {
    let [_, r, g, b] = color.to_be_bytes().map(|part| {
        let part = f64::from(part) / 255.;
        if part <= 0.03928 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    r * 0.2126 + g * 0.7152 + b * 0.0722
}

fn ratio(a: f64, b: f64) -> f64 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Go toward black or white until the contrast is enough.
fn go(mut fg: u32, back: f64, least: f64, darker: bool) -> (u32, f64) {
    loop {
        let now = ratio(luminance(fg), back);
        if now >= least || fg == if darker { 0 } else { 0xffffff } {
            return (fg, now);
        }
        let [_, r, g, b] = fg.to_be_bytes().map(|part| match darker {
            true => part - part.div_ceil(10),
            false => part + (255 - part).div_ceil(10),
        });
        fg = u32::from_be_bytes([0, r, g, b]);
    }
}

pub(super) fn readable(fg: u32, bg: u32, least: f64) -> u32 {
    let (front, back) = (luminance(fg), luminance(bg));
    if ratio(front, back) >= least {
        return fg;
    }
    let darker = front < back;
    let (first, reached) = go(fg, back, least, darker);
    if reached >= least {
        return first;
    }
    let (second, other) = go(fg, back, least, !darker);
    if reached > other { first } else { second }
}

/// Parts of boxes, blocks and prompts have to keep the color next to them.
pub(super) fn is_shape(ch: char) -> bool {
    matches!(ch, '\u{2500}'..='\u{259f}' | '\u{e0a4}'..='\u{e0d6}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: u32, b: u32) -> f64 {
        ratio(luminance(a), luminance(b))
    }

    #[test]
    fn colors_change_only_as_far_as_needed() {
        assert_eq!(contrast(0, 0xffffff), 21.);
        assert_eq!(readable(0x808080, 0, 4.5), 0x808080);
        assert_eq!(readable(0x123456, 0x123456, 1.), 0x123456);
        // The dark blue of old programs on black.
        let blue = readable(0x0000ee, 0, 4.5);
        assert!(contrast(blue, 0) >= 4.5 && contrast(blue, 0) < 5.5);
        let [_, r, g, b] = blue.to_be_bytes();
        assert!(b > r && r == g, "{blue:06x}");
        // Darker is not possible on a dark background, so it becomes lighter.
        let grey = readable(0x202020, 0x303030, 4.5);
        assert!(grey > 0x808080 && contrast(grey, 0x303030) >= 4.5);
        let yellow = readable(0xffff00, 0xffffff, 4.5);
        assert!(contrast(yellow, 0xffffff) >= 4.5);
        // Nothing can reach this on grey, so the best has to do.
        assert_eq!(readable(0x777777, 0x777777, 21.), 0);
    }

    #[test]
    fn drawings_keep_their_colors() {
        for ch in ['│', '█', '\u{e0b0}'] {
            assert!(is_shape(ch));
        }
        for ch in ['a', '|', '\u{e0a0}', '→'] {
            assert!(!is_shape(ch));
        }
    }
}
