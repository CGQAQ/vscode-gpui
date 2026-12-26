//! The Ports view in the panel: the ports that this window forwards. The
//! extension host forwards them, and asks here for the texts of a row.
use super::*;
use crate::host::Port;
use debug::list::{List, step};
use gpui::{App, KeyDownEvent, OperatingSystem, UniformListScrollHandle};
use menus::{MenuSpot, items::flag, rows::RowMenu};

pub(super) const ADD: &str = "remote.tunnel.forwardInline";
pub(super) const UNUSED: &str = "workbench.remote.action.closeUnusedPorts";
/// Extensions and shortcuts can use this one. It isn't in the list of commands.
pub(super) const TOGGLE: &str = "remoteExplorer.toggleForwardedPortsView";
pub(super) const LABEL: &str = "remote.tunnel.label";
pub(super) const STOP: &str = "remote.tunnel.closeInline";
pub(super) const COPY: &str = "remote.tunnel.copyAddressInline";
pub(super) const OPEN: &str = "remote.tunnel.open";
pub(super) const PREVIEW: &str = "remote.tunnel.openPreview";
pub(super) const MOVE: &str = "remote.tunnel.changeLocalPort";
pub(super) const HTTP: &str = "remote.tunnel.setProtocolHttp";
pub(super) const HTTPS: &str = "remote.tunnel.setProtocolHttps";

pub(super) fn handles(id: &str) -> bool {
    needs_row(id)
        || matches!(
            id,
            ADD | UNUSED
                | FORWARD_PORT
                | LIST_PORTS
                | TOGGLE
                | COPY_PORT
                | VERIFY_PORT
                | STOP_PORT
                | OPEN_PORT
        )
}

/// Commands for the chosen row.
pub(super) fn needs_row(id: &str) -> bool {
    matches!(
        id,
        LABEL | STOP | COPY | OPEN | PREVIEW | MOVE | HTTP | HTTPS
    )
}

/// Commands of the view. The palette has one of its own to forward a port.
pub(super) fn hidden(id: &str) -> bool {
    needs_row(id) || matches!(id, ADD | TOGGLE)
}

impl Workbench {
    /// Whether the other computer can say which programs have a port.
    pub(super) fn knows_port_programs(&self) -> bool {
        let source = self.settings.get("remote.autoForwardPortsSource", "");
        self.authority().is_some() && source != "output"
    }
}

/// The keys of the list, with Ctrl as `cmd-` like in the other tables.
pub(crate) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    [
        (LABEL, if mac { "enter" } else { "f2" }, true),
        (STOP, "delete", true),
        (STOP, "cmd-backspace", mac),
        (COPY, "cmd-c", true),
    ]
    .into_iter()
    .filter_map(|(id, keys, wanted)| wanted.then_some((id, keys)))
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    Port(String),
    /// The last row, which forwards another port.
    Add,
}

/// What a typed text is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    New,
    Label,
    LocalPort,
}

impl Kind {
    /// `far` is for the ports of another computer.
    pub fn hint(self, far: bool) -> &'static str {
        say(match self {
            Self::New if far => "Port number or address (eg. 3000 or 10.10.10.10:2000).",
            Self::New => "Port number or address (eg. 3000 or 127.0.0.1:2000).",
            Self::Label => "Port label",
            Self::LocalPort => "New local port",
        })
    }

    /// Why a text can't be used.
    pub fn error(self, text: &str, ports: &[Port], far: bool) -> Option<&'static str> {
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        let high = |text: &str| text.parse::<u32>().is_ok_and(|port| port < 65536);
        let error = match self {
            Self::Label => return None,
            Self::New => {
                let (host, port) = text.rsplit_once(':').unwrap_or(("localhost", text));
                if !digits(port) || host.is_empty() || port.parse() == Ok(0) {
                    "Forwarded port should be a number or a host:port."
                } else if !high(port) {
                    TOO_HIGH
                } else if !far && !matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
                    "Only ports of this computer can be forwarded."
                } else {
                    let places = match host {
                        "[::1]" if !far => &["[::1]"][..],
                        "localhost" | "127.0.0.1" => &["localhost", "127.0.0.1"],
                        host => &[host],
                    };
                    let port = port.parse::<u32>().unwrap_or_default();
                    let known = places.iter().any(|host| {
                        let key = format!("{host}:{port}");
                        ports.iter().any(|port| port.key == key)
                    });
                    return known.then_some("Port is already forwarded");
                }
            }
            Self::LocalPort if !digits(text) => "Local port should be a number.",
            Self::LocalPort if !high(text) => TOO_HIGH,
            Self::LocalPort => {
                // The other computer has them often, and a tunnel takes another one here.
                let low = !far && matches!(text.parse::<u32>(), Ok(1..1024));
                return low.then_some("Choose a local port from 1024 to 65535.");
            }
        };
        Some(error)
    }
}

const TOO_HIGH: &str = "Port number must be ≥ 0 and < 65536.";

/// A row with an input, and the request that waits for its text.
pub(super) struct Edit {
    pub kind: Kind,
    /// `None` for a new port.
    pub key: Option<String>,
    request: u64,
}

pub(super) struct Ports {
    pub all: Vec<Port>,
    pub list: List<Row>,
    pub scroll: UniformListScrollHandle,
    pub edit: Option<Edit>,
    pub input: Entity<InputState>,
}

impl Port {
    /// What extensions add beside its name and beside its origin.
    pub(in crate::workbench) fn spots(&self) -> [MenuSpot; 2] {
        let [name, origin] = self.menus.unwrap_or_default();
        let spot = |place, menu| MenuSpot::new(place, menu, json!({"key":self.key}));
        [
            spot("ports/item/port/inline", name),
            spot("ports/item/origin/inline", origin),
        ]
    }

    /// The name, with the port that a program listens on.
    pub fn title(&self) -> String {
        let here = ["127.0.0.1:", "localhost:"];
        let port = here.iter().find_map(|host| self.key.strip_prefix(host));
        let place = port.unwrap_or(&self.key);
        match self.label.as_str() {
            "" => place.to_owned(),
            label => format!("{label} ({place})"),
        }
    }

    pub fn url(&self) -> String {
        format!("{}://{}", self.protocol, self.address)
    }
}

impl Ports {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.on_blur(&input.focus_handle(cx), window, |app, w, cx| {
            if w.is_window_active() {
                app.end_port_edit(true, false, w, cx);
            }
        })
        .detach();
        cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            all: vec![],
            list: List::new(cx),
            scroll: UniformListScrollHandle::new(),
            edit: None,
            input,
        }
    }

    pub fn rows(&self) -> Vec<Row> {
        let ports = self.all.iter().map(|port| Row::Port(port.key.clone()));
        ports.chain([Row::Add]).collect()
    }

    pub fn port(&self, key: &str) -> Option<&Port> {
        self.all.iter().find(|port| port.key == key)
    }

    pub fn chosen(&self) -> Option<&Port> {
        match self.list.chosen.as_ref()? {
            Row::Port(key) => self.port(key),
            Row::Add => None,
        }
    }

    pub fn receive(&mut self, all: Vec<Port>) {
        let at = self.at();
        self.all = all;
        if self.list.chosen.is_some() && self.at().is_none() {
            // The next row takes the place of one that is gone.
            let rows = self.rows();
            self.list.chosen = at.and_then(|at| rows.get(at).or(rows.last())).cloned();
        }
    }

    fn at(&self) -> Option<usize> {
        let chosen = self.list.chosen.as_ref()?;
        self.rows().iter().position(|row| row == chosen)
    }

    /// The list while it has the keyboard, for a menu of its row.
    pub fn focused_row(
        &self,
        w: &Window,
    ) -> Option<(UniformListScrollHandle, usize, Option<usize>)> {
        let is_open = self.list.is_focused(w) && !self.all.is_empty();
        is_open.then(|| (self.scroll.clone(), self.rows().len(), self.at()))
    }
}

impl Workbench {
    pub(super) fn ports_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == TOGGLE && self.bottom_visible && self.bottom == Bottom::Ports {
            return self.command(&Cmd("panel"), w, cx);
        }
        if matches!(id, LIST_PORTS | TOGGLE) {
            return self.show_bottom(Bottom::Ports, w, cx);
        }
        // On macOS Enter names a port, and there is no port in the last row.
        let add = id == LABEL && self.ports.list.chosen == Some(Row::Add);
        if self.require_trust_there(cx) && (self.host.is_some() || self.start_host(w, cx)) {
            self.execute(if add { ADD } else { id });
        }
    }

    /// The names that a shortcut can ask for.
    pub(super) fn ports_context(&self, w: &Window) -> [(&'static str, bool); 4] {
        let chosen = self.ports.chosen();
        [
            ("tunnelViewFocus", self.ports.list.is_focused(w)),
            ("tunnelCloseable", chosen.is_some_and(|port| !port.fixed)),
            ("tunnelChangeable", chosen.is_some()),
            ("forwardedPortsViewEnabled", true),
        ]
    }

    /// The kind of the chosen row, and the protocol of its port.
    pub(super) fn port_types(&self) -> [(&'static str, String); 2] {
        let kind = match self.ports.list.chosen {
            Some(Row::Port(_)) => "Forwarded",
            Some(Row::Add) => "Add",
            None => "",
        };
        let port = self.ports.chosen();
        let protocol = port.map_or(String::new(), |port| port.protocol.clone());
        [("tunnelType", kind.into()), ("tunnelProtocol", protocol)]
    }

    pub(super) fn focus_ports(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Without ports there is only a text and a button.
        if self.ports.list.chosen.is_none() && !self.ports.all.is_empty() {
            self.ports.list.chosen = self.ports.rows().first().cloned();
        }
        if let Some(focus) = &self.ports.list.focus {
            w.focus(focus, cx);
        }
        cx.notify();
    }

    pub(super) fn choose_port(&mut self, row: Row, w: &mut Window, cx: &mut Context<Self>) {
        self.ports.list.chosen = Some(row);
        if let Some(focus) = &self.ports.list.focus {
            w.focus(focus, cx);
        }
        cx.notify();
    }

    pub(super) fn ports_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        if self.ports.edit.is_some() && self.ports.input.focus_handle(cx).is_focused(w) {
            match key {
                "escape" => self.end_port_edit(false, true, w, cx),
                "enter" if self.port_error(cx).is_none() => self.end_port_edit(true, true, w, cx),
                "enter" => {}
                _ => return false,
            }
            return true;
        }
        if !self.ports.list.is_focused(w) || event.keystroke.modifiers != Default::default() {
            return false;
        }
        let rows = self.ports.rows();
        if matches!(key, "enter" | "space") {
            if self.ports.list.chosen == Some(Row::Add) {
                self.ports_command(ADD, w, cx);
            }
        } else if let Some(next) = step(rows.len(), self.ports.at(), key) {
            self.ports.list.chosen = Some(rows[next].clone());
            let near = gpui::ScrollStrategy::Nearest;
            self.ports.scroll.scroll_to_item(next, near);
            cx.notify();
        } else {
            return false;
        }
        true
    }

    /// The host asks for the chosen row, or for a text in one.
    pub(super) fn ask_port(
        &mut self,
        request: u64,
        kind: &str,
        key: Option<String>,
        value: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = match kind {
            "new" => Kind::New,
            "label" => Kind::Label,
            "localPort" => Kind::LocalPort,
            _ => {
                let key = self.ports.chosen().map(|port| port.key.clone());
                return self.reply(request, key.is_some(), json!(key));
            }
        };
        let far = self.authority().is_some();
        self.drop_port_edit();
        self.raise_tab(Bottom::Ports);
        self.ports.list.chosen = Some(key.clone().map_or(Row::Add, Row::Port));
        if let Some(at) = self.ports.at() {
            let near = gpui::ScrollStrategy::Nearest;
            self.ports.scroll.scroll_to_item(at, near);
        }
        self.ports.edit = Some(Edit { kind, key, request });
        self.ports.input.update(cx, |input, cx| {
            input.set_placeholder(kind.hint(far), w, cx);
            let end = value.len();
            input.set_value(value, w, cx);
            input.set_selected_range(0..end, cx);
        });
        w.focus(&self.ports.input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn port_error(&self, cx: &App) -> Option<&'static str> {
        let edit = self.ports.edit.as_ref()?;
        let text = self.ports.input.read(cx).value();
        let far = self.authority().is_some();
        edit.kind.error(text.trim(), &self.ports.all, far).map(say)
    }

    fn drop_port_edit(&mut self) {
        if let Some(edit) = self.ports.edit.take() {
            self.reply(edit.request, false, json!(null));
        }
    }

    /// The host doesn't wait any more.
    pub(super) fn dismiss_port_edit(&mut self, request: u64, cx: &mut Context<Self>) {
        self.ports.edit.take_if(|edit| edit.request == request);
        cx.notify();
    }

    /// `back` gives the list the keyboard. A text that can't be used is left.
    fn end_port_edit(&mut self, accept: bool, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if accept && self.port_error(cx).is_none() {
            if let Some(edit) = self.ports.edit.take() {
                let text = self.ports.input.read(cx).value();
                self.reply(edit.request, true, json!(text.trim()));
            }
        } else {
            self.drop_port_edit();
        }
        if let Some(focus) = self.ports.list.focus.as_ref().filter(|_| back) {
            w.focus(focus, cx);
        }
        cx.notify();
    }

    pub(super) fn port_menu(
        &mut self,
        row: Row,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_port(row, w, cx);
        let menu = RowMenu::new("TunnelContext").with([
            ("tunnelViewMultiSelection", "undefined".into()),
            ("portChangable", flag(self.ports.chosen().is_some())),
            ("protocolChangable", flag(true)),
        ]);
        let port = self.ports.chosen();
        let target = json!({"key":port.map(|port| &port.key)});
        let spot = MenuSpot::new("ports/item/context", Some(0), target);
        self.ask_and_show("port", menu, spot, at, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(key: &str, label: &str) -> Port {
        serde_json::from_value(json!({"key": key, "port": 3000, "label": label,
            "address": "127.0.0.1:4000", "protocol": "http", "origin": "User Forwarded"}))
        .unwrap()
    }

    #[test]
    fn only_free_ports_of_this_computer_can_be_typed() {
        let ports = [port("127.0.0.1:3000", ""), port("[::1]:4000", "")];
        let new = |text| Kind::New.error(text, &ports, false);
        for good in ["80", "4000", "localhost:4000", "[::1]:3000"] {
            assert_eq!(new(good), None, "{good}");
        }
        for (text, part) in [
            ("", "number"),
            ("a", "number"),
            ("localhost:", "number"),
            ("0", "number"),
            ("65536", "65536"),
            ("99999999999", "65536"),
            ("example.com:80", "this computer"),
            ("3000", "already"),
            ("localhost:3000", "already"),
            ("[::1]:4000", "already"),
        ] {
            let error = new(text).unwrap_or_else(|| panic!("{text}"));
            assert!(error.contains(part), "{text}: {error}");
        }
        let local = |text| Kind::LocalPort.error(text, &ports, false);
        assert_eq!(
            (local("0"), local("1024"), local("3000")),
            (None, None, None)
        );
        assert!(local("80").is_some() && local("x").is_some() && local("70000").is_some());
        assert_eq!(Kind::Label.error("any: thing", &ports, false), None);
    }

    #[test]
    fn another_computer_can_forward_ports_of_others() {
        let ports = [port("localhost:3000", ""), port("db:5432", "")];
        let new = |text| Kind::New.error(text, &ports, true);
        for good in ["80", "db:5433", "10.10.10.10:2000", "other:3000"] {
            assert_eq!(new(good), None, "{good}");
        }
        for text in ["3000", "localhost:3000", "127.0.0.1:3000", "db:5432", ":80"] {
            assert!(new(text).is_some(), "{text}");
        }
        assert_eq!(Kind::LocalPort.error("80", &ports, true), None);
    }

    #[test]
    fn a_port_is_named_by_its_label_and_place() {
        assert_eq!(port("127.0.0.1:3000", "").title(), "3000");
        assert_eq!(port("127.0.0.1:3000", "Site").title(), "Site (3000)");
        assert_eq!(port("[::1]:3000", "").title(), "[::1]:3000");
        assert_eq!(port("localhost:3000", "").title(), "3000");
        assert_eq!(port("db:3000", "Data").title(), "Data (db:3000)");
        assert_eq!(port("[::1]:3000", "").url(), "http://127.0.0.1:4000");
    }
}
