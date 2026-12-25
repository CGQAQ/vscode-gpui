//! The size of the view and of its list, which all windows of a profile share.
use super::*;
use anyhow::Result;
use std::fs;

const FILE: &str = "peek-view.json";
/// The least width of the preview and of the list.
const LEAST: (f32, f32) = (200., 100.);

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::workbench) struct Layout {
    /// How much of the width the preview takes.
    pub ratio: f32,
    pub height_in_lines: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            ratio: 0.7,
            height_in_lines: 18.,
        }
    }
}

/// An edge of the view that the mouse holds.
#[derive(Clone, Copy, Debug)]
pub(in crate::workbench) enum Drag {
    Bottom { from: f32, lines: f32, line: f32 },
    Middle { left: f32, width: f32 },
}

impl Layout {
    fn is_valid(&self) -> bool {
        (0. ..=1.).contains(&self.ratio) && (1. ..=1000.).contains(&self.height_in_lines)
    }

    fn read(dir: &Path) -> Option<Self> {
        let text = fs::read_to_string(dir.join(FILE)).ok()?;
        serde_json::from_str(&text).ok().filter(Self::is_valid)
    }

    fn write(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        crate::small_file::write(file.as_file_mut(), self)?;
        Ok(document::replace(file, &dir.join(FILE))?)
    }

    pub fn load() -> Self {
        settings::profile()
            .ok()
            .and_then(|dir| Self::read(&dir))
            .unwrap_or_default()
    }

    /// The rows of the view in an editor that shows some rows. An editor that
    /// has not been laid out yet shows none.
    pub fn rows(&self, visible: f32) -> usize {
        let most = if visible > 0. {
            (visible * 0.8).max(12.)
        } else {
            f32::MAX
        };
        (self.height_in_lines.min(most).round() as usize).max(1)
    }

    /// The width of the preview.
    pub fn split(&self, width: f32) -> f32 {
        let most = (width - LEAST.1).max(0.);
        (width * self.ratio).clamp(LEAST.0.min(most), most)
    }

    /// Whether the view has another height now.
    fn drag(&mut self, drag: Drag, x: f32, y: f32) -> bool {
        match drag {
            Drag::Bottom { from, lines, line } => {
                let by = (y - from) / line;
                let new = lines + if by < 0. { by.ceil() } else { by.floor() };
                let fits = new > 5. && new < 35.;
                if fits {
                    self.height_in_lines = new;
                }
                return fits && by != 0.;
            }
            Drag::Middle { left, width } if width > 0. => {
                self.ratio = (x - left) / width;
                self.ratio = self.split(width) / width;
            }
            Drag::Middle { .. } => {}
        }
        false
    }
}

impl Workbench {
    pub(in crate::workbench) fn drag_peek(&mut self, drag: Drag, to: gpui::Point<Pixels>) {
        let is_new = self.peek_layout.drag(drag, to.x.into(), to.y.into());
        if let Some(peek) = &mut self.peek {
            peek.sized |= is_new;
        }
    }

    pub(in crate::workbench) fn keep_peek_layout(&mut self, cx: &mut Context<Self>) {
        let kept = settings::profile().and_then(|dir| self.peek_layout.write(&dir));
        if let Err(error) = kept {
            let text = format!("Could not keep the size of the peek view. {error:#}");
            self.message("warn", text, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_height_depends_on_the_editor() {
        let layout = Layout::default();
        assert_eq!(layout.rows(40.), 18);
        assert_eq!(layout.rows(20.), 16);
        assert_eq!(layout.rows(5.), 12);
        assert_eq!(layout.rows(0.), 18);
    }

    #[test]
    fn both_sides_keep_a_least_width() {
        let layout = |ratio| Layout {
            ratio,
            ..Default::default()
        };
        assert_eq!(layout(0.7).split(1000.), 700.);
        assert_eq!(layout(0.).split(1000.), 200.);
        assert_eq!(layout(1.).split(1000.), 900.);
        assert_eq!(layout(0.7).split(150.), 50.);
        assert_eq!(layout(0.7).split(0.), 0.);
    }

    #[test]
    fn edges_follow_the_mouse_within_limits() {
        let mut layout = Layout::default();
        let bottom = Drag::Bottom {
            from: 100.,
            lines: 18.,
            line: 20.,
        };
        layout.drag(bottom, 0., 155.);
        assert_eq!(layout.height_in_lines, 20.);
        layout.drag(bottom, 0., 1000.);
        assert_eq!(layout.height_in_lines, 20.);
        layout.drag(bottom, 0., 45.);
        assert_eq!(layout.height_in_lines, 16.);
        let middle = Drag::Middle {
            left: 50.,
            width: 1000.,
        };
        layout.drag(middle, 550., 0.);
        assert_eq!(layout.ratio, 0.5);
        layout.drag(middle, 0., 0.);
        assert_eq!(layout.ratio, 0.2);
    }

    #[test]
    fn the_profile_keeps_the_size_and_ignores_broken_files() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Layout::read(dir.path()), None);
        let layout = Layout {
            ratio: 0.5,
            height_in_lines: 24.,
        };
        layout.write(dir.path()).unwrap();
        assert_eq!(Layout::read(dir.path()), Some(layout));
        for text in ["{", r#"{"ratio":7}"#, r#"{"heightInLines":0}"#] {
            fs::write(dir.path().join(FILE), text).unwrap();
            assert_eq!(Layout::read(dir.path()), None);
        }
    }
}
