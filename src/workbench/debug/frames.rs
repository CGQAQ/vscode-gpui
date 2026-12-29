//! What a row says about a frame, and the frames that do not matter. Several
//! of those next to each other stand behind one row, as in Code - OSS.
use super::*;
use crate::workbench::locale::say;

#[derive(Debug, PartialEq)]
pub(in crate::workbench) enum Part {
    One(usize),
    Quiet(Range<usize>),
}

fn slashed(path: &Path) -> String {
    crate::remote::label(path).replace('\\', "/")
}

/// The end of a path that tells it from others with the same name.
fn specific(name: &str, path: &str, others: impl Iterator<Item = String>) -> String {
    let same = |other: String| {
        let pairs = path.bytes().rev().zip(other.bytes().rev());
        pairs.take_while(|(a, b)| a == b).count()
    };
    let same = others.map(same).max().unwrap_or(0);
    let Some(before) = path.len().checked_sub(same + 1).filter(|_| same > 0) else {
        return if same > 0 { path } else { name }.to_owned();
    };
    let is_edge = |at: &usize| path.as_bytes()[*at] == b'/';
    match (0..=before).rev().find(is_edge) {
        Some(from) if from > 0 => format!("...{}", &path[from..]),
        _ => path.to_owned(),
    }
}

impl Frame {
    /// The name of its source, in the words of the debugger if it has some.
    fn source(&self) -> Option<Cow<'_, str>> {
        if let Some(name) = self.place.as_ref().or(self.source_name.as_ref()) {
            return Some(name.into());
        }
        let name = self.path.as_ref()?.file_name()?;
        Some(name.to_string_lossy())
    }
}

impl Debugger {
    pub(in crate::workbench) fn frame_tip(&self, frame: &Frame) -> String {
        let path = frame.path.as_deref();
        let path = path.map(|path| self.source_label(path, workspace::full_label));
        let place = path.or_else(|| frame.source().map(Cow::into_owned));
        let lines = [place, frame.origin.clone()];
        lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
    }

    pub(in crate::workbench) fn frame_parts(&self) -> Vec<Part> {
        let is_hidden = |frame: &Frame| {
            frame.quiet && self.selected != Some(frame.id) && !self.shown_frames.contains(&frame.id)
        };
        let mut parts = vec![];
        for (ix, frame) in self.frames.iter().enumerate() {
            if is_hidden(frame) {
                if let Some(Part::Quiet(group)) = parts.last_mut() {
                    group.end = ix + 1;
                    continue;
                }
                if self.frames.get(ix + 1).is_some_and(is_hidden) {
                    parts.push(Part::Quiet(ix..ix + 1));
                    continue;
                }
            }
            parts.push(Part::One(ix));
        }
        parts
    }

    /// The row for hidden frames.
    pub(in crate::workbench) fn quiet_name(&self, group: Range<usize>) -> String {
        let count = group.len();
        let mut origins = self.frames[group].iter().map(|frame| &frame.origin);
        match origins.next() {
            Some(Some(first)) if origins.all(|other| other.as_ref() == Some(first)) => {
                format!("Show {count} More: {first}")
            }
            _ => format!("Show {count} More Stack Frames"),
        }
    }

    /// Show the frames behind the row of this one.
    pub(super) fn show_frames(&mut self, first: i64) {
        for part in self.frame_parts() {
            if let Part::Quiet(group) = part
                && self.frames[group.start].id == first
            {
                let ids = self.frames[group].iter().map(|frame| frame.id);
                self.shown_frames.extend(ids);
            }
        }
    }

    /// The file and the line of a frame.
    pub(in crate::workbench) fn frame_place(&self, frame: &Frame) -> String {
        if frame.label {
            return String::new();
        }
        let Some(name) = frame.source() else {
            return say("Unknown Source").into();
        };
        let name = match &frame.path {
            Some(path) if texts::is_cell(path) => self.source_name(path),
            Some(path) => {
                let others = self.frames.iter().filter(|other| {
                    other.path.is_some()
                        && other.path != frame.path
                        && other.source() == Some(name.clone())
                });
                let others = others.flat_map(|other| other.path.as_deref()).map(slashed);
                specific(&name, &slashed(path), others)
            }
            None => name.into_owned(),
        };
        match frame.has_column {
            true => format!("{name}:{}:{}", frame.line, frame.column),
            false => format!("{name}:{}", frame.line),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: i64, path: &str, quiet: bool) -> Frame {
        serde_json::from_value(json!({
            "id": id, "name": "run", "line": 4, "column": 2, "hasColumn": true, "quiet": quiet,
            "path": (!path.is_empty()).then_some(path), "origin": quiet.then_some("node internals"),
        }))
        .unwrap()
    }

    fn debugger(frames: Vec<Frame>) -> Debugger {
        Debugger {
            frames,
            ..Default::default()
        }
    }

    #[test]
    fn files_with_the_same_name_show_their_folders() {
        let debug = debugger(vec![
            frame(1, "a/b/c/d/internalModule.js", false),
            frame(2, "z/x/c/d/internalModule.js", false),
            frame(3, "a/b/c/d/internalModule.js", false),
            frame(4, "z/other.js", false),
            frame(5, "", false),
        ]);
        let places: Vec<_> = debug.frames.iter().map(|f| debug.frame_place(f)).collect();
        assert_eq!(
            places,
            [
                ".../b/c/d/internalModule.js:4:2",
                ".../x/c/d/internalModule.js:4:2",
                ".../b/c/d/internalModule.js:4:2",
                "other.js:4:2",
                "Unknown Source",
            ]
        );
        // The names that Code - OSS gives, also if one path is the end of another.
        let place =
            |path: &str, other: &str| specific("x.js", path, [other.to_owned()].into_iter());
        assert_eq!(place("c:/x.js", "c:/b/x.js"), "c:/x.js");
        assert_eq!(place("c:/b/x.js", "c:/x.js"), ".../b/x.js");
        assert_eq!(place("b/x.js", "a/b/x.js"), "b/x.js");
    }

    #[test]
    fn quiet_frames_stand_behind_one_row() {
        let quiet = [false, true, true, true, false, true];
        let frames = quiet.iter().zip(1..);
        let mut debug = debugger(frames.map(|(on, id)| frame(id, "a.js", *on)).collect());
        use Part::{One, Quiet};
        assert_eq!(debug.frame_parts(), [One(0), Quiet(1..4), One(4), One(5)]);
        assert_eq!(debug.quiet_name(1..4), "Show 3 More: node internals");
        debug.frames[2].origin = None;
        assert_eq!(debug.quiet_name(1..4), "Show 3 More Stack Frames");
        debug.show_frames(2);
        assert_eq!(debug.frame_parts().len(), 6);
    }
}
