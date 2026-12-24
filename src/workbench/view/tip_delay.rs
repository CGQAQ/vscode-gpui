//! How long the pointer rests on something before its tooltip shows.
use super::*;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const SETTING: &str = "workbench.hover.delay";
/// Windows and Linux show theirs after this time, macOS waits longer.
const USUAL: u32 = if cfg!(target_os = "macos") { 1500 } else { 500 };

static DELAY: AtomicU32 = AtomicU32::new(USUAL);

fn read(value: &Value) -> u32 {
    let delay = value.as_f64().filter(|delay| *delay >= 0.);
    delay.map_or(USUAL, |delay| delay as u32)
}

pub(super) fn preferences() -> impl Iterator<Item = crate::host::Preference> {
    let mut rows: Vec<_> = crate::workbench::fonts::typed(vec![
        (
            SETTING,
            "Workbench · Hover Delay",
            "How long the pointer rests on a button, a tab or another item, in milliseconds, before its tooltip shows.",
            json!(USUAL),
            Some((0., 60000.)),
        ),
        (
            external::SETTING,
            "Workbench · External Browser",
            "The browser for web pages that open outside of this app: edge, chrome, firefox, or the whole path of a program. Leave it empty for the default browser. User settings only.",
            json!(""),
            None,
        ),
    ])
    .collect();
    rows[1].scope = "application".into();
    rows.into_iter()
}

pub(in crate::workbench) fn delay() -> Duration {
    Duration::from_millis(DELAY.load(Relaxed).into())
}

impl Workbench {
    pub(in crate::workbench) fn read_hint_delay(&self) {
        DELAY.store(read(self.settings.get(SETTING, "")), Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delay_that_makes_no_sense_is_the_usual_one() {
        for (value, delay) in [
            (Value::Null, USUAL),
            (json!("soon"), USUAL),
            (json!(-1), USUAL),
            (json!(0), 0),
            (json!(1200.5), 1200),
        ] {
            assert_eq!(read(&value), delay);
        }
    }
}
