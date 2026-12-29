//! Which hovers stay while the mouse moves, where a hover goes, and what its
//! links may start.
use super::*;
use crate::host::Commands;
use completions::layout::Frame;

/// How far the mouse can move away from a hover and still seem to go there.
const TOLERANCE: f32 = 4.;
/// What stays free above and below a hover, and beside it.
const ABOVE: f32 = 30.;
const BELOW: f32 = 24.;
const BESIDE: f32 = 15.;
pub const NARROWEST: f32 = 150.;
/// The picker of a color has a least width.
pub const WITH_COLOR: f32 = 302.;

/// From a point to the nearest edge, or nothing inside.
pub fn distance(at: (f32, f32), frame: Frame) -> f32 {
    let along =
        |at: f32, start: f32, length: f32| ((at - start - length / 2.).abs() - length / 2.).max(0.);
    along(at.0, frame.x, frame.w).hypot(along(at.1, frame.y, frame.h))
}

/// Whether the mouse is on its way to a hover.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Way {
    pub start: Option<(f32, f32)>,
    closest: Option<f32>,
}

impl Way {
    pub fn from(start: Option<(f32, f32)>) -> Self {
        Self {
            start,
            closest: None,
        }
    }

    pub fn closer(&mut self, at: (f32, f32), frame: Frame) -> bool {
        // A hover from the keyboard has no place that the mouse comes from.
        let Some(start) = self.start else {
            self.start = Some(at);
            return false;
        };
        let closest = self.closest.unwrap_or_else(|| distance(start, frame));
        let now = distance(at, frame);
        let closer = now <= closest + TOLERANCE;
        self.closest = Some(if closer { closest.min(now) } else { closest });
        closer
    }
}

/// The largest size of a hover in an editor of this size.
pub fn largest(editor: (f32, f32), window: (f32, f32)) -> (f32, f32) {
    let wide = (editor.0 * 0.66).max(750.);
    let high = (editor.1 / 4.).max(250.);
    (wide.min(window.0 - 2. * BESIDE), high)
}

/// How much room the list in the hover of a debugger can take.
pub fn list_height(editor: f32) -> f32 {
    (editor * 0.55).max(266.)
}

pub struct Place {
    pub window: (f32, f32),
    /// The top and the bottom of the line.
    pub line: (f32, f32),
    /// Where the text under the mouse starts, and what the hover is about.
    pub anchor: f32,
    pub first: f32,
    /// The width of a wide letter, by which a hover reaches over its anchor.
    pub letter: f32,
    pub above: bool,
}

impl Place {
    /// Puts a hover of this size over or under its line. It gets lower if
    /// there is too little space. Tells whether it is over the line.
    pub fn of(&self, (w, h): (f32, f32)) -> (Frame, bool) {
        let over = (self.line.0 - ABOVE).max(0.);
        let under = (self.window.1 - self.line.1 - BELOW).max(0.);
        let h = h.min(over.max(under));
        let above = if self.above { h <= over } else { h > under };
        let x = self.first.max(self.anchor - w + self.letter);
        let x = x.min(self.window.0 - BESIDE - w).max(BESIDE);
        let y = if above { self.line.0 - h } else { self.line.1 };
        (Frame { x, y, w, h }, above)
    }
}

/// The command of a link and its arguments, if the text may start it.
pub fn command(link: &str, allowed: &Commands) -> Option<(String, Vec<Value>)> {
    let rest = link.strip_prefix("command:")?;
    let (id, query) = rest.split_once('?').unwrap_or((rest, ""));
    let decode = |text: &str| {
        let text = percent_encoding::percent_decode_str(text).decode_utf8();
        text.ok().map(|text| text.into_owned())
    };
    let id = decode(id)?;
    let free = match allowed {
        Commands::All(all) => *all,
        Commands::Some(ids) => ids.contains(&id),
    };
    if !free || id.is_empty() {
        return None;
    }
    let decoded = decode(query).and_then(|text| serde_json::from_str(&text).ok());
    let args = decoded.or_else(|| serde_json::from_str(query).ok());
    let args = match args {
        Some(Value::Array(args)) => args,
        Some(value) => vec![value],
        None => vec![],
    };
    Some((id, args))
}

/// A page that a click may open in the browser.
pub fn page(link: &str) -> Option<String> {
    let url = url::Url::parse(link).ok()?;
    matches!(url.scheme(), "http" | "https" | "mailto").then(|| url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: Frame = Frame {
        x: 100.,
        y: 100.,
        w: 200.,
        h: 50.,
    };

    #[test]
    fn a_hover_stays_while_the_mouse_comes_closer() {
        assert_eq!(distance((150., 120.), CARD), 0.);
        assert_eq!(distance((150., 170.), CARD), 20.);
        assert_eq!(distance((70., 190.), CARD), 50.);
        let mut way = Way::from(Some((150., 170.)));
        assert!(way.closer((150., 173.), CARD));
        assert!(way.closer((150., 165.), CARD));
        // The tolerance counts from the closest place.
        assert!(way.closer((150., 169.), CARD));
        assert!(!way.closer((150., 170.), CARD));
        assert!(way.closer((150., 160.), CARD));
        // The first move after the keyboard only tells where the mouse is.
        let mut way = Way::from(None);
        assert!(!way.closer((150., 170.), CARD));
        assert!(way.closer((150., 170.), CARD));
    }

    #[test]
    fn a_hover_goes_where_it_fits() {
        let place = |line: f32, above| Place {
            window: (1000., 600.),
            line: (line, line + 20.),
            anchor: 300.,
            first: 280.,
            letter: 14.,
            above,
        };
        let (frame, above) = place(200., true).of((250., 100.));
        assert_eq!((frame.x, frame.y, frame.h), (280., 100., 100.));
        assert!(above);
        // Too close to the top.
        let (frame, above) = place(100., true).of((250., 100.));
        assert_eq!((frame.y, above), (120., false));
        let (frame, above) = place(200., false).of((250., 100.));
        assert_eq!((frame.y, above), (220., false));
        let (frame, above) = place(500., false).of((250., 100.));
        assert_eq!((frame.y, above), (400., true));
        // Neither side has enough space.
        let (frame, above) = place(300., true).of((250., 400.));
        assert_eq!((frame.y, frame.h, above), (30., 270., true));
    }

    #[test]
    fn a_hover_starts_at_its_text_and_stays_in_the_window() {
        let place = |anchor: f32, first: f32| Place {
            window: (1000., 600.),
            line: (300., 320.),
            anchor,
            first,
            letter: 14.,
            above: true,
        };
        // A narrow one still touches the anchor.
        assert_eq!(place(500., 100.).of((150., 50.)).0.x, 364.);
        assert_eq!(place(500., 400.).of((150., 50.)).0.x, 400.);
        assert_eq!(place(950., 940.).of((400., 50.)).0.x, 585.);
        assert_eq!(place(5., 5.).of((400., 50.)).0.x, 15.);
        assert_eq!(largest((1000., 800.), (1200., 900.)), (750., 250.));
        assert_eq!(largest((2000., 1600.), (2100., 1700.)), (1320., 400.));
        assert_eq!(largest((400., 300.), (600., 400.)), (570., 250.));
    }

    #[test]
    fn links_start_only_commands_that_are_allowed() {
        let some = Commands::Some(vec!["a.b".into()]);
        let run = |link: &str, allowed| command(link, allowed);
        assert_eq!(run("command:a.b", &some), Some(("a.b".into(), vec![])));
        assert_eq!(run("command:c", &some), None);
        assert_eq!(run("command:a.b", &Commands::All(false)), None);
        assert_eq!(run("https://a.b", &Commands::All(true)), None);
        let all = Commands::All(true);
        let args = |link: &str| run(link, &all).unwrap().1;
        assert_eq!(args("command:c?%5B1%2C%22b%22%5D"), [json!(1), json!("b")]);
        assert_eq!(args(r#"command:c?{"a":"%20"}"#), [json!({"a":" "})]);
        assert_eq!(args(r#"command:c?["100%"]"#), [json!("100%")]);
        assert_eq!(args("command:c?no"), [] as [Value; 0]);
    }

    #[test]
    fn links_open_pages_only_in_the_browser() {
        let url = "https://a.example/x";
        assert_eq!(page(url).as_deref(), Some(url));
        assert_eq!(page("javascript:alert(1)"), None);
        assert_eq!(page("command:a"), None);
        assert_eq!(page("file:///a"), None);
    }
}
