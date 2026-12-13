//! Project editor display rows into a moving (proportional) or compressed
//! (fit/fill) strip. Keep offsets in f64 until the final screen translation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Size {
    Proportional,
    Fit,
    Fill,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct View {
    pub row: f64,
    pub first: f64,
    pub thumb: f64,
    pub length: f64,
    pub stride: usize,
    pub track: f64,
    pub maximum: f64,
    pub scroll: f64,
    line: f64,
    height: f64,
}

impl View {
    pub fn new(
        height: f64,
        line: f64,
        content: f64,
        offset: f64,
        size: Size,
        scale: usize,
    ) -> Option<Self> {
        if height < 1.
            || line <= 0.
            || content <= 0.
            || ![height, line, content, offset]
                .into_iter()
                .all(f64::is_finite)
        {
            return None;
        }
        let fit = height * line / content;
        let normal = 2. * scale as f64;
        let row = match size {
            Size::Proportional => normal,
            Size::Fit => normal.min(fit),
            Size::Fill => fit.min(8.),
        };
        let total = content / line * row;
        let track = height.min(total);
        let maximum = (content - height).max(0.);
        let scroll = (-offset).clamp(0., maximum);
        let progress = if maximum > 0. { scroll / maximum } else { 0. };
        let first = (total - track) * progress;
        let length = track.min((height / line * row).max(8.));
        // A compressed strip visits at most one sample per screen point,
        // even for many millions of folded/wrapped display rows.
        let stride = (1. / row).max(track / row / 2048.).ceil().max(1.) as usize;
        Some(Self {
            row,
            first,
            thumb: (track - length) * progress,
            length,
            stride,
            track,
            maximum,
            scroll,
            line,
            height,
        })
    }

    pub fn y(&self, row: usize) -> f64 {
        row as f64 * self.row - self.first
    }

    pub fn press(&self, y: f64) -> f64 {
        if (self.thumb..self.thumb + self.length).contains(&y) {
            return self.scroll;
        }
        // Center the display row under the pointer. On very long documents
        // the strip only shows part of the file, so this is not a percentage.
        ((y + self.first) / self.row * self.line - self.height / 2.).clamp(0., self.maximum)
    }

    pub fn moved(&self, start: f64, dy: f64) -> f64 {
        let travel = self.track - self.length;
        if travel <= 0. {
            return start;
        }
        (start + dy / travel * self.maximum).clamp(0., self.maximum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportional_clicks_and_drags_have_distinct_mappings() {
        let view = View::new(600., 20., 20000., 0., Size::Proportional, 1).unwrap();
        assert_eq!(view.length, 60.);
        assert_eq!(view.press(15.), 0.);
        assert_eq!(view.press(300.), 2700.);
        assert_eq!(view.moved(0., 540.), 19400.);
        assert_eq!(view.moved(0., 270.), 9700.);
        let mid = View::new(600., 20., 20000., -9700., Size::Proportional, 1).unwrap();
        assert_eq!(mid.y(500), 300.);
        assert_eq!(mid.press(300.), 9700.);
        assert_eq!(mid.press(200.), 8700.);
        assert_eq!(mid.moved(9700., -900.), 0.);
        let end = View::new(600., 20., 20000., -19400., Size::Proportional, 1).unwrap();
        assert_eq!(end.y(1000), 600.);
        assert_eq!(end.thumb, 540.);
    }

    #[test]
    fn fit_and_fill_preserve_extremes_and_bound_sampling() {
        let view = View::new(600., 20., 2_000_000_000., -1e10, Size::Fit, 2).unwrap();
        assert!((view.y(100_000_000) - 600.).abs() < 0.001);
        assert!(view.track / (view.stride as f64 * view.row) <= 601.);
        assert_eq!(view.press(599.), view.maximum);
        assert_eq!(view.press(0.), 0.);
        assert_eq!(view.thumb + view.length, view.track);
        let short = View::new(600., 20., 2000., 0., Size::Fit, 1).unwrap();
        assert_eq!(short.track, 200.);
        assert_eq!(short.press(598.), 1400.);
        let fill = View::new(600., 20., 2000., 0., Size::Fill, 1).unwrap();
        assert_eq!(fill.track, 600.);
        assert_eq!(fill.press(300.), 700.);
        assert!(View::new(0., 20., 2000., 0., Size::Fill, 1).is_none());
        let fixed = View::new(600., 20., 300., 0., Size::Fit, 1).unwrap();
        assert_eq!(fixed.moved(fixed.press(280.), 400.), 0.);
    }
}
