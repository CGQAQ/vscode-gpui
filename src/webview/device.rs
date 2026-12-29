//! What a page is told about the device that shows it. Chromium pretends to be
//! one. For WebKit the page itself gets the size, and a script tells it more.
use serde_json::{Value, json};
#[cfg(all(windows, feature = "smoke"))]
use std::cell::Cell;

const SCRIPT: &str = include_str!("device.js");
#[cfg(all(windows, feature = "smoke"))]
thread_local! {
    /// Workflows can try the script here, too.
    pub static WITHOUT_NATIVE_DEVICE: Cell<bool> = const { Cell::new(false) };
}

/// Whether the browser itself does nothing about devices.
pub fn by_script() -> bool {
    #[cfg(all(windows, feature = "smoke"))]
    if WITHOUT_NATIVE_DEVICE.get() && !super::draws() {
        return true;
    }
    cfg!(target_os = "macos")
}

/// What a page has to run, before its own scripts and when the device changes.
pub(super) fn script(facts: Option<&Value>) -> String {
    let facts = facts.map_or_else(|| "null".to_owned(), Value::to_string);
    format!("{}({facts});", SCRIPT.trim_end())
}

pub(super) fn is_script(text: &str) -> bool {
    text.starts_with(SCRIPT.trim_end())
}

/// What is not given here is as usual.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// How many dots of the screen one pixel of a page has.
    pub ratio: Option<f64>,
    /// It has a touch screen, and pages lay out like on a phone.
    pub mobile: bool,
    pub agent: Option<String>,
}

/// The device as it stands in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    /// The size of the page in the window, compared to the device.
    pub scale: f64,
    pub ratio: Option<f64>,
    pub mobile: bool,
}

impl Screen {
    /// The size of the page in the window, and how much larger than usual it
    /// has to draw everything. The page counts whole pixels only, so the device
    /// gets a size with which it has the right width. The window itself can be
    /// larger or smaller too, by `zoom`.
    pub fn view(&self, zoom: f64) -> (f64, f64, f64) {
        let size = f64::from(self.width);
        let width = (size * self.scale * zoom).round().max(1.);
        let larger = width / (size + 0.02);
        (width, (f64::from(self.height) * larger).ceil(), larger)
    }

    /// What the script tells the page.
    pub(super) fn facts(&self) -> Value {
        json!({
            "width": self.width, "height": self.height, "ratio": self.ratio, "mobile": self.mobile,
        })
    }

    /// What the DevTools protocol calls for this screen, in this order. The
    /// window itself can be larger or smaller too, by `zoom`.
    pub(super) fn calls(&self, zoom: f64) -> [(&'static str, Value); 4] {
        let Self {
            width,
            height,
            mobile,
            ..
        } = *self;
        let (points, pointer) = match mobile {
            true => (5, "coarse"),
            false => (1, "fine"),
        };
        [
            (
                "Emulation.setDeviceMetricsOverride",
                json!({
                    "width": width, "height": height, "mobile": mobile,
                    "screenWidth": width, "screenHeight": height,
                    "deviceScaleFactor": self.ratio.unwrap_or(0.), "scale": self.scale * zoom,
                }),
            ),
            (
                "Emulation.setTouchEmulationEnabled",
                json!({"enabled": mobile, "maxTouchPoints": points}),
            ),
            (
                "Emulation.setEmulatedMedia",
                json!({"features": [{"name":"pointer","value":pointer}]}),
            ),
            (
                "Emulation.setEmitTouchEventsForMouse",
                json!({"enabled": mobile}),
            ),
        ]
    }

    /// The same for a page that is shown as usual again.
    pub(super) fn end() -> [(&'static str, Value); 4] {
        [
            ("Emulation.clearDeviceMetricsOverride", json!({})),
            (
                "Emulation.setTouchEmulationEnabled",
                json!({"enabled": false, "maxTouchPoints": 1}),
            ),
            ("Emulation.setEmulatedMedia", json!({"features": []})),
            (
                "Emulation.setEmitTouchEventsForMouse",
                json!({"enabled": false}),
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_has_the_pixels_of_the_device() {
        for (width, height) in [(393, 852), (375, 667), (1280, 720), (240, 240)] {
            for step in 1..=60 {
                let screen = Screen {
                    width,
                    height,
                    scale: f64::from(step) / 40.,
                    ratio: None,
                    mobile: true,
                };
                for zoom in [0.8, 1., 1.2, 1.5] {
                    let (wide, high, larger) = screen.view(zoom);
                    let seen = |side: f64| (side / larger).floor() as u32;
                    assert_eq!(seen(wide), width, "{screen:?} {zoom}");
                    // A row more can be there, or a few if the page is tiny.
                    let more = (1. / larger).ceil() as u32;
                    let rows = height..=height + more;
                    assert!(rows.contains(&seen(high)), "{screen:?} {zoom} {high}");
                    assert!((wide - f64::from(width) * screen.scale * zoom).abs() <= 0.5);
                }
            }
        }
    }

    #[test]
    fn a_script_tells_the_device() {
        let phone = Screen {
            width: 393,
            height: 852,
            scale: 0.5,
            ratio: Some(3.),
            mobile: true,
        };
        let text = script(Some(&phone.facts()));
        let facts = text.strip_prefix(SCRIPT.trim_end()).unwrap();
        let facts = facts.strip_prefix('(').unwrap().strip_suffix(");").unwrap();
        let facts: Value = serde_json::from_str(facts).unwrap();
        let expected = json!({"width": 393, "height": 852, "ratio": 3., "mobile": true});
        assert_eq!(facts, expected);
        assert!(script(None).ends_with("})(null);"));
        assert!(is_script(&text) && is_script(&script(None)) && !is_script("(() => {})()"));
    }

    #[test]
    fn a_phone_has_a_touch_screen() {
        let phone = Screen {
            width: 393,
            height: 852,
            scale: 0.5,
            ratio: Some(3.),
            mobile: true,
        };
        let calls = phone.calls(1.2);
        let size = &calls[0].1;
        assert_eq!(size["width"], 393);
        assert_eq!(size["screenHeight"], 852);
        assert_eq!(size["deviceScaleFactor"], 3.);
        assert_eq!(size["scale"], 0.6);
        assert_eq!(calls[1].1["maxTouchPoints"], 5);
        assert_eq!(calls[3].1["enabled"], true);
        let plain = Screen {
            mobile: false,
            ratio: None,
            ..phone
        };
        assert_eq!(plain.calls(1.)[0].1["deviceScaleFactor"], 0.);
        for (one, other) in plain.calls(1.).iter().zip(Screen::end()).skip(1) {
            assert_eq!(one.0, other.0, "everything is taken back");
        }
    }
}
