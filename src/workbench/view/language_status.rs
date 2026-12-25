//! Document-specific language service status and profile-pinned entries.
use super::*;
use gpui::{AnyElement, Pixels, TimedTransformation, Transformation};
use host::LanguageStatusItem;
use parts::{Items, run};
use std::{collections::BTreeSet, fs, sync::LazyLock};

type Pins = BTreeSet<String>;
const PINS: &str = "language-status.json";

fn load_pins(dir: &Path) -> anyhow::Result<Pins> {
    match fs::File::open(dir.join(PINS)) {
        Ok(file) => Ok(crate::small_file::read(file)?),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Pins::new()),
        Err(err) => Err(err.into()),
    }
}

fn set_pin(dir: &Path, id: &str, pinned: bool) -> anyhow::Result<Pins> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("language-status.lock"),
        "Language status preferences are busy",
    )?;
    let mut pins = load_pins(dir)?;
    if pinned {
        pins.insert(id.to_owned());
    } else {
        pins.remove(id);
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &pins)?;
    crate::long_path::persist(file, dir.join(PINS))?;
    Ok(pins)
}

#[derive(Default)]
pub(in crate::workbench) struct LanguageStatus {
    pub(in crate::workbench) revision: u64,
    pub(in crate::workbench) items: Vec<LanguageStatusItem>,
    glyphs: BTreeMap<char, Vec<u8>>,
    pub(in crate::workbench) pinned: Pins,
    pub(in crate::workbench) anchor: Option<Pixels>,
    timer: Option<Task<()>>,
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) first_row: Vec<gpui::Bounds<Pixels>>,
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) indicator: Option<gpui::Point<Pixels>>,
}

impl LanguageStatus {
    pub(in crate::workbench) fn load() -> Self {
        Self {
            pinned: settings::profile()
                .and_then(|dir| load_pins(&dir))
                .unwrap_or_default(),
            ..Default::default()
        }
    }

    pub(in crate::workbench) fn replace(&mut self, revision: u64, items: Vec<LanguageStatusItem>) {
        if items.is_empty() {
            self.dismiss();
        }
        self.glyphs = status::glyphs(items.iter().flat_map(|s| s.parts.iter().chain(&s.short)));
        self.revision = revision;
        self.items = items;
    }

    pub(in crate::workbench) fn dismiss(&mut self) {
        self.anchor = None;
        self.timer = None;
    }
}

/// A picture for something that takes a while.
pub(in crate::workbench) fn turning(picture: gpui::Svg) -> gpui::Svg {
    picture.with_timed_transformation(TimedTransformation::rotation(
        Duration::from_millis(1250),
        Transformation::default(),
    ))
}

impl Workbench {
    fn language_hover(&mut self, over: bool, window: &Window, cx: &mut Context<Self>) {
        self.language_status.timer = None;
        if self.language_status.anchor.is_some() == over {
            return;
        }
        let x = window.mouse_position().x;
        self.language_status.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(if over { 280 } else { 220 }))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.language_status.anchor = over.then_some(x);
                cx.notify();
            });
        }));
    }

    fn language_action(&mut self, id: &str, revision: u64, cx: &mut Context<Self>) {
        self.language_status.dismiss();
        self.send(json!({"type":"languageStatusAction", "id":id, "revision":revision}));
        cx.notify();
    }

    pub(super) fn status_spinner(&self, tint: u32) -> gpui::Svg {
        static LOADING: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb19}').unwrap());
        turning(icon(self.product_icons.get("loading", &LOADING), 14., tint))
    }

    pub(super) fn language_status_items(
        &self,
        right: &mut Vec<(f64, AnyElement)>,
        items: &Items,
        cx: &mut Context<Self>,
    ) {
        let state = &self.language_status;
        // They are about the active editor of all windows.
        let Some(first) = state.items.first().filter(|_| !self.groups.aside()) else {
            return;
        };
        static SYMBOLS: LazyLock<[Vec<u8>; 3]> = LazyLock::new(|| {
            ['\u{eb0f}', '\u{ebe5}', '\u{ebe6}'].map(|c| icons::codicon(c).unwrap())
        });
        let index = match first.severity {
            3 => 2,
            2 => 1,
            _ => 0,
        };
        let symbol = self.product_icons.get(
            ["bracket", "bracket-dot", "bracket-error"][index],
            &SYMBOLS[index],
        );
        let tint = self.status_palette(cx).status_text;
        let busy = state
            .items
            .iter()
            .any(|item| item.busy && !state.pinned.contains(&item.id));
        let button = row();
        #[cfg(feature = "smoke")]
        let button = button.on_children_prepainted(cx.processor(
            |this, bounds: Vec<gpui::Bounds<Pixels>>, _, _| {
                this.language_status.indicator = bounds.first().map(|b| b.center());
            },
        ));
        let button = button
            .h_full()
            .px(px(3.))
            .gap(px(3.))
            .child(icon(symbol, 16., tint))
            .when(busy, |s| s.child(self.status_spinner(tint)));
        let press = run(|app, w, cx| {
            // A key opens it at the end of the bar, where the item is.
            let mouse = w.mouse_position();
            let size = w.viewport_size();
            let clicked = mouse.y >= size.height - px(app.status_height());
            app.language_status.timer = None;
            app.language_status.anchor = Some(if clicked { mouse.x } else { size.width });
            cx.notify();
        });
        let button = items
            .add_at(100.15, "language-status", button, press, cx)
            .says("Language Status")
            .on_hover(cx.listener(|this, over: &bool, w, cx| this.language_hover(*over, w, cx)));
        right.push((100.15, button.into_any_element()));

        let revision = state.revision;
        for item in &state.items {
            if !state.pinned.contains(&item.id) {
                continue;
            }
            let parts = if item.short.is_empty() {
                &item.parts
            } else {
                &item.short
            };
            let title = if item.detail.is_empty() {
                item.name.clone()
            } else {
                format!("{} — {}", item.name, item.detail)
            };
            let label = row()
                .h_full()
                .min_w_0()
                .max_w(px(230.))
                .overflow_hidden()
                .when(item.busy, |s| s.child(self.status_spinner(tint)));
            let id = item.id.clone();
            let press = run(move |app, _, cx| app.language_action(&id, revision, cx));
            let press = press.filter(|_| item.command.is_some());
            let label = items
                .add_at(
                    100.05,
                    format!("language-pin-{}", item.id),
                    label,
                    press,
                    cx,
                )
                .says(title.clone())
                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay());
            right.push((
                100.05,
                self.status_label(label, parts, &state.glyphs, tint)
                    .into_any_element(),
            ));
        }
    }

    pub(super) fn language_status_popup(
        &self,
        shown_in: u64,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let x = (self.language_status.anchor)
            .filter(|_| self.groups.front_window() == shown_in && !self.groups.aside())?;
        Some(self.language_status_list(x, window, cx))
    }

    fn language_status_list(
        &self,
        x: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let size = window.viewport_size();
        let width = px(380.).min((size.width - px(12.)).max(px(0.)));
        let left = (x - width / 2.)
            .min(size.width - width - px(6.))
            .max(px(6.));
        col()
            .id("language-status-menu")
            .absolute()
            .left(left)
            .bottom(px(22.))
            .w(width)
            .max_h((size.height - px(55.)).max(px(0.)))
            .overflow_y_scroll()
            .occlude()
            .children(webview_cutout(cx))
            .rounded(px(4.))
            .raised(colors)
            .bg(rgb(colors.picker))
            .border_1()
            .border_color(rgb(colors.input_border))
            .text_color(rgb(colors.text))
            .text_size(px(13.))
            .on_hover(cx.listener(|this, over: &bool, w, cx| this.language_hover(*over, w, cx)))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.language_status.dismiss();
                cx.notify();
            }))
            .children(
                self.language_status
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| self.language_status_row(i, item, cx)),
            )
    }

    fn language_status_row(
        &self,
        i: usize,
        item: &LanguageStatusItem,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let state = &self.language_status;
        let revision = state.revision;
        let pinned = state.pinned.contains(&item.id);
        let (name, glyph, tint) = match item.severity {
            3 => (
                "error",
                icons::ERROR,
                theme::named_color(cx, "editorError.foreground", colors.picker).unwrap_or(0xf14c4c),
            ),
            2 => (
                "warning",
                icons::WARNING,
                theme::named_color(cx, "editorWarning.foreground", colors.picker)
                    .unwrap_or(0xcca700),
            ),
            _ => ("info", icons::INFO, colors.dim),
        };
        let label = self.status_label(
            row()
                .id(("language-title", i))
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .when(item.parts.is_empty(), |s| s.child(item.name.clone())),
            &item.parts,
            &state.glyphs,
            colors.text,
        );
        static PIN: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb2b}').unwrap());
        let (pin_title, pin_glyph) = if pinned {
            (
                "Unpin from Status Bar",
                self.product_icons.get("pinned", icons::pinned(false)),
            )
        } else {
            ("Pin to Status Bar", self.product_icons.get("pin", &PIN))
        };
        let id = item.id.clone();
        let pin = tool_button(("toggle-language-pin", i), pin_title, cx)
            .child(icon(pin_glyph, 15., colors.text))
            .on_click(cx.listener(move |this, _, _, cx| {
                match settings::profile().and_then(|dir| set_pin(&dir, &id, !pinned)) {
                    Ok(pins) => this.language_status.pinned = pins,
                    Err(error) => this.message("error", error.to_string(), cx),
                }
                cx.notify();
            }));
        let container = col();
        #[cfg(feature = "smoke")]
        let container = container.when(i == 0, |s| {
            s.on_children_prepainted(cx.processor(
                |this, bounds: Vec<gpui::Bounds<Pixels>>, _, _| {
                    this.language_status.first_row = bounds;
                },
            ))
        });
        container
            .flex_shrink_0()
            .px(px(12.))
            .py(px(8.))
            .gap(px(3.))
            .when(i > 0, |s| s.border_t_1().border_color(rgb(colors.border)))
            .child(
                row()
                    .gap(px(7.))
                    .child(icon(self.product_icons.get(name, glyph), 15., tint))
                    .child(label)
                    .when(item.busy, |s| s.child(self.status_spinner(colors.text)))
                    .child(spacer())
                    .child(pin),
            )
            .when(!item.detail.is_empty(), |s| {
                s.child(div().ml(px(22.)).child(item.detail.clone()))
            })
            .child(
                row()
                    .ml(px(22.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .when_some(item.command.clone(), |s, command| {
                        let id = item.id.clone();
                        s.child(
                            div()
                                .id(("language-action", i))
                                .min_w_0()
                                .truncate()
                                .cursor_pointer()
                                .text_color(rgb(colors.link))
                                .link(command.clone(), cx)
                                .child(command)
                                .when_some(item.tooltip.clone(), |s, tooltip| {
                                    s.tooltip(move |w, cx| {
                                        Tooltip::new(tooltip.clone()).build(w, cx)
                                    })
                                    .tooltip_show_delay(tip_delay::delay())
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.language_action(&id, revision, cx)
                                })),
                        )
                    })
                    .child(spacer())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(colors.dim))
                            .child(item.source.clone()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_pins_preserve_other_extensions_and_windows() -> anyhow::Result<()> {
        let profile = tempfile::tempdir()?;
        let dir = profile.path();
        assert!(load_pins(dir)?.is_empty());
        let old = set_pin(dir, "one/index", true)?;
        set_pin(dir, "two/index", true)?;
        let new = set_pin(dir, "one/index", false)?;
        assert!(old.contains("one/index"));
        assert_eq!(new, Pins::from(["two/index".into()]));
        assert_eq!(new, load_pins(dir)?);
        Ok(())
    }
}
