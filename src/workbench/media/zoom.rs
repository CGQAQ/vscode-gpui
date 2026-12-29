//! Where a picture lies in its viewer: its size, and what is scrolled away.
use crate::workbench::locale::say;
use serde::{Deserialize, Serialize};

const LEVELS: [f32; 18] = [
    0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1., 1.5, 2., 3., 5., 7., 10., 15., 20.,
];
const LEAST: f32 = LEVELS[0];
const MOST: f32 = LEVELS[LEVELS.len() - 1];
/// How much one notch of the wheel changes.
const NOTCH: f32 = 0.075;

/// The choices of Select Zoom Level.
pub const CHOICES: [Scale; 7] = [
    Scale::Times(10.),
    Scale::Times(5.),
    Scale::Times(2.),
    Scale::Times(1.),
    Scale::Times(0.5),
    Scale::Times(0.2),
    Scale::Fit,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Scale {
    /// The whole picture is in the viewer.
    #[default]
    Fit,
    Times(f32),
}

impl Scale {
    pub fn label(self) -> String {
        match self {
            Self::Fit => say("Whole Image").into(),
            Self::Times(times) => format!("{}%", (times * 100.).round()),
        }
    }
}

/// What to keep when a picture is closed, moved or loaded again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub scale: Scale,
    /// The part of the picture that is out of sight on the left and above.
    pub x: f32,
    pub y: f32,
}

/// All sizes are in logical pixels, each as width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub view: [f32; 2],
    /// The picture at 100%.
    pub picture: [f32; 2],
    /// The space around a whole picture.
    pub margin: f32,
    /// A drawing without a size of its own fills the viewer.
    pub grows: bool,
}

impl Room {
    fn fit(&self) -> f32 {
        let [across, down] =
            [0, 1].map(|i| (self.view[i] - 2. * self.margin).max(1.) / self.picture[i].max(1.));
        let scale = across.min(down);
        if self.grows { scale } else { scale.min(1.) }
    }

    pub fn times(&self, scale: Scale) -> f32 {
        match scale {
            Scale::Fit => self.fit(),
            Scale::Times(times) => times,
        }
    }

    /// The size of the picture on the screen.
    pub fn size(&self, scale: Scale) -> [f32; 2] {
        let times = self.times(scale);
        self.picture.map(|side| side * times)
    }

    /// How far it can be scrolled.
    pub fn reach(&self, scale: Scale) -> [f32; 2] {
        let size = self.size(scale);
        match scale {
            Scale::Fit => [0., 0.],
            Scale::Times(_) => [0, 1].map(|i| (size[i] - self.view[i]).max(0.)),
        }
    }

    /// Where the picture starts in the viewer. A small one is in the middle.
    pub fn origin(&self, view: View) -> [f32; 2] {
        let size = self.size(view.scale);
        let View { x, y, .. } = self.within(view);
        [(0, x), (1, y)].map(|(i, scroll)| ((self.view[i] - size[i]) / 2.).max(0.) - scroll)
    }

    pub fn within(&self, view: View) -> View {
        let [x, y] = self.reach(view.scale);
        View {
            x: view.x.clamp(0., x),
            y: view.y.clamp(0., y),
            ..view
        }
    }

    /// Change the scale. What is in the middle stays there.
    pub fn zoom(&self, view: View, scale: Scale) -> View {
        let Scale::Times(times) = scale else {
            return View::default();
        };
        let scale = Scale::Times(times.clamp(LEAST, MOST));
        let (old, new) = (self.size(view.scale), self.size(scale));
        let before = self.within(view);
        let [x, y] = [(0, before.x), (1, before.y)].map(|(i, scroll)| {
            let all = old[i].max(self.view[i]);
            let middle = (scroll + self.view[i] / 2.) / all.max(1.);
            new[i].max(self.view[i]) * middle - self.view[i] / 2.
        });
        self.within(View { scale, x, y })
    }

    /// The next of the fixed steps.
    pub fn step(&self, view: View, larger: bool) -> View {
        let now = self.times(view.scale);
        let next = if larger {
            LEVELS.into_iter().find(|level| *level > now)
        } else {
            LEVELS.into_iter().rev().find(|level| *level < now)
        };
        let next = next.unwrap_or(if larger { MOST } else { LEAST });
        self.zoom(view, Scale::Times(next))
    }

    pub fn wheel(&self, view: View, larger: bool) -> View {
        let by = if larger { NOTCH } else { -NOTCH };
        self.zoom(view, Scale::Times(self.times(view.scale) * (1. + by)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(picture: [f32; 2]) -> Room {
        Room {
            view: [420., 220.],
            picture,
            margin: 10.,
            grows: false,
        }
    }

    fn view(times: f32, x: f32, y: f32) -> View {
        View {
            scale: Scale::Times(times),
            x,
            y,
        }
    }

    #[test]
    fn a_whole_picture_keeps_a_margin_and_never_grows() {
        let large = room([800., 200.]);
        assert_eq!(large.times(Scale::Fit), 0.5);
        assert_eq!(large.origin(View::default()), [10., 60.]);
        let small = room([20., 10.]);
        assert_eq!(small.times(Scale::Fit), 1.);
        assert_eq!(small.origin(View::default()), [200., 105.]);
        let drawing = Room {
            grows: true,
            ..small
        };
        assert_eq!(drawing.times(Scale::Fit), 20.);
        assert_eq!(small.reach(Scale::Fit), [0., 0.]);
    }

    #[test]
    fn steps_go_from_the_shown_size_to_the_next_level() {
        let room = room([800., 200.]);
        let next = |view, larger| match room.step(view, larger).scale {
            Scale::Times(times) => times,
            Scale::Fit => panic!("still whole"),
        };
        assert_eq!(next(View::default(), true), 0.6);
        assert_eq!(next(View::default(), false), 0.4);
        assert_eq!(next(view(1., 0., 0.), true), 1.5);
        assert_eq!(next(view(0.97, 0., 0.), true), 1.);
        assert_eq!(next(view(20., 0., 0.), true), 20.);
        assert_eq!(next(view(0.1, 0., 0.), false), 0.1);
        assert_eq!(
            room.wheel(view(1., 0., 0.), true).scale,
            Scale::Times(1.075)
        );
        assert_eq!(
            room.wheel(view(1., 0., 0.), false).scale,
            Scale::Times(0.925)
        );
        assert_eq!(room.wheel(view(20., 0., 0.), true).scale, Scale::Times(20.));
    }

    #[test]
    fn zooming_keeps_the_middle_and_stays_inside() {
        let room = room([800., 200.]);
        let twice = room.zoom(View::default(), Scale::Times(2.));
        // 1600 × 400, seen from its middle.
        assert_eq!(twice, view(2., 590., 90.));
        assert_eq!(room.origin(twice), [-590., -90.]);
        let corner = room.zoom(view(2., 0., 0.), Scale::Times(4.));
        assert!((corner.x - 210.).abs() < 0.01 && (corner.y - 110.).abs() < 0.01);
        assert_eq!(room.within(view(1., 9000., 5.)), view(1., 380., 0.));
        assert_eq!(room.zoom(twice, Scale::Fit), View::default());
    }

    #[test]
    fn labels_are_whole_percents() {
        let labels = CHOICES.map(Scale::label);
        assert_eq!(
            labels,
            ["1000%", "500%", "200%", "100%", "50%", "20%", "Whole Image"]
        );
        assert_eq!(Scale::Times(1.075).label(), "108%");
    }
}
