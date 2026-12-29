//! A connection that costs by volume. Nothing uses it by itself then.
use super::*;
use picker::Picker;

pub(super) const CONFIGURE: &str = "workbench.action.configureMeteredConnection";
pub(super) const SETTING: &str = "network.meteredConnection";
pub(super) const TIP: &str = "Metered connection. Code GPUI and its extensions don't look for updates or load them by themselves, and Git doesn't fetch by itself.";
/// How often to ask the system.
const PAUSE: Duration = Duration::from_secs(30);

/// The values of the setting with their names and meanings.
const MODES: [(&str, &str, &str); 3] = [
    ("auto", "Auto", "Detect metered connections automatically"),
    ("on", "On", "Always treat the connection as metered"),
    ("off", "Off", "Never treat the connection as metered"),
];

#[derive(Default)]
pub(super) struct State {
    /// What the system says.
    system: bool,
    /// What the extensions know.
    told: bool,
    watch: Option<Task<()>>,
}

fn metered(setting: Option<&str>, system: bool) -> bool {
    match setting {
        Some("on") => true,
        Some("off") => false,
        _ => system,
    }
}

/// What the system says about the connection to the internet. This can take a
/// moment.
#[cfg(all(windows, not(any(test, feature = "smoke"))))]
fn system() -> bool {
    use ::windows::Win32::{
        Networking::NetworkListManager::{
            INetworkCostManager, NLM_CONNECTION_COST_UNRESTRICTED, NetworkListManager,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        },
    };
    let mut cost = 0;
    unsafe {
        let began = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let manager =
            CoCreateInstance::<_, INetworkCostManager>(&NetworkListManager, None, CLSCTX_ALL);
        // Nothing is known if it fails, which is the same as zero.
        let _ = manager.and_then(|manager| manager.GetCost(&mut cost, std::ptr::null()));
        if began {
            CoUninitialize();
        }
    }
    cost != 0 && cost & NLM_CONNECTION_COST_UNRESTRICTED.0 as u32 == 0
}

/// Only Windows tells. Checks must not depend on the computer.
#[cfg(not(all(windows, not(any(test, feature = "smoke")))))]
fn system() -> bool {
    false
}

#[derive(Clone)]
pub(super) struct Menu(usize);

impl Menu {
    pub const TITLE: &str = "Select Metered Connection Mode";

    pub fn current(&self) -> usize {
        self.0
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (index, (_, name, detail)) in MODES.iter().enumerate() {
            add(index, say(name), say(detail));
        }
    }

    pub fn submit(item: usize, app: &mut Workbench, cx: &mut Context<Workbench>) {
        if let Some((value, ..)) = MODES.get(item) {
            app.set_preference(false, SETTING, json!(value), cx);
        }
    }
}

impl Workbench {
    /// Only the user decides, because it can cost money.
    fn metered_mode(&self) -> Option<&str> {
        self.settings.user.get(SETTING).and_then(Value::as_str)
    }

    pub(super) fn is_metered(&self) -> bool {
        metered(self.metered_mode(), self.metered.system)
    }

    pub(super) fn pick_metered(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mode = self.metered_mode();
        let at = MODES.iter().position(|(value, ..)| Some(*value) == mode);
        self.pick(Picker::Metered(Menu(at.unwrap_or(0))), w, cx);
    }

    pub(super) fn watch_connection(&mut self, cx: &mut Context<Self>) {
        self.metered.watch = Some(cx.spawn(async move |this, cx| {
            loop {
                let system = cx.background_spawn(async { system() }).await;
                let open = this.update(cx, |app, cx| {
                    if app.metered.system != system {
                        app.metered.system = system;
                        app.tell_metered();
                        updates::connection(app.is_metered(), cx);
                        cx.notify();
                    }
                });
                if open.is_err() {
                    return;
                }
                cx.background_executor().timer(PAUSE).await;
            }
        }));
    }

    /// The start values of a new extension host have it already.
    pub(super) fn metered_for_host(&mut self) -> bool {
        self.metered.told = self.is_metered();
        self.metered.told
    }

    pub(super) fn tell_metered(&mut self) {
        let now = self.is_metered();
        if std::mem::replace(&mut self.metered.told, now) != now {
            self.send(json!({"type":"metered","value":now}));
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn simulate_metered(&mut self, system: bool, cx: &mut Context<Self>) {
        self.metered.watch = None;
        self.metered.system = system;
        self.tell_metered();
        updates::connection(self.is_metered(), cx);
        cx.notify();
    }
}

#[test]
fn the_setting_is_stronger_than_the_system() {
    for (mode, [no, yes]) in [
        (None, [false, true]),
        (Some("auto"), [false, true]),
        (Some("on"), [true, true]),
        (Some("off"), [false, false]),
        (Some("other"), [false, true]),
    ] {
        assert_eq!([metered(mode, false), metered(mode, true)], [no, yes]);
    }
}
