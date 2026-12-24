//! What a page is told about the device that shows it.
use serde_json::{Value, json};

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
