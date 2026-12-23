//! When the map is out of sight.
use super::*;

/// The map stays for so long after the text has moved.
const STAY: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hiding {
    #[default]
    Never,
    /// Unless the mouse is there.
    Mouse,
    /// Unless the text moves.
    Still,
}

impl Hiding {
    pub fn read(value: &Value) -> Self {
        match value.as_str() {
            Some("mouseover") => Self::Mouse,
            Some("scroll") => Self::Still,
            // The setting was once a switch.
            _ if value == true => Self::Mouse,
            _ => Self::Never,
        }
    }
}

/// What the map of one editor has seen of its text.
#[derive(Default)]
pub struct Motion {
    place: Option<(f64, f64)>,
    has_moved: bool,
    stays: bool,
    hiding: Option<Task<()>>,
}

impl Motion {
    /// Look at the place and the height of the text. It tells whether the map
    /// is visible.
    pub fn shows(
        &mut self,
        hiding: Hiding,
        place: (f64, f64),
        is_used: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let old = self.place.replace(place);
        match hiding {
            Hiding::Never => return true,
            Hiding::Mouse => return is_used,
            Hiding::Still => {}
        }
        if old.is_some_and(|old| old != place) {
            self.has_moved = true;
            self.hiding = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STAY).await;
                let _ = this.update(cx, |this, cx| {
                    this.has_moved = false;
                    cx.notify();
                });
            }));
        }
        // It does not come up for the mouse, but stays for it.
        let is_shown = self.has_moved || is_used && self.stays;
        self.stays = is_shown;
        is_shown
    }
}
