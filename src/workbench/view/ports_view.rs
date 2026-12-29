//! The table of forwarded ports, with the last row to forward another one.
use super::*;
use crate::host::Port;
use gpui::StatefulInteractiveElement as _;
use menus::{
    MenuSpot, between,
    items::{Facts, flag},
    rows::tools_in,
};
use ports::{ADD, COPY, Kind, LABEL, OPEN, Row as Line, STOP};
use std::sync::LazyLock;

const ROW: f32 = 24.;

macro_rules! glyph {
    ($name:ident, $letter:literal) => {
        static $name: LazyLock<Vec<u8>> =
            LazyLock::new(|| icons::codicon($letter).unwrap_or_else(|| icons::ADD.to_vec()));
    };
}
glyph!(CIRCLE, '\u{ebb5}');
glyph!(TAG, '\u{ea66}');
glyph!(CLOSE, '\u{ea76}');
glyph!(CLIPPY, '\u{eac0}');
glyph!(GLOBE, '\u{eb01}');
glyph!(OPEN_PREVIEW, '\u{eb28}');

fn cell() -> Div {
    row().flex_1().min_w_0().h_full().gap(px(4.)).pr(px(10.))
}

impl Workbench {
    pub(super) fn ports_view(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let (ports, far) = (&self.ports, self.authority().is_some());
        let rows = ports.rows();
        let body = col()
            .id("ports")
            .rows(say("Ports"), rows.len())
            .size_full()
            .text_size(px(13.))
            // The keys of the list are not for the input in a row.
            .when(ports.edit.is_none(), |s| s.key_context("PortsView"))
            .when_some(ports.list.focus.as_ref(), |s, focus| s.track_focus(focus));
        if ports.all.is_empty() && ports.edit.is_none() {
            let text = match far {
                true => {
                    "No forwarded ports. Forward a port to access your running services locally."
                }
                false => {
                    "No forwarded ports. Forward a port to give a service on this computer another address."
                }
            };
            return body.child(
                col()
                    .w_full()
                    .px(px(20.))
                    .py(px(10.))
                    .gap(px(12.))
                    .items_start()
                    .child(say(text))
                    .child(button(ADD, "Forward a Port", cx)),
            );
        }
        let head = |text| {
            let label = div().min_w_0().truncate().child(say(text));
            cell().font_weight(FontWeight::SEMIBOLD).child(label)
        };
        let count = rows.len();
        body.child(
            row()
                .flex_shrink_0()
                .w_full()
                .h(px(ROW))
                .pl(px(40.))
                .pr(px(8.))
                .child(head(say("Port")))
                .child(head(say("Forwarded Address")))
                .when(far, |s| s.child(head(say("Running Process")).flex_grow(2.)))
                .child(head(say("Origin"))),
        )
        .child(
            uniform_list(
                "port-rows",
                count,
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    let rows = range.filter_map(|ix| Some((ix, rows.get(ix)?)));
                    rows.map(|(ix, row)| app.port_row(ix, row, colors, cx))
                        .collect()
                }),
            )
            .track_scroll(&ports.scroll)
            .with_decoration(self.bars(&ports.scroll))
            .flex_1()
            .min_h_0(),
        )
    }

    fn port_row(
        &self,
        ix: usize,
        line: &Line,
        colors: theme::Palette,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let chosen = self.ports.list.chosen.as_ref() == Some(line);
        let port = match line {
            Line::Port(key) => self.ports.port(key),
            Line::Add => None,
        };
        let edit = self.ports.edit.as_ref();
        let kind = edit.filter(|edit| edit.key.as_ref() == port.map(|port| &port.key));
        let kind = kind.map(|edit| edit.kind);
        let words = match port {
            Some(port) => {
                let (title, address) = (port.title(), port.url());
                roles::words([&*title, &*address, &*phrase(&port.origin)])
            }
            None => say("Add Port").to_owned(),
        };
        let clicked = line.clone();
        let opened = line.clone();
        let whole = list_row(ix, chosen, colors)
            .h(px(ROW))
            .says(words)
            .follows(chosen, self)
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                app.choose_port(clicked.clone(), w, cx);
                if clicked == Line::Add && event.click_count() == 2 {
                    app.ports_command(ADD, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.port_menu(opened.clone(), event.position, w, cx);
                }),
            );
        let Some(port) = port else {
            let whole = whole.gap_0().pl(px(40.));
            return match kind {
                Some(kind) => whole.child(cell().child(self.port_input(kind, cx))),
                None => whole.child(
                    row()
                        .id("add-port")
                        .named(Role::Button, "Add Port")
                        .h(px(20.))
                        .px(px(10.))
                        .rounded(px(2.))
                        .filled(colors)
                        .hover(|s| s.bg(rgb(colors.button_hover)))
                        .child(say("Add Port"))
                        .on_click(cx.listener(|app, _, w, cx| {
                            cx.stop_propagation();
                            app.choose_port(Line::Add, w, cx);
                            app.ports_command(ADD, w, cx);
                        })),
                ),
            }
            .into_any_element();
        };
        let [name_spot, origin_spot] = port.spots();
        let beside_name = ("TunnelInline", "0_manage", Some(&name_spot));
        let beside_link = ("TunnelLocalAddressInline", "", None);
        let [beside_name, beside_link] =
            [beside_name, beside_link].map(|menu| self.port_tools(menu, port, chosen, cx));
        let beside_origin = self.spot_buttons(&origin_spot, "port", chosen, cx);
        let name = div().min_w_0().truncate().child(port.title());
        let key = port.key.clone();
        let link = div()
            .id("address")
            .link(port.url(), cx)
            .min_w_0()
            .truncate()
            .text_color(rgb(colors.link))
            .child(port.address.clone())
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.choose_port(Line::Port(key.clone()), w, cx);
                app.ports_command(OPEN, w, cx);
            }));
        whole
            .gap_0()
            .group("port")
            .child(
                row()
                    .w(px(40.))
                    .justify_center()
                    .child(icon(&CIRCLE, 14., colors.dim)),
            )
            .child(match kind {
                Some(Kind::Label) => cell().child(self.port_input(Kind::Label, cx)),
                _ => cell().child(name).child(div().flex_1()).child(beside_name),
            })
            .child(match kind {
                Some(Kind::LocalPort) => cell().child(self.port_input(Kind::LocalPort, cx)),
                _ => cell().child(link).child(div().flex_1()).child(beside_link),
            })
            .when(self.authority().is_some(), |s| {
                let text = port.process.clone();
                let process = div().id("process").min_w_0().truncate().child(text.clone());
                let process = process.when(!text.is_empty(), |s| {
                    s.tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                });
                s.child(cell().flex_grow(2.).child(process))
            })
            .child(
                cell()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(phrase(&port.origin).into_owned()),
                    )
                    .child(div().flex_1())
                    .children(beside_origin),
            )
            .into_any_element()
    }

    /// The buttons of a column, there while the mouse is over the row or it is
    /// chosen.
    fn port_tools(
        &self,
        (menu, group, spot): (&str, &str, Option<&MenuSpot>),
        port: &Port,
        chosen: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let facts = Facts::default().with([
            ("tunnelType", "Forwarded".into()),
            ("tunnelCloseable", flag(!port.fixed)),
        ]);
        let color = theme::palette(cx).icon;
        let own = tools_in(menu, group, &facts).into_iter().map(|tool| {
            let glyph: &[u8] = match tool.id {
                LABEL => &TAG,
                STOP => &CLOSE,
                COPY => &CLIPPY,
                OPEN => &GLOBE,
                _ => &OPEN_PREVIEW,
            };
            let line = Line::Port(port.key.clone());
            let button = tool_button(tool.id, tool.title, cx)
                .size(px(20.))
                .child(icon(glyph, 16., color))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.choose_port(line.clone(), w, cx);
                    app.ports_command(tool.id, w, cx);
                }));
            (tool.order, button)
        });
        let own = own.collect();
        let added = spot.map(|spot| self.spot_tools(spot, "port", cx));
        row()
            .flex_shrink_0()
            .gap(px(4.))
            .when(!chosen, |s| {
                s.invisible().group_hover("port", |s| s.visible())
            })
            .children(between(own, added.into_iter().flatten()))
    }

    fn port_input(&self, kind: Kind, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let typed = !self.ports.input.read(cx).value().is_empty();
        let error = self.port_error(cx).filter(|_| typed);
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .h(px(ROW - 2.))
                    .px(px(3.))
                    .field(colors)
                    .border_1()
                    .border_color(rgb(match error {
                        Some(_) => theme::validation(cx, "error", colors.panel)[2],
                        None => colors.accent,
                    }))
                    .child(
                        Input::new(&self.ports.input)
                            .aria_label(kind.hint(self.authority().is_some()))
                            .appearance(false)
                            .bordered(false)
                            .size_full()
                            .px_0(),
                    ),
            )
            .children(error.map(|text| {
                let layer = remark("error", text.to_owned(), cx).max_w(px(320.));
                div()
                    .absolute()
                    .top(px(ROW - 6.))
                    .left_0()
                    .child(gpui::deferred(gpui::anchored().child(layer)).with_priority(1))
            }))
    }
}
