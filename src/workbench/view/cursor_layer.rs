//! Cursors the text component cannot draw: blocks, underlines and wide bars.
//! Its own cursor is one pixel wide, so hide it and paint over the finished
//! line, with the character under a block in the opposite color.
use super::*;
use document::CursorStyle;
use fonts::Letters;
use gpui::{
    App, BorderStyle, Bounds, ContentMask, Hsla, Pixels, TextAlign, TextRun, canvas, fill, outline,
    point, rgba, size,
};
use gpui_kit::{
    base::input::{DiagnosticColors, InputEditorStyle},
    component::ActiveTheme,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::workbench) struct Shape {
    pub style: CursorStyle,
    /// The width of a bar in pixels, or 0 for the usual one.
    pub width: f32,
    /// Its height in pixels, or 0 for that of the line.
    pub height: f32,
    pub glide: Glide,
    pub blinking: Blinking,
}

/// What a cursor does while nobody types.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::workbench) enum Blinking {
    Flat,
    Solid,
    /// It fades.
    Smooth,
    /// The same, but more slowly.
    Phase,
    /// It gets smaller and larger.
    Expand,
}

/// When the cursor moves to its new place over several frames.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::workbench) enum Glide {
    Never,
    /// Unless the text has changed.
    Moved,
    Always,
}

impl Shape {
    /// Where nobody can type, a cursor does not blink.
    pub(in crate::workbench) fn at_rest(self, editor: &EditorState) -> Self {
        match editor.is_editable() {
            true => self,
            false => Self {
                blinking: Blinking::Solid,
                ..self
            },
        }
    }

    /// Whether the text component's own cursor already looks like this.
    pub(in crate::workbench) fn is_native(self) -> bool {
        if self.height > 0. || self.glide != Glide::Never || self.blinking != Blinking::Flat {
            return false;
        }
        match self.style {
            CursorStyle::LineThin => true,
            CursorStyle::Line => self.width <= 1.,
            _ => false,
        }
    }
}

/// The text component keeps its blinking to itself but redraws the editor
/// whenever it changes, so work out the same phase from the last activity.
#[derive(Clone, Default)]
pub(in crate::workbench) struct Blink(Rc<Cell<Option<(Activity, Instant)>>>);

type Activity = (gpui::EntityId, usize, usize, usize);

const PAUSE: u128 = 300;
const INTERVAL: u128 = 500;
// Redraws come a little after the change they follow.
const EARLY: u128 = 100;
/// How often a cursor fades or changes its size before it stays as it is.
const TURNS: u128 = 20;

fn shown(elapsed: u128) -> bool {
    let elapsed = elapsed + EARLY;
    elapsed < PAUSE || (elapsed - PAUSE) / INTERVAL % 2 == 1
}

/// How a cursor looks at one moment.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Look {
    alpha: f32,
    /// The part of its height.
    tall: f32,
    /// The next frame looks different.
    changes: bool,
}

impl Look {
    const PLAIN: Self = Self {
        alpha: 1.,
        tall: 1.,
        changes: false,
    };
}

impl Blinking {
    fn parse(value: &serde_json::Value) -> Self {
        match value.as_str() {
            Some("solid") => Self::Solid,
            Some("smooth") => Self::Smooth,
            Some("phase") => Self::Phase,
            Some("expand") => Self::Expand,
            _ => Self::Flat,
        }
    }

    /// The same movements as in VS Code. Between two parts of a turn, the
    /// cursor goes away, and the next turn brings it back.
    fn look(self, elapsed: u128) -> Look {
        let (from, to) = match self {
            Self::Smooth => (0.2, 0.6),
            Self::Phase => (0.2, 0.9),
            Self::Expand => (0.2, 0.8),
            Self::Solid => return Look::PLAIN,
            Self::Flat => {
                let alpha = f32::from(u8::from(shown(elapsed)));
                return Look {
                    alpha,
                    ..Look::PLAIN
                };
            }
        };
        let Some(time) = elapsed.checked_sub(INTERVAL) else {
            return Look {
                changes: true,
                ..Look::PLAIN
            };
        };
        let (turn, part) = (time / INTERVAL, (time % INTERVAL) as f32 / INTERVAL as f32);
        if turn >= TURNS {
            return Look::PLAIN;
        }
        let part = if turn % 2 == 1 { 1. - part } else { part };
        let gone = ((part - from) / (to - from)).clamp(0., 1.);
        let left = 1. - gone * gone * (3. - 2. * gone);
        let (alpha, tall) = match self {
            Self::Expand => (1., left),
            _ => (left, 1.),
        };
        Look {
            alpha,
            tall,
            changes: true,
        }
    }
}

impl Blink {
    /// The milliseconds since something has changed.
    fn time(&self, id: gpui::EntityId, editor: &EditorState) -> u128 {
        let range = editor.selected_range();
        let activity = (id, range.start, range.end, editor.text().len());
        match self.0.get() {
            Some((last, since)) if last == activity => since.elapsed().as_millis(),
            _ => {
                self.0.set(Some((activity, Instant::now())));
                0
            }
        }
    }
}

const DURATION: f32 = 0.08;
pub(in crate::workbench) const BLINKING: &str = "editor.cursorBlinking";

/// Cursors on their way, relative to the text, so that scrolling does not
/// move them.
struct Trip {
    id: gpui::EntityId,
    length: usize,
    from: Vec<Bounds<Pixels>>,
    to: Vec<Bounds<Pixels>>,
    since: Instant,
}

impl Trip {
    /// Where the cursors are, and whether they still move.
    fn now(&self) -> (Vec<Bounds<Pixels>>, bool) {
        let time = self.since.elapsed().as_secs_f32() / DURATION;
        if time >= 1. {
            return (self.to.clone(), false);
        }
        let done = 1. - (1. - time).powi(3);
        let mix = |from: Pixels, to: Pixels| from + (to - from) * done;
        let places = self.from.iter().zip(&self.to).map(|(from, to)| {
            Bounds::new(
                point(mix(from.left(), to.left()), mix(from.top(), to.top())),
                size(
                    mix(from.size.width, to.size.width),
                    mix(from.size.height, to.size.height),
                ),
            )
        });
        (places.collect(), true)
    }
}

#[derive(Clone, Default)]
pub(in crate::workbench) struct Trips(Rc<RefCell<Option<Trip>>>);

impl Trips {
    fn follow(
        &self,
        id: gpui::EntityId,
        length: usize,
        glide: Glide,
        to: Vec<Bounds<Pixels>>,
    ) -> (Vec<Bounds<Pixels>>, bool) {
        let mut last = self.0.borrow_mut();
        let from = match last.as_ref() {
            Some(trip) if trip.id == id && trip.to == to && trip.length == length => {
                return trip.now();
            }
            Some(trip)
                if trip.id == id
                    && trip.to.len() == to.len()
                    && (glide == Glide::Always || trip.length == length) =>
            {
                trip.now().0
            }
            _ => to.clone(),
        };
        let trip = last.insert(Trip {
            id,
            length,
            from,
            to,
            since: Instant::now(),
        });
        if trip.from == trip.to {
            return (trip.to.clone(), false);
        }
        trip.now()
    }
}

/// The character after a caret, or nothing at the end of a line.
fn grapheme(text: &gpui_kit::component::input::Rope, caret: usize) -> String {
    let near = text
        .slice(caret..text.len())
        .chars()
        .take(32)
        .take_while(|c| !matches!(c, '\n' | '\r'))
        .collect::<String>();
    near.graphemes(true).next().unwrap_or_default().to_owned()
}

fn opposite(color: u32) -> u32 {
    !color | 0xff
}

fn color(cx: &App) -> u32 {
    theme::ink(cx, "editorCursor.foreground", 0xaeafadff, 0x000000ff)
}

// The component assigns this style whenever it renders. There is no way to
// change one color, so repeat the rest of it.
pub(super) fn style(hide_caret: bool, lines: &lines::Lines, cx: &App) -> InputEditorStyle {
    let theme = cx.theme();
    let style = &theme.highlight_theme.style;
    let clear = Hsla::transparent_black();
    let problem = |kind: &str| {
        let [text, border] = ["foreground", "border"].map(|part| format!("editor{kind}.{part}"));
        match lines.underline {
            true => theme::first_line(cx, &[&text, &border]).into(),
            false => clear,
        }
    };
    let background = style.editor_background.unwrap_or(theme.background);
    InputEditorStyle {
        foreground: theme.foreground,
        muted_foreground: theme.muted_foreground,
        background,
        border: theme.border,
        // The selection layer draws these. Fully transparent means unset.
        selection: Hsla {
            a: f32::MIN_POSITIVE,
            ..theme.selection
        },
        caret: if hide_caret {
            // Fully transparent means unset.
            Hsla {
                a: f32::MIN_POSITIVE,
                ..theme.caret
            }
        } else {
            rgba(color(cx)).into()
        },
        diagnostics: DiagnosticColors {
            error: problem("Error"),
            warning: problem("Warning"),
            info: problem("Info"),
            hint: problem("Hint"),
        },
        highlight_styles: theme.highlight_theme.clone(),
        editor_invisible: style.editor_invisible,
        // What is behind the lines is painted before the editor.
        editor_active_line: None,
        editor_gutter_background: Some(clear),
        fold_icon_renderer: Some(lines::no_fold_icon()),
    }
}

pub(in crate::workbench) fn layer(
    state: &Entity<EditorState>,
    shape: Shape,
    letters: &Letters,
    blink: &Blink,
    trips: &Trips,
) -> Option<impl IntoElement + use<>> {
    if shape.is_native() {
        return None;
    }
    let (state, letters) = (state.clone(), letters.clone());
    let (blink, trips) = (blink.clone(), trips.clone());
    Some(
        canvas(
            |_, _, _| (),
            move |_, _, w, cx| {
                let editor = state.read(cx);
                // Desktop checks run behind the user's own windows.
                if !editor.focus_handle(cx).is_focused(w)
                    || !(w.is_window_active() || services::smoke_test())
                    || editor.is_composing()
                {
                    return;
                }
                let time = blink.time(state.entity_id(), editor);
                let look = match shape.blinking {
                    Blinking::Flat if cx.theme().cursor_blink.is_steady() => Look::PLAIN,
                    // Without movements, the redraws of the component do.
                    Blinking::Solid => Look::PLAIN,
                    _ if cx.reduce_motion() => Blinking::Flat.look(time),
                    blinking => blinking.look(time),
                };
                if look.changes {
                    w.request_animation_frame();
                }
                if look.alpha == 0. || look.tall == 0. {
                    return;
                }
                let Some(layout) = guide_layer::Layout::new(editor, &letters, w) else {
                    return;
                };
                let color = color(cx);
                let under = match theme::ink(cx, "editorCursor.background", 0, 0) {
                    0 => opposite(color),
                    under => under,
                };
                let mut cursors = Vec::new();
                for (range, reversed) in editor.selections() {
                    let caret = if reversed { range.start } else { range.end };
                    let text = grapheme(editor.text(), caret);
                    if let Some(bounds) = editor.range_to_bounds(&(caret..caret + text.len())) {
                        let shown = place(shape, bounds, &text, layout.cell, layout.height, w);
                        cursors.push((bounds, text, shown));
                    }
                }
                for (_, _, shown) in &mut cursors {
                    let less = shown.size.height * (1. - look.tall);
                    shown.origin.y += less / 2.;
                    shown.size.height -= less;
                }
                let color = Hsla {
                    a: look.alpha * Hsla::from(rgba(color)).a,
                    ..rgba(color).into()
                };
                let mut moving = false;
                if shape.glide != Glide::Never && !cx.reduce_motion() {
                    let scroll = editor.scroll_offset();
                    let to = cursors
                        .iter()
                        .map(|(_, _, shown)| Bounds::new(shown.origin - scroll, shown.size))
                        .collect();
                    let length = editor.text().len();
                    let (places, still) = trips.follow(state.entity_id(), length, shape.glide, to);
                    for (cursor, place) in cursors.iter_mut().zip(places) {
                        cursor.2 = Bounds::new(place.origin + scroll, place.size);
                    }
                    moving = still;
                }
                w.with_content_mask(
                    Some(ContentMask {
                        bounds: layout.clip,
                    }),
                    |w| {
                        for (bounds, text, shown) in cursors {
                            if shape.style == CursorStyle::BlockOutline {
                                w.paint_quad(outline(shown, color, BorderStyle::Solid));
                                continue;
                            }
                            w.paint_quad(fill(shown, color));
                            let covers = shape.style == CursorStyle::Block
                                || shape.style == CursorStyle::Line && shown.size.width > px(2.);
                            if moving || !covers || text.trim().is_empty() {
                                continue;
                            }
                            let run = TextRun {
                                len: text.len(),
                                font: letters.font.clone(),
                                color: Hsla {
                                    a: look.alpha,
                                    ..rgba(under).into()
                                },
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let line =
                                w.text_system()
                                    .shape_line(text.into(), letters.size, &[run], None);
                            w.with_content_mask(Some(ContentMask { bounds: shown }), |w| {
                                let _ = line.paint(
                                    bounds.origin,
                                    layout.height,
                                    TextAlign::Left,
                                    None,
                                    w,
                                    cx,
                                );
                            });
                        }
                    },
                );
                if moving {
                    w.request_animation_frame();
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
}

/// The cursors of a cell that another one with the keyboard types for. They
/// don't blink.
pub(in crate::workbench) fn elsewhere(
    state: &Entity<EditorState>,
    shape: Shape,
    letters: &Letters,
) -> impl IntoElement + use<> {
    let (state, letters) = (state.clone(), letters.clone());
    canvas(
        |_, _, _| (),
        move |_, _, w, cx| {
            let editor = state.read(cx);
            let Some(layout) = guide_layer::Layout::new(editor, &letters, w) else {
                return;
            };
            let color = rgba(color(cx));
            let mask = ContentMask {
                bounds: layout.clip,
            };
            w.with_content_mask(Some(mask), |w| {
                for (range, reversed) in editor.selections() {
                    let caret = if reversed { range.start } else { range.end };
                    let text = grapheme(editor.text(), caret);
                    let Some(bounds) = editor.range_to_bounds(&(caret..caret + text.len())) else {
                        continue;
                    };
                    let place = place(shape, bounds, &text, layout.cell, layout.height, w);
                    // A block would hide its letter.
                    match shape.style {
                        CursorStyle::Block | CursorStyle::BlockOutline => {
                            w.paint_quad(outline(place, color, BorderStyle::Solid));
                        }
                        _ => w.paint_quad(fill(place, color)),
                    }
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn place(
    shape: Shape,
    character: Bounds<Pixels>,
    text: &str,
    cell: Pixels,
    height: Pixels,
    w: &Window,
) -> Bounds<Pixels> {
    let origin = character.origin;
    let wide = character.size.width;
    // The end of a line and a tab are one cell wide, like a letter. A wrapped
    // character reports a box across two rows.
    let width = if text == "\t" || wide < px(1.) || character.size.height > height {
        cell
    } else {
        wide
    };
    match shape.style {
        CursorStyle::Line => {
            let width = if shape.width > 0. { shape.width } else { 2. };
            let width = px(width).min(cell);
            let shift = if width >= px(2.) { px(1.) } else { px(0.) };
            let (origin, tall) = (origin - point(shift, px(0.)), tall(shape, height));
            Bounds::new(
                origin + point(px(0.), (height - tall) / 2.),
                size(width, tall),
            )
        }
        CursorStyle::LineThin => {
            let tall = tall(shape, height);
            let top = (height - tall) / 2.;
            Bounds::new(origin + point(px(0.), top), size(px(1.), tall))
        }
        CursorStyle::Underline | CursorStyle::UnderlineThin => {
            let thick = if shape.style == CursorStyle::Underline {
                px(2.)
            } else {
                px(1. / w.scale_factor()).max(px(1.))
            };
            Bounds::new(origin + point(px(0.), height - thick), size(width, thick))
        }
        _ => Bounds::new(origin, size(width, height)),
    }
}

/// The height of a bar, which is in the middle of its line.
fn tall(shape: Shape, height: Pixels) -> Pixels {
    if shape.height > 0. {
        px(shape.height).min(height)
    } else {
        height
    }
}

impl Workbench {
    pub(in crate::workbench) fn cursor_shape(
        &self,
        path: Option<&Path>,
        language: &str,
        chosen: Option<CursorStyle>,
    ) -> Shape {
        let option = |key| CursorStyle::parse(self.settings.at(path, key, language));
        let style = if self.typing.overtype {
            option("editor.overtypeCursorStyle").unwrap_or(CursorStyle::Block)
        } else {
            chosen
                .or_else(|| option("editor.cursorStyle"))
                .unwrap_or_default()
        };
        let size = |key| {
            let value = self.settings.at(path, key, language).as_f64();
            value.map_or(0., |size| size.clamp(0., 100.) as f32)
        };
        Shape {
            style,
            width: size("editor.cursorWidth"),
            height: size("editor.cursorHeight"),
            glide: match self
                .settings
                .at(path, "editor.cursorSmoothCaretAnimation", language)
                .as_str()
            {
                Some("on") => Glide::Always,
                Some("explicit") => Glide::Moved,
                _ => Glide::Never,
            },
            blinking: Blinking::parse(self.settings.at(path, BLINKING, language)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blinking_follows_the_component_even_when_redraws_are_late() {
        // Its cursor hides after 300 ms and then changes every 500 ms.
        for (elapsed, visible) in [
            (0, true),
            (150, true),
            (300, false),
            (320, false),
            (800, true),
            (830, true),
            (1300, false),
            (1799, true),
        ] {
            assert_eq!(shown(elapsed), visible, "{elapsed}");
        }
    }

    #[test]
    fn cursors_fade_and_grow_like_in_vs_code() {
        use Blinking::*;
        assert!([Smooth, Phase, Expand].iter().all(|way| {
            let first = way.look(499);
            first.alpha == 1. && first.tall == 1. && first.changes
        }));
        let alpha = |way: Blinking, time| (way.look(time).alpha * 100.).round();
        // Away after 60 or 90 of 100, and back in the next turn.
        assert_eq!(
            [600, 700, 800, 999].map(|t| alpha(Smooth, t)),
            [100., 50., 0., 0.]
        );
        assert_eq!(
            [1000, 1200, 1300, 1499].map(|t| alpha(Smooth, t)),
            [0., 0., 50., 100.]
        );
        assert_eq!([600, 775, 950].map(|t| alpha(Phase, t)), [100., 50., 0.]);
        let grown = Expand.look(750);
        assert_eq!((grown.alpha, (grown.tall * 100.).round()), (1., 50.));
        assert!(Smooth.look(10_499).changes);
        assert_eq!(Smooth.look(10_500), Look::PLAIN);
        assert_eq!(Solid.look(300), Look::PLAIN);
        assert_eq!(Flat.look(300).alpha, 0.);
    }

    #[test]
    fn cursors_glide_to_a_new_place_unless_the_text_changed() {
        let id = |id| gpui::EntityId::from(id);
        let at = |x: f32| vec![Bounds::new(point(px(x), px(0.)), size(px(1.), px(20.)))];
        let trips = Trips::default();
        let follow = |editor: u64, length, glide, x| trips.follow(id(editor), length, glide, at(x));
        assert_eq!(follow(1, 5, Glide::Moved, 0.), (at(0.), false));
        let (places, moving) = follow(1, 5, Glide::Moved, 100.);
        assert!(moving && places[0].left() < px(50.));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(follow(1, 5, Glide::Moved, 100.), (at(100.), false));
        assert_eq!(follow(1, 6, Glide::Moved, 200.), (at(200.), false));
        assert!(follow(1, 7, Glide::Always, 300.).1);
        assert_eq!(follow(2, 7, Glide::Always, 0.), (at(0.), false));
    }

    #[test]
    fn a_block_covers_one_whole_character() {
        let text = gpui_kit::component::input::Rope::from("a👨‍👩‍👧b\r\n\tc");
        let family = "👨‍👩‍👧";
        assert_eq!(grapheme(&text, 0), "a");
        assert_eq!(grapheme(&text, 1), family);
        assert_eq!(grapheme(&text, 1 + family.len()), "b");
        assert_eq!(grapheme(&text, 2 + family.len()), "");
        assert_eq!(grapheme(&text, 4 + family.len()), "\t");
        assert_eq!(grapheme(&text, text.len()), "");
    }

    #[test]
    fn colors_under_a_block_are_opposite() {
        assert_eq!(opposite(0xaeafadff), 0x515052ff);
        assert_eq!(opposite(0x000000ff), 0xffffffff);
    }
}
