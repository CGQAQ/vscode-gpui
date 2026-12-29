//! Pages as other devices show them: a size, a scale, touch and a name.
use super::*;
use crate::workbench::locale::Hint;
use crate::workbench::locale::{Input, NativeMenu, phrase, say};
use crate::{
    theme::Marks as _,
    webview::{Device, Screen, device_by_script},
    workbench::view::tool_button,
};
use gpui::{
    Div, MouseButton, MouseDownEvent, Stateful, StatefulInteractiveElement as _, canvas, div, px,
    rgb,
};
use std::cell::Cell;

const AGENT: &str = "workbench.browser.userAgent";
/// The room for the handles beside a device.
const EDGE: f32 = 16.;
const LEAST: f32 = 50.;

/// The scales of the menu, with the commands behind them.
const SCALES: [(&str, &str, f64); 6] = [
    ("workbench.browser.scale50", "50%", 0.5),
    ("workbench.browser.scale75", "75%", 0.75),
    ("workbench.browser.scale100", "100%", 1.),
    ("workbench.browser.scale125", "125%", 1.25),
    ("workbench.browser.scale150", "150%", 1.5),
    ("workbench.browser.scale200", "200%", 2.),
];
const AUTOMATIC: &str = "workbench.browser.scaleAuto";
const SWAP: &str = "workbench.browser.swapDimensions";

const PHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";
const PIXEL: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Mobile Safari/537.36";
const TABLET: &str = "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";

/// The devices to choose from, all of them with a touch screen.
const PRESETS: [(&str, u32, u32, f64, &str); 4] = [
    ("iPhone 15 Pro", 393, 852, 3., PHONE),
    ("iPhone SE", 375, 667, 2., PHONE),
    ("Pixel 8", 412, 915, 2.625, PIXEL),
    ("iPad Mini", 768, 1024, 2., TABLET),
];

fn preset(at: usize) -> Option<Device> {
    let (_, width, height, ratio, agent) = PRESETS.get(at)?;
    Some(Device {
        width: Some(*width),
        height: Some(*height),
        ratio: Some(*ratio),
        mobile: true,
        agent: Some((*agent).to_owned()),
    })
}

/// The names and sizes of the devices to choose from.
pub(super) fn preset_rows() -> impl Iterator<Item = (&'static str, String)> {
    let rows = PRESETS.iter();
    rows.map(|(name, width, height, ..)| (*name, format!("{width}×{height} • mobile")))
}

pub(super) fn handles(id: &str) -> bool {
    matches!(id, AUTOMATIC | SWAP) || SCALES.iter().any(|(scale, ..)| *scale == id)
}

/// A whole number of pixels, or nothing for the size of the tab.
fn pixels(text: &str) -> Option<u32> {
    let number: f64 = text.trim().parse().ok()?;
    (number >= 1.).then_some(number.min(9999.) as u32)
}

fn ratio(text: &str) -> Option<f64> {
    let number: f64 = text.trim().parse().ok()?;
    (number > 0.).then_some(number.min(8.))
}

/// Where a device stands in the room of the tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Place {
    left: f32,
    top: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f64,
}

/// The scale with which all of a device can be seen.
fn fitting(device: &Device, room: (f32, f32)) -> f64 {
    let fits = |size: Option<u32>, room: f32| match size {
        Some(size) if room > 0. => f64::from(room) / f64::from(size),
        _ => 1.,
    };
    fits(device.width, room.0)
        .min(fits(device.height, room.1))
        .min(1.)
}

fn place(device: &Device, scale: Option<f64>, room: (f32, f32)) -> Place {
    let scale = scale.unwrap_or_else(|| fitting(device, room));
    // The rest of a larger device is out of sight.
    let side = |size: Option<u32>, room: f32| match size {
        Some(size) => ((f64::from(size) * scale) as f32).min(room),
        None => room,
    };
    let (width, height) = (side(device.width, room.0), side(device.height, room.1));
    Place {
        left: ((room.0 - width) / 2.).max(0.),
        top: ((room.1 - height) / 2.).max(0.),
        width,
        height,
        scale,
    }
}

/// What a page has to believe. Without a size of its own the device is as
/// large as its place.
fn screen(device: &Device, place: &Place) -> Screen {
    let side = |size: Option<u32>, shown: f32| {
        size.unwrap_or_else(|| (f64::from(shown) / place.scale).round().max(1.) as u32)
    };
    Screen {
        width: side(device.width, place.width),
        height: side(device.height, place.height),
        scale: place.scale,
        ratio: device.ratio,
        mobile: device.mobile,
    }
}

#[cfg(feature = "smoke")]
impl Page {
    pub fn device(&self) -> Option<Place> {
        self.emulated.as_ref().map(|emulated| emulated.place())
    }
}

impl Page {
    /// The fields for the width, the height and the ratio.
    pub fn device_fields(&self) -> Option<[Entity<InputState>; 3]> {
        let emulated = self.emulated.as_ref()?;
        let fields = [&emulated.width, &emulated.height, &emulated.ratio];
        Some(fields.map(Clone::clone))
    }
}

/// A handle of a device that is pulled.
#[derive(Clone, Copy)]
pub(in crate::workbench) struct Drag {
    down: bool,
    from: f32,
    size: f32,
    room: f32,
    scale: f64,
}

impl Drag {
    /// The device stays in the middle, so both of its sides move.
    fn size(&self, at: f32) -> u32 {
        let size = self.size + (at - self.from) * 2.;
        let size = size.min(self.room).max(LEAST);
        (f64::from(size) / self.scale).round().max(LEAST.into()) as u32
    }
}

/// The device of a tab, and the fields that change it.
pub(super) struct Emulated {
    pub device: Device,
    /// `None` shows all of the device.
    scale: Option<f64>,
    width: Entity<InputState>,
    height: Entity<InputState>,
    ratio: Entity<InputState>,
    /// The room of the page in the last frame.
    room: Rc<Cell<(f32, f32)>>,
    /// How much larger the window is than usual.
    window: Cell<f64>,
    _changes: [gpui::Subscription; 3],
}

impl Emulated {
    fn new(
        id: &str,
        device: Device,
        scale: Option<f64>,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Self {
        let mut field = || cx.new(|cx| InputState::new(w, cx).hint("auto", w, cx));
        let (width, height, ratio) = (field(), field(), field());
        let mut watch = |field: &Entity<InputState>| {
            let id = id.to_owned();
            cx.subscribe_here(field, w, move |app, _, event: &InputEvent, w, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    app.read_device(&id, w, cx);
                }
            })
        };
        let _changes = [watch(&width), watch(&height), watch(&ratio)];
        let emulated = Self {
            device,
            scale,
            width,
            height,
            ratio,
            room: Rc::default(),
            window: Cell::new(1.),
            _changes,
        };
        emulated.show(w, cx);
        emulated
    }

    /// Write the device into the fields.
    fn show(&self, w: &mut Window, cx: &mut App) {
        let number = |size: Option<u32>| size.map_or_else(String::new, |size| size.to_string());
        let ratio = self.device.ratio;
        for (field, text) in [
            (&self.width, number(self.device.width)),
            (&self.height, number(self.device.height)),
            (
                &self.ratio,
                ratio.map_or_else(String::new, |ratio| ratio.to_string()),
            ),
        ] {
            field.update(cx, |field, cx| {
                if field.value().as_str() != text {
                    field.set_value(text, w, cx);
                }
            });
        }
    }

    fn place(&self) -> Place {
        place(&self.device, self.scale, self.room.get())
    }

    /// The size of the page. One that pretends to be on a device needs only the
    /// place that is there. Any other is as large as the device.
    fn size(&self, place: &Place) -> (f32, f32) {
        if !device_by_script() {
            return (place.width, place.height);
        }
        let window = self.window.get();
        let (width, height, _) = screen(&self.device, place).view(window);
        ((width / window) as f32, (height / window) as f32)
    }

    fn scale_text(&self) -> String {
        match self.scale {
            Some(scale) => format!("{}%", (scale * 100.).round()),
            None => {
                let scale = fitting(&self.device, self.room.get());
                format!("Auto ({}%)", (scale * 100.).round())
            }
        }
    }
}

impl Workbench {
    /// The name that pages without a device of their own get.
    pub(super) fn usual_agent(&self) -> Option<String> {
        let agent = self.settings.get(AGENT, "");
        let agent = agent.as_str()?.trim();
        (!agent.is_empty()).then(|| agent.to_owned())
    }

    /// Tell each page about its device, if that changed.
    pub(super) fn sync_devices(&self, w: &Window) {
        let usual = self.usual_agent();
        let zoom = zoom::of_window(w);
        for tab in &self.tabs {
            let Tab::Browser(page) = tab else { continue };
            let Some(emulated) = &page.emulated else {
                page.browser.set_agent(usual.as_deref());
                page.browser.emulate(None, zoom);
                continue;
            };
            let agent = emulated.device.agent.as_ref().or(usual.as_ref());
            page.browser.set_agent(agent.map(String::as_str));
            emulated.window.set(zoom);
            if emulated.room.get() != (0., 0.) {
                let screen = screen(&emulated.device, &emulated.place());
                page.browser.emulate(Some(screen), zoom);
            }
        }
    }

    /// `None` shows the page as usual.
    fn set_device(
        &mut self,
        id: &str,
        device: Option<Device>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let last = self.browsers.device.clone();
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        match (device, &mut page.emulated) {
            (Some(device), Some(emulated)) => {
                emulated.device = device;
                emulated.show(w, cx);
            }
            (Some(device), slot) => {
                *slot = Some(Box::new(Emulated::new(id, device, last.1, w, cx)));
            }
            (None, slot) => {
                *slot = None;
                let focus = page.browser.focus_handle(cx);
                w.focus(&focus, cx);
            }
        }
        if let Some(emulated) = &page.emulated {
            self.browsers.device = (emulated.device.clone(), emulated.scale);
        }
        cx.notify();
    }

    /// Someone typed a size.
    fn read_device(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(emulated) = self
            .browser_page(id)
            .and_then(|page| page.emulated.as_ref())
        else {
            return;
        };
        let text = |field: &Entity<InputState>| field.read(cx).value();
        let device = Device {
            width: pixels(&text(&emulated.width)),
            height: pixels(&text(&emulated.height)),
            ratio: ratio(&text(&emulated.ratio)),
            ..emulated.device.clone()
        };
        match device == emulated.device {
            // What was typed is no size.
            true => emulated.show(w, cx),
            false => self.set_device(id, Some(device), w, cx),
        }
    }

    /// Whether the command belongs here.
    pub(super) fn device_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(page) = self.shown_browser() else {
            return false;
        };
        let key = page.id.to_string();
        let now = page
            .emulated
            .as_ref()
            .map(|emulated| emulated.device.clone());
        let device = now.clone().unwrap_or_default();
        let next = match id {
            DEVICE if now.is_some() => None,
            DEVICE => Some(self.browsers.device.0.clone()),
            MOBILE => Some(Device {
                mobile: !device.mobile,
                ..device
            }),
            SWAP => Some(Device {
                width: device.height,
                height: device.width,
                ..device
            }),
            DEVICE_RESET if now.is_some() => {
                self.browsers.device.1 = None;
                if let Some(page) = self.browser_page_mut(&key)
                    && let Some(emulated) = &mut page.emulated
                {
                    emulated.scale = None;
                }
                Some(Device::default())
            }
            PRESET | USER_AGENT => {
                self.list_devices(id == USER_AGENT, w, cx);
                return true;
            }
            _ => {
                let scale = SCALES.iter().find(|(scale, ..)| *scale == id);
                let scale = scale.map(|(.., scale)| *scale);
                if scale.is_none() && id != AUTOMATIC {
                    return id == DEVICE_RESET;
                }
                if let Some(page) = self.browser_page_mut(&key)
                    && let Some(emulated) = &mut page.emulated
                {
                    emulated.scale = scale;
                    self.browsers.device.1 = scale;
                    cx.notify();
                }
                return true;
            }
        };
        self.set_device(&key, next, w, cx);
        true
    }

    pub(super) fn use_preset(&mut self, at: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.shown_browser().map(|page| page.id.to_string())
            && let Some(device) = preset(at)
        {
            self.set_device(&id, Some(device), w, cx);
        }
    }

    /// An empty name is the usual one.
    pub(super) fn use_agent(&mut self, agent: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown_browser() else {
            return;
        };
        let agent = Some(agent.trim().to_owned()).filter(|agent| !agent.is_empty());
        let now = page.emulated.as_ref().map(|emulated| &emulated.device);
        if now.and_then(|device| device.agent.as_ref()) == agent.as_ref() {
            return;
        }
        let device = Device {
            agent,
            ..now.cloned().unwrap_or_default()
        };
        let id = page.id.to_string();
        self.set_device(&id, Some(device), w, cx);
    }

    /// The name of the device in the editor, if it has one.
    pub(super) fn shown_agent(&self) -> Option<&str> {
        let device = &self.shown_browser()?.emulated.as_ref()?.device;
        device.agent.as_deref()
    }

    pub(super) fn device_facts(&self) -> [(&'static str, bool); 3] {
        let device = self.shown_browser().and_then(|page| page.emulated.as_ref());
        let device = device.map(|emulated| &emulated.device);
        [
            ("browserEmulationToolbarVisible", device.is_some()),
            (
                "browserEmulationIsMobile",
                device.is_some_and(|device| device.mobile),
            ),
            (
                "browserEmulationHasUserAgent",
                device.is_some_and(|device| device.agent.is_some()),
            ),
        ]
    }

    pub(in crate::workbench) fn pull_device(
        &mut self,
        drag: Drag,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.shown_browser() else {
            return;
        };
        let Some(emulated) = &page.emulated else {
            return;
        };
        let (id, mut device) = (page.id.to_string(), emulated.device.clone());
        match drag.down {
            true => device.height = Some(drag.size(at.y.into())),
            false => device.width = Some(drag.size(at.x.into())),
        }
        if device != emulated.device {
            self.set_device(&id, Some(device), w, cx);
        }
    }

    pub(super) fn device_bar(&self, page: &Page, cx: &mut Context<Self>) -> Option<Div> {
        let emulated = page.emulated.as_ref()?;
        let colors = theme::palette(cx);
        let device = &emulated.device;
        let label = |text: &'static str| {
            div()
                .flex_shrink_0()
                .text_color(rgb(colors.dim))
                .child(say(text))
        };
        let field = |state: &Entity<InputState>, name: &'static str, width: f32| {
            let field = Input::new(state).field(colors).h(px(24.));
            div()
                .w(px(width))
                .flex_shrink_0()
                .child(field.aria_label(say(name)))
        };
        let group = || div().flex().items_center().gap(px(4.)).flex_shrink_0();
        let id = page.id.clone();
        let (chosen, auto) = (emulated.scale, emulated.scale.is_none());
        let shown = phrase(&emulated.scale_text()).into_owned();
        let spoken = format!("{}, {shown}", say("Zoom factor"));
        let fits = fitting(device, emulated.room.get());
        let scale = tool_button("browser-scale", "Zoom factor", cx)
            .aria_label(spoken)
            .w(px(96.))
            .px(px(6.))
            .justify_between()
            .child(shown)
            .child(self.drawn(("chevron-down", '\u{eab4}'), 14., colors.icon))
            .on_click(cx.listener(move |app, _, w, cx| {
                if let Some(ix) = app.browser_index(&id)
                    && ix != app.active
                {
                    app.activate(ix, w, cx);
                }
                let title = format!("Auto ({}%)", (fits * 100.).round());
                let mut menu =
                    NativeMenu::new().menu_with_check(title, auto, Box::new(Cmd(AUTOMATIC)));
                for (command, title, scale) in SCALES {
                    let on = chosen == Some(scale);
                    menu = menu.menu_with_check(title, on, Box::new(Cmd(command)));
                }
                app.open_menu_of("browser-zoom", menu, w, cx);
            }));
        let turned = |button: Stateful<Div>, on: bool| {
            let button = button.aria_toggled(on.into());
            button.when(on, |s| s.chosen(colors))
        };
        let has_size = device.width.is_some() || device.height.is_some();
        let mut button =
            |id, title, picture, enabled| self.bar_button(page, id, title, picture, enabled, cx);
        let swap = button(
            SWAP,
            "Swap Dimensions",
            ("arrow-swap", '\u{ebcb}'),
            has_size,
        );
        let presets = button(PRESET, "Apply Preset...", ("library", '\u{eb9c}'), true);
        let agent = button(USER_AGENT, "Set User Agent...", ("tag", '\u{ea66}'), true);
        let mobile = button(
            MOBILE,
            "Mobile Emulation",
            ("device-mobile", '\u{eadb}'),
            true,
        );
        let reset = button(DEVICE_RESET, "Reset", ("discard", '\u{eae2}'), true);
        let close = button(DEVICE, "Close", ("close", '\u{ea76}'), true);
        Some(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .h(px(36.))
                .px(px(9.))
                .gap(px(12.))
                .overflow_hidden()
                .text_size(px(12.))
                .border_b_1()
                .border_color(rgb(colors.border))
                .child(
                    group()
                        .child(label("Dimensions:"))
                        .child(field(&emulated.width, "Viewport width", 60.))
                        .child(swap)
                        .child(field(&emulated.height, "Viewport height", 60.)),
                )
                .child(group().child(label("DPR:")).child(field(
                    &emulated.ratio,
                    "Device pixel ratio",
                    52.,
                )))
                .child(group().child(label("Scale:")).child(scale))
                .child(div().flex_1())
                .child(
                    group()
                        .gap(px(2.))
                        .child(presets)
                        .child(turned(agent, device.agent.is_some()))
                        .child(turned(mobile, device.mobile))
                        .child(reset)
                        .child(close),
                ),
        )
    }

    /// The page in the middle of its room, with handles at two sides.
    pub(super) fn device_view(&self, page: &Page, cx: &mut Context<Self>) -> Option<Div> {
        let emulated = page.emulated.as_ref()?;
        let colors = theme::palette(cx);
        let room = emulated.room.clone();
        let owner = cx.weak_entity();
        let measured = canvas(
            move |bounds, w, cx| {
                let size = bounds.size;
                let now = (
                    (f32::from(size.width) - EDGE).max(0.),
                    (f32::from(size.height) - EDGE).max(0.),
                );
                if room.replace(now) != now {
                    // This frame still has the place for the old size.
                    w.defer(cx, move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let area = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(colors.panel))
            .child(measured);
        if emulated.room.get() == (0., 0.) {
            return Some(area);
        }
        let place = emulated.place();
        let size = emulated.size(&place);
        let handle = |down: bool| {
            let id = page.id.clone();
            let (size, room) = match down {
                true => (place.height, emulated.room.get().1),
                false => (place.width, emulated.room.get().0),
            };
            div()
                .id(if down {
                    "device-bottom"
                } else {
                    "device-right"
                })
                .absolute()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .hover(|s| s.bg(rgb(colors.accent)))
                .map(|s| match down {
                    true => s
                        .left(px(place.left))
                        .w(px(place.width))
                        .top(px(place.top + place.height + 4.))
                        .h(px(8.))
                        .cursor_row_resize()
                        .child(div().w(px(24.)).h(px(2.)).bg(rgb(colors.dim))),
                    false => s
                        .top(px(place.top))
                        .h(px(place.height))
                        .left(px(place.left + place.width + 4.))
                        .w(px(8.))
                        .cursor_col_resize()
                        .child(div().h(px(24.)).w(px(2.)).bg(rgb(colors.dim))),
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        if let Some(ix) = app.browser_index(&id)
                            && ix != app.active
                        {
                            app.activate(ix, w, cx);
                        }
                        if event.click_count == 2 {
                            // The side is as long as the tab again.
                            app.resizing = None;
                            let device = app.browser_page(&id);
                            let device = device.and_then(|page| page.emulated.as_ref());
                            if let Some(mut device) = device.map(|now| now.device.clone()) {
                                match down {
                                    true => device.height = None,
                                    false => device.width = None,
                                }
                                app.set_device(&id, Some(device), w, cx);
                            }
                            return;
                        }
                        let from = match down {
                            true => event.position.y,
                            false => event.position.x,
                        };
                        app.resizing = Some(Resize::Device(Drag {
                            down,
                            from: from.into(),
                            size,
                            room,
                            scale: place.scale.max(0.01),
                        }));
                    }),
                )
        };
        Some(
            area.child(
                div()
                    .absolute()
                    .left(px(place.left))
                    .top(px(place.top))
                    .w(px(place.width))
                    .h(px(place.height))
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(size.0))
                            .h(px(size.1))
                            .child(page.browser.element()),
                    ),
            )
            .child(handle(false))
            .child(handle(true)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sized(width: Option<u32>, height: Option<u32>) -> Device {
        Device {
            width,
            height,
            ..Default::default()
        }
    }

    #[test]
    fn a_device_is_in_the_middle_and_all_of_it_can_be_seen() {
        let phone = sized(Some(400), Some(800));
        let at = place(&phone, None, (1000., 400.));
        assert_eq!(at.scale, 0.5);
        assert_eq!(
            (at.left, at.top, at.width, at.height),
            (400., 0., 200., 400.)
        );
        assert_eq!(fitting(&phone, (2000., 2000.)), 1., "never larger");
        // With a scale of its own, a part can be out of sight.
        let at = place(&phone, Some(1.), (1000., 400.));
        assert_eq!((at.width, at.height), (400., 400.));
        assert_eq!(screen(&phone, &at).height, 800);
    }

    #[test]
    fn a_side_without_a_size_fills_the_tab() {
        let at = place(&sized(None, None), None, (640., 480.));
        assert_eq!((at.left, at.top, at.width, at.height), (0., 0., 640., 480.));
        let shown = screen(&sized(None, None), &at);
        assert_eq!((shown.width, shown.height, shown.scale), (640, 480, 1.));
        let at = place(&sized(Some(300), None), Some(0.5), (640., 480.));
        assert_eq!((at.width, at.height), (150., 480.));
        assert_eq!(screen(&sized(Some(300), None), &at).height, 960);
    }

    #[test]
    fn handles_move_both_sides() {
        let drag = Drag {
            down: false,
            from: 100.,
            size: 200.,
            room: 900.,
            scale: 0.5,
        };
        assert_eq!(drag.size(110.), 440);
        assert_eq!(drag.size(-500.), 100);
        assert_eq!(drag.size(5000.), 1800);
    }

    #[test]
    fn fields_have_numbers_or_nothing() {
        for (text, size) in [
            ("393", Some(393)),
            (" 12.9 ", Some(12)),
            ("0", None),
            ("-4", None),
            ("", None),
            ("a", None),
            ("123456", Some(9999)),
        ] {
            assert_eq!(pixels(text), size, "{text}");
        }
        assert_eq!(ratio("2.625"), Some(2.625));
        assert_eq!(ratio("99"), Some(8.));
        assert_eq!(ratio("0"), None);
        assert!((0..PRESETS.len()).all(|at| preset(at).is_some_and(|device| device.mobile)));
    }
}
