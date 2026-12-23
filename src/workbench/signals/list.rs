//! "List Signal Sounds" and "List Signal Announcements": hear each one and
//! choose which of them to have.
use super::{table::ROWS, *};
use crate::host::PickItem;
use std::collections::BTreeSet;

pub(in crate::workbench) const SOUNDS: &str = "signals.sounds.help";
pub(in crate::workbench) const TEXTS: &str = "accessibility.announcement.help";

/// Lists of extensions count from the other end.
const PICKS: [(u64, Way); 2] = [(u64::MAX - 16, Way::Sound), (u64::MAX - 17, Way::Text)];

fn way(request: u64) -> Option<Way> {
    let found = PICKS.iter().find(|(id, _)| *id == request);
    found.map(|(_, way)| *way)
}

pub(in crate::workbench) fn is_pick(request: u64) -> bool {
    way(request).is_some()
}

/// The value for a checked or an empty box.
fn chosen(row: &Row, checked: bool, reads: bool) -> &'static str {
    match (checked, row.by_user()) {
        (true, true) => "userGesture",
        (false, true) => "never",
        (true, false) if reads => "auto",
        (true, false) => "on",
        (false, false) if reads => "off",
        // Without a screen reader this is silent, and with one it isn't.
        (false, false) => "auto",
    }
}

impl Workbench {
    fn signal_checked(&self, row: &Row, way: Way) -> bool {
        if row.by_user() {
            return self.signal_value(row, way) != "never";
        }
        self.signal_wanted(row.signal, way, false)
    }

    pub(in crate::workbench) fn list_signals(
        &mut self,
        sounds: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let way = if sounds { Way::Sound } else { Way::Text };
        let rows = ROWS.iter().filter(|row| sounds || row.text.is_some());
        let mut items: Vec<_> = rows
            .map(|row| PickItem {
                handle: row.signal as usize,
                glyph: None,
                picked: self.signal_checked(row, way),
                label: match row.by_user() {
                    true => format!("{} ({})", row.name, self.signal_value(row, way)),
                    false => row.name.to_owned(),
                },
                description: None,
                detail: None,
                group: None,
                always_show: false,
                buttons: vec![],
            })
            .collect();
        items.sort_by(|a, b| a.label.cmp(&b.label));
        let placeholder = match way {
            Way::Sound => "Select a sound to play and configure",
            Way::Text if self.reader_optimized() => "Select an announcement to configure",
            Way::Text => "Screen reader is not active, announcements are disabled by default.",
        };
        let picker = Picker::Extension {
            request_id: PICKS.iter().find(|(_, other)| *other == way).unwrap().0,
            title: None,
            placeholder: Some(placeholder.to_owned()),
            checked: picker::checked_handles(true, Some(&items)),
            items: Some(items),
            input: Default::default(),
        };
        self.signals.listed = None;
        self.open_extension_input(picker, None, w, cx);
    }

    /// Play the sound of the row that the user goes to, also if it is off.
    pub(in crate::workbench) fn listed_signal(&mut self) {
        let Some(Picker::Extension { request_id, .. }) = &self.picker else {
            return;
        };
        let active = self.choices.get(self.selected).map(|row| row.index);
        if way(*request_id) != Some(Way::Sound) || self.signals.listed == active {
            return;
        }
        self.signals.listed = active;
        if let Some(row) = active.and_then(|index| ROWS.get(index)) {
            self.play_signal(row, true);
        }
    }

    /// Save the boxes that the user has changed.
    pub(in crate::workbench) fn picked_signals(
        &mut self,
        request: u64,
        checked: &BTreeSet<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(way) = way(request) else {
            return false;
        };
        let reads = self.reader_optimized();
        if way == Way::Text && !reads {
            return true;
        }
        for row in &ROWS {
            let marked = checked.contains(&(row.signal as usize));
            if way == Way::Text && row.text.is_none() || self.signal_checked(row, way) == marked {
                continue;
            }
            let mut value = serde_json::Map::new();
            for other in [Way::Sound, Way::Text] {
                if other == Way::Sound || row.text.is_some() {
                    value.insert(other.key().into(), self.signal_value(row, other).into());
                }
            }
            value.insert(way.key().into(), chosen(row, marked, reads).into());
            if let Err(error) = self.write_preference(false, &row.setting(), value.into(), cx) {
                self.message(
                    "error",
                    format!("Could not save the signals. {error:#}"),
                    cx,
                );
                break;
            }
        }
        true
    }
}

#[test]
fn boxes_stand_for_values_that_fit_the_reader() {
    let row = |signal: Signal| signal.row();
    let all = |signal| {
        let cases = [(true, false), (true, true), (false, false), (false, true)];
        cases.map(|(checked, reads)| chosen(row(signal), checked, reads))
    };
    assert_eq!(all(Signal::ErrorHere), ["on", "auto", "auto", "off"]);
    let by_user = ["userGesture", "userGesture", "never", "never"];
    assert_eq!(all(Signal::Save), by_user);
}
