//! The size and the place of the box, which all windows of a profile share.
use super::*;
use anyhow::Result;
use std::fs;

const FILE: &str = "modal-editor.json";
const LEAST: [f32; 2] = [400., 300.];
const USUAL: [f32; 2] = [1400., 900.];
/// Around a maximized box.
const MARGIN: f32 = 16.;
/// How near the middle a moved box goes back to it.
const SNAP: f32 = 20.;

/// The window, and the part at its top that the box leaves free.
#[derive(Clone, Copy, Debug)]
pub(in crate::workbench) struct Room {
    pub size: [f32; 2],
    pub top: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Frame {
    pub at: [f32; 2],
    pub size: [f32; 2],
}

impl Room {
    fn free(&self) -> [f32; 2] {
        [self.size[0], (self.size[1] - self.top).max(0.)]
    }

    fn usual(&self) -> [f32; 2] {
        let free = self.free();
        [0, 1].map(|axis| (free[axis] * 0.8).min(USUAL[axis]))
    }

    fn centered(&self, size: [f32; 2]) -> Frame {
        let [x, y] = [0, 1].map(|axis| (self.size[axis] - size[axis]) / 2.);
        Frame {
            at: [x.max(0.), y.max(self.top)],
            size,
        }
    }

    fn inside(&self, frame: Frame) -> Frame {
        let low = [0., self.top];
        let most = [0, 1].map(|axis| (self.size[axis] - frame.size[axis]).max(low[axis]));
        let at = [0, 1].map(|axis| frame.at[axis].clamp(low[axis], most[axis]));
        Frame { at, ..frame }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Memory {
    pub maximized: bool,
    size: Option<[f32; 2]>,
    position: Option<[f32; 2]>,
}

impl Memory {
    fn is_valid(&self) -> bool {
        let known = |pair: Option<[f32; 2]>, least: f32| {
            (pair.iter().flatten()).all(|n| (least..=100_000.).contains(n))
        };
        known(self.size, 1.) && known(self.position, 0.)
    }

    fn read(dir: &Path) -> Option<Self> {
        let text = fs::read_to_string(dir.join(FILE)).ok()?;
        serde_json::from_str(&text).ok().filter(Self::is_valid)
    }

    pub fn write(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        crate::small_file::write(file.as_file_mut(), self)?;
        Ok(document::replace(file, &dir.join(FILE))?)
    }

    pub fn load() -> Self {
        (settings::profile().ok())
            .and_then(|dir| Self::read(&dir))
            .unwrap_or_default()
    }

    pub fn frame(&self, room: Room) -> Frame {
        let free = room.free();
        if self.maximized {
            let height = free[1] - room.top.max(MARGIN);
            return room.centered([(free[0] - MARGIN).max(0.), height.max(0.)]);
        }
        let size = self.size.unwrap_or_else(|| room.usual());
        let size = [0, 1].map(|axis| size[axis].min(free[axis]));
        match self.position {
            Some(at) => room.inside(Frame { at, size }),
            None => room.centered(size),
        }
    }

    /// Take over what the mouse did. False if it only clicked.
    pub fn follow(&mut self, hold: &Hold, room: Room) -> bool {
        if !hold.moved {
            return false;
        }
        let middle = room.centered(hold.frame.size);
        self.position = (hold.frame != middle).then_some(hold.frame.at);
        if hold.edge != Edge::HEADER {
            self.size = Some(hold.frame.size);
        }
        true
    }

    /// The header maximizes a box that already has its usual size.
    pub fn restore(&mut self, header: bool) {
        let usual = !self.maximized && self.size.is_none() && self.position.is_none();
        *self = Self {
            maximized: header && usual,
            ..Self::default()
        };
    }
}

/// What the mouse holds: the header, or an edge or corner of the box. The
/// numbers say which end of each axis moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Edge(pub [i8; 2]);

impl Edge {
    pub const HEADER: Self = Self([0, 0]);
    pub const ALL: [Self; 8] = [
        Self([-1, 0]),
        Self([1, 0]),
        Self([0, -1]),
        Self([0, 1]),
        Self([-1, -1]),
        Self([1, 1]),
        Self([1, -1]),
        Self([-1, 1]),
    ];
}

#[derive(Clone, Copy, Debug)]
pub(in crate::workbench) struct Hold {
    edge: Edge,
    from: [f32; 2],
    start: Frame,
    pub frame: Frame,
    moved: bool,
}

impl Hold {
    pub fn new(edge: Edge, at: gpui::Point<Pixels>, frame: Frame) -> Self {
        Self {
            edge,
            from: [at.x.into(), at.y.into()],
            start: frame,
            frame,
            moved: false,
        }
    }

    pub fn to(&mut self, at: gpui::Point<Pixels>, room: Room) -> bool {
        let by = [
            f32::from(at.x) - self.from[0],
            f32::from(at.y) - self.from[1],
        ];
        if !self.moved && by == [0., 0.] {
            return false;
        }
        self.moved = true;
        let start = self.start;
        self.frame = if self.edge == Edge::HEADER {
            let at = [0, 1].map(|axis| start.at[axis] + by[axis]);
            let frame = room.inside(Frame { at, ..start });
            let middle = room.centered(frame.size);
            let near = (0..2).all(|axis| (frame.at[axis] - middle.at[axis]).abs() < SNAP);
            if near { middle } else { frame }
        } else {
            let mut frame = start;
            let low = [0., room.top];
            for axis in 0..2 {
                let end = start.at[axis] + start.size[axis];
                let least = LEAST[axis].min(start.size[axis]);
                match self.edge.0[axis] {
                    -1 => {
                        let at = (start.at[axis] + by[axis]).clamp(low[axis], end - least);
                        (frame.at[axis], frame.size[axis]) = (at, end - at);
                    }
                    1 => {
                        let most = (room.size[axis] - start.at[axis]).max(least);
                        frame.size[axis] = (start.size[axis] + by[axis]).clamp(least, most);
                    }
                    _ => {}
                }
            }
            frame
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    const ROOM: Room = Room {
        size: [1000., 835.],
        top: 35.,
    };

    fn drag(memory: &mut Memory, edge: Edge, by: [f32; 2]) -> Frame {
        let mut hold = Hold::new(edge, point(px(500.), px(400.)), memory.frame(ROOM));
        hold.to(point(px(500. + by[0]), px(400. + by[1])), ROOM);
        memory.follow(&hold, ROOM);
        assert_eq!(memory.frame(ROOM), hold.frame);
        hold.frame
    }

    #[test]
    fn it_takes_most_of_the_window() {
        let mut memory = Memory::default();
        let usual = memory.frame(ROOM);
        assert_eq!(usual.size, [800., 640.]);
        assert_eq!(usual.at, [100., 97.5]);
        let large = Room {
            size: [3000., 2000.],
            top: 35.,
        };
        assert_eq!(memory.frame(large).size, [1400., 900.]);
        memory.maximized = true;
        let all = memory.frame(ROOM);
        assert_eq!((all.at, all.size), ([8., 35.], [984., 765.]));
    }

    #[test]
    fn the_header_moves_it_and_the_middle_attracts_it() {
        let mut memory = Memory::default();
        assert_eq!(drag(&mut memory, Edge::HEADER, [60., 0.]).at, [160., 97.5]);
        assert_eq!(
            drag(&mut memory, Edge::HEADER, [900., -900.]).at,
            [200., 35.]
        );
        assert!(memory.size.is_none() && memory.position.is_some());
        assert_eq!(
            drag(&mut memory, Edge::HEADER, [-110., 70.]).at,
            [100., 97.5]
        );
        assert_eq!(memory, Memory::default());
    }

    #[test]
    fn edges_and_corners_stay_in_the_window_and_keep_a_least_size() {
        let mut memory = Memory::default();
        let frame = drag(&mut memory, Edge([1, 1]), [50., 20.]);
        assert_eq!((frame.at, frame.size), ([100., 97.5], [850., 660.]));
        let frame = drag(&mut memory, Edge([-1, -1]), [-500., -500.]);
        assert_eq!((frame.at, frame.size), ([0., 35.], [950., 722.5]));
        let frame = drag(&mut memory, Edge([-1, 0]), [900., 900.]);
        assert_eq!((frame.at, frame.size), ([550., 35.], [400., 722.5]));
        let frame = drag(&mut memory, Edge([1, 1]), [900., -900.]);
        assert_eq!((frame.at, frame.size), ([550., 35.], [450., 300.]));
        // It moves into a smaller window without losing its place.
        let small = Room {
            size: [600., 300.],
            top: 35.,
        };
        let fitted = memory.frame(small);
        assert_eq!((fitted.at, fitted.size), ([150., 35.], [450., 265.]));
        assert_eq!(memory.frame(ROOM), frame);
    }

    #[test]
    fn double_clicks_go_through_the_sizes() {
        let mut memory = Memory::default();
        drag(&mut memory, Edge([1, 0]), [50., 0.]);
        memory.restore(true);
        assert_eq!(memory, Memory::default());
        memory.restore(true);
        assert!(memory.maximized);
        memory.restore(true);
        assert_eq!(memory, Memory::default());
        memory.restore(false);
        assert!(!memory.maximized);
    }

    #[test]
    fn the_profile_keeps_it_and_ignores_broken_files() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Memory::read(dir.path()), None);
        let mut memory = Memory::default();
        drag(&mut memory, Edge([1, 1]), [50., 20.]);
        memory.write(dir.path()).unwrap();
        assert_eq!(Memory::read(dir.path()), Some(memory));
        for broken in ["", "[1]", r#"{"size":[-3,4]}"#, r#"{"position":[1]}"#] {
            fs::write(dir.path().join(FILE), broken).unwrap();
            assert_eq!(Memory::read(dir.path()), None, "{broken}");
        }
    }
}
