//! Tabs that are scrolled far away leave only their room and their words.
//! With hundreds of tabs, building all of them takes most of a frame.
use super::tab_style::Style;
use super::*;
use gpui::ScrollHandle;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    rc::Rc,
};

/// A strip with fewer tabs is always built as a whole.
pub(super) const MANY: usize = 24;

/// What a strip knows about its tabs from earlier frames.
#[derive(Default)]
pub(in crate::workbench) struct Known {
    style: Option<Style>,
    /// How wide a tab is, by what it shows.
    widths: HashMap<u64, f32>,
    /// The tabs of the last frame, and whether they were built.
    last: Vec<(u64, bool)>,
    /// An empty place was in the window, so the next frame builds all tabs.
    is_wrong: bool,
}

pub(in crate::workbench) type Shared = Rc<RefCell<Known>>;

/// What decides how wide a tab is.
pub(super) fn key(parts: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

/// Which tabs are built: those in and beside the window, those that show once
/// the strip scrolls to the selected tab, and those of an unknown width.
fn built(widths: &[Option<f32>], window: Range<f32>, selected: Option<usize>) -> Vec<bool> {
    let room = window.end - window.start;
    let mut end = 0.;
    let places: Vec<_> = (widths.iter())
        .map(|width| {
            let start = end;
            end += width.unwrap_or_default();
            start..end
        })
        .collect();
    let near = |place: &Range<f32>, other: &Range<f32>, room: f32| {
        place.end >= other.start - room && place.start <= other.end + room
    };
    let selected = selected.and_then(|ix| places.get(ix));
    (places.iter().zip(widths))
        .map(|(place, width)| {
            width.is_none()
                || near(place, &window, room / 2.)
                || selected.is_some_and(|other| near(place, other, room))
        })
        .collect()
}

impl Known {
    /// The width of each tab that is not built now.
    pub(super) fn plan(
        &mut self,
        keys: Vec<u64>,
        style: &Style,
        scroll: &ScrollHandle,
        selected: Option<usize>,
    ) -> Vec<Option<f32>> {
        if self.style.as_ref() != Some(style) {
            *self = Self::default();
            self.style = Some(style.clone());
        }
        for (ix, (key, _)) in (self.last.iter().enumerate()).filter(|(_, (_, built))| *built) {
            if let Some(bounds) = scroll.bounds_for_item(ix) {
                self.widths.insert(*key, bounds.size.width.into());
            }
        }
        let widths: Vec<_> = (keys.iter())
            .map(|key| self.widths.get(key).copied())
            .collect();
        let room = f32::from(scroll.bounds().size.width);
        let start = -f32::from(scroll.offset().x);
        let built = match room > 0. && !std::mem::take(&mut self.is_wrong) {
            true => built(&widths, start..start + room, selected),
            false => vec![true; keys.len()],
        };
        // Closed tabs and old names go.
        if self.widths.len() > keys.len() * 2 {
            let now: HashSet<_> = keys.iter().collect();
            self.widths.retain(|key, _| now.contains(key));
        }
        self.last = keys.into_iter().zip(built.iter().copied()).collect();
        (widths.into_iter().zip(built))
            .map(|(width, built)| width.filter(|_| !built))
            .collect()
    }

    /// The places of tabs that were not built in the last frame.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn empty(&self) -> Vec<usize> {
        let last = self.last.iter().enumerate();
        last.filter(|(_, (_, built))| !built)
            .map(|(ix, _)| ix)
            .collect()
    }

    /// Build all tabs in the next frame.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn build_all(&mut self) {
        self.is_wrong = true;
    }

    /// The whole strip is built, or it is not a strip that scrolls.
    pub(super) fn forget(&mut self) {
        if !self.last.is_empty() {
            *self = Self::default();
        }
    }
}

/// Draws once more if the strip has scrolled to an empty place, for example
/// because the window has grown.
pub(super) fn watch(known: Shared, scroll: ScrollHandle) -> impl IntoElement {
    gpui::canvas(
        move |_, window, _| {
            let (view, by) = (scroll.bounds(), scroll.offset().x);
            let mut known = known.borrow_mut();
            let is_seen = known.last.iter().enumerate().any(|(ix, (_, built))| {
                let place = scroll.bounds_for_item(ix).filter(|_| !built);
                place.is_some_and(|at| {
                    at.left() + by < view.right() && at.right() + by > view.left()
                })
            });
            if is_seen {
                known.is_wrong = true;
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_near_the_window_and_the_selected_tab_are_built() {
        let mut widths = vec![Some(100.); 100];
        let list = |widths: &[_], window, selected| -> Vec<usize> {
            let built = built(widths, window, selected);
            (0..widths.len()).filter(|ix| built[*ix]).collect()
        };
        assert_eq!(
            list(&widths, 2000. ..2400., None),
            (17..=26).collect::<Vec<_>>()
        );
        // The strip can scroll until the selected tab is at one of its edges.
        let both = (0..=6).chain(75..=85).collect::<Vec<_>>();
        assert_eq!(list(&widths, 0. ..400., Some(80)), both);
        widths[50] = None;
        assert!(list(&widths, 0. ..400., None).contains(&50));
        assert!(list(&[], 0. ..400., Some(3)).is_empty());
    }

    #[test]
    fn a_tab_with_another_text_has_another_key() {
        let one = key(("main.rs", None::<String>, false));
        assert_eq!(one, key(("main.rs", None::<String>, false)));
        assert_ne!(one, key(("main.rs", Some("src".to_owned()), false)));
        assert_ne!(one, key(("main.rs", None::<String>, true)));
    }
}
