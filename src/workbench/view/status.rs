use super::*;
use crate::workbench::source_control::working::Busy;
use host::{StatusEntry, StatusPart};
use language_status::turning;
use parts::{Items, run};

pub(in crate::workbench) fn glyphs<'a>(
    parts: impl IntoIterator<Item = &'a StatusPart>,
) -> BTreeMap<char, Vec<u8>> {
    let mut glyphs = BTreeMap::new();
    for part in parts {
        if let StatusPart::Icon { icon, .. } = part
            && !glyphs.contains_key(icon)
            && let Some(glyph) = icons::codicon(*icon)
        {
            glyphs.insert(*icon, glyph);
        }
    }
    glyphs
}

fn update(items: &mut Vec<StatusItem>, entry: StatusEntry) {
    let index = items.iter().position(|item| item.entry.id == entry.id);
    if entry.text.is_empty() && entry.parts.is_empty() {
        if let Some(index) = index {
            items.remove(index);
        }
        return;
    }
    let glyphs = glyphs(&entry.parts);
    let item = StatusItem { entry, glyphs };
    if let Some(index) = index {
        items[index] = item;
    } else {
        items.push(item);
    }
    // Order on both sides is left-to-right. Stable ties retain creation
    // order, including when an extension updates a label in place.
    items.sort_by(|a, b| {
        b.entry
            .priority
            .total_cmp(&a.entry.priority)
            .then_with(|| b.entry.secondary.cmp(&a.entry.secondary))
    });
}

impl Workbench {
    pub(in crate::workbench) fn update_status(&mut self, entry: StatusEntry) {
        update(&mut self.status, entry);
    }

    pub(in crate::workbench) fn status_label(
        &self,
        mut label: Stateful<Div>,
        parts: &[StatusPart],
        glyphs: &BTreeMap<char, Vec<u8>>,
        foreground: u32,
    ) -> Stateful<Div> {
        for part in parts {
            match part {
                StatusPart::Text { text } => {
                    label = label.child(div().min_w_0().truncate().child(text.clone()))
                }
                StatusPart::Icon {
                    icon: ch,
                    icon_id,
                    spin,
                } => {
                    if let Some(svg) = self
                        .product_icons
                        .lookup(icon_id)
                        .or_else(|| glyphs.get(ch).map(Vec::as_slice))
                    {
                        let picture = icon(svg, 14., foreground);
                        label = label.child(if *spin { turning(picture) } else { picture });
                    }
                }
            }
        }
        label
    }

    fn extension_status_item(
        &self,
        item: &StatusItem,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let entry = &item.entry;
        let style = theme::status::style(
            cx,
            self.status_palette(cx),
            entry.color.as_ref(),
            entry.background.as_deref(),
        );
        let press = (entry.command.is_some())
            .then(|| {
                let id = entry.id.clone();
                let revision = entry.revision;
                run(move |app, _, _| {
                    app.send(json!({"type":"statusClick","id":id,"revision":revision}));
                })
            })
            .flatten();
        let label = row()
            .h_full()
            .min_w_0()
            .max_w(px(300.))
            .overflow_hidden()
            .text_color(rgb(style.foreground))
            .when(entry.background.is_some(), |s| {
                s.px(px(5.)).bg(rgb(style.background))
            })
            .when(entry.parts.is_empty(), |s| {
                s.child(div().truncate().child(entry.text.clone()))
            });
        let order = if entry.left {
            f64::INFINITY
        } else {
            entry.priority
        };
        let lit = lit(&style, cx);
        let id = format!("status-{}", entry.id);
        let label = items.add_lit(order, id, label, press, Some(lit), cx);
        let label = label.says(entry.spoken.as_ref().unwrap_or(&entry.text).clone());
        self.status_label(label, &entry.parts, &item.glyphs, style.foreground)
            .map(|s| match &entry.tooltip {
                _ if entry.asks => {
                    let ask = json!({"of":"status","id":entry.id});
                    rich_tip::rich_tip(s, ask, cx)
                }
                Some(text) if !text.is_empty() => {
                    let text = text.clone();
                    s.tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                }
                _ => s,
            })
    }

    /// The empty bar at the bottom of a window, and what draws its items.
    pub(super) fn status_frame<'a>(
        &self,
        bar: &'a parts::Bar,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, Items<'a>) {
        let colors = self.status_palette(cx);
        // An item inside the bar may have another ring than the bar itself.
        let ring = match bar.selected() {
            true => "statusBarItem.focusBorder",
            false => "statusBar.focusBorder",
        };
        let ring = theme::color(cx, ring, colors.status, colors.status_text);
        let items = bar.draw(ring, 4., w).lit(status_hover(colors, cx));
        let status = row()
            .id("status-bar")
            .named(Role::Status, "Status Bar")
            .h(px(22.))
            .flex_shrink_0()
            .relative()
            .text_size(px(12.))
            .gap(px(5.))
            .pr(px(7.))
            .overflow_hidden()
            .bg(rgb(colors.status))
            .text_color(rgb(colors.status_text))
            .border_t_1()
            .border_color(self.status_line(cx))
            .track_focus(&bar.focus)
            // Later than its items, which show that they are pressed.
            .on_any_mouse_down(|_, w, _| w.prevent_default())
            .on_key_down(cx.listener(Self::status_key));
        (status, items)
    }

    pub(super) fn status_bar(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = self.status_palette(cx);
        let glyph = |name, glyph, size| {
            icon(
                self.product_icons.get(name, glyph),
                size,
                colors.status_text,
            )
        };
        let command = |id| run(move |app, w, cx| app.command(&Cmd(id), w, cx));
        let (mut status, items) = self.status_frame(&self.parts.status, w, cx);
        let named = |name: &str, surface, usual| {
            theme::color(cx, &format!("statusBarItem.{name}"), surface, usual)
        };
        let back = named("remoteBackground", colors.status, colors.badge);
        let text = named("remoteForeground", back, colors.badge_text);
        let hover = named("remoteHoverBackground", colors.status, back);
        let lit = parts::Lit {
            back: hover,
            text: named("remoteHoverForeground", hover, text),
            down: gpui::rgb(hover),
        };
        let place = self.place_note();
        let sign = match &place {
            Some(place) if place.busy => self.status_spinner(text),
            Some(place) if place.lost => icon(
                self.product_icons.get("alert", icons::drawn('\u{ea6c}')),
                14.,
                text,
            ),
            _ => icon(self.product_icons.get("remote", icons::REMOTE), 15., text),
        };
        let remote = row()
            .h_full()
            .bg(rgb(back))
            .text_color(rgb(text))
            .child(sign);
        let remote = match &place {
            Some(place) => remote.px(px(10.)).gap(px(4.)).child(place.text.clone()),
            None => remote.w(px(35.)).justify_center(),
        };
        // Without anything to choose, the sign leads to all commands.
        let (press, title) = match self.has_remote_menu() {
            true => (distant::menu::SHOW, "Open a Remote Window"),
            false => ("commands", "Show All Commands"),
        };
        let press = command(press);
        let remote = items.add_lit(f64::INFINITY, "quick-access", remote, press, Some(lit), cx);
        status = status.child(match place {
            Some(distant_view::PlaceNote { text, tip, .. }) => match tip {
                Some(tip) => remote
                    .says(text)
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay()),
                None => rich_tip::rich_tip(remote.says(text), json!({"of":"place"}), cx),
            },
            None => remote.says(title),
        });
        if self.notice_corner() == [false, true] {
            status = status.child(self.status_bell(f64::INFINITY, &items, colors, cx));
        }
        if let Some(label) = self.zoom_label() {
            let item = row().child(label.clone());
            status = status.child(
                items
                    .add("zoom-status", item, command(frame::ZOOM_RESET), cx)
                    .says(format!("Zoom: {label}"))
                    .tooltip(move |w, cx| {
                        Tooltip::new(format!("Zoom: {label}. Click to reset.")).build(w, cx)
                    })
                    .tooltip_show_delay(tip_delay::delay()),
            );
        }
        if !self.is_trusted() {
            let item = row()
                .gap(px(4.))
                .child(glyph("shield", trust_view::shield(), 14.))
                .child(say("Restricted Mode"));
            let press = run(|app, w, cx| app.manage_trust(w, cx));
            status = status.child(
                items
                    .add("trust-status", item, press, cx)
                    .says("Restricted Mode")
                    .tooltip({
                        let place = self.trust_scope().name();
                        move |w, cx| Tooltip::new(format!("Running in Restricted Mode. Some features are disabled because this {place} is not trusted.")).build(w, cx)
                    })
                    .tooltip_show_delay(tip_delay::delay()),
            );
        }
        if !self.git.branch.is_empty() && self.scm.active.is_none() {
            let (sign, branch) = self.branch_item();
            let tip = self.branch_tip(&branch);
            let is_free = self.git_busy_with().is_none();
            let turns = self.git_busy_with() == Some(Busy::Checkout);
            let label = if self.repositories.all.len() > 1 {
                format!("{} • {branch}", self.git_folder_name())
            } else {
                branch
            };
            let spoken = format!("Branch {label}");
            let item = row()
                .gap(px(4.))
                .child(match turns {
                    true => self.status_spinner(colors.status_text),
                    false => glyph(sign.0, icons::drawn(sign.1), 14.),
                })
                .child(div().max_w(px(225.)).truncate().child(label));
            let press = run(move |app, w, cx| {
                if is_free {
                    app.git_command("git.checkout", w, cx);
                }
            });
            status = status.child(
                items
                    .add("branch", item, press, cx)
                    .says(spoken)
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay()),
            );
            if let Some(sync) = self.sync_item() {
                let item = row()
                    .gap(px(4.))
                    .child(match sync.spins {
                        true => turning(glyph(sync.sign.0, icons::drawn(sync.sign.1), 14.)),
                        false => glyph(sync.sign.0, icons::drawn(sync.sign.1), 14.),
                    })
                    .when(!sync.text.is_empty(), |s| s.child(sync.text));
                let command = sync.command;
                let press = run(move |app, w, cx| {
                    if let Some(id) = command {
                        app.git_command(id, w, cx);
                    }
                });
                let tip = sync.tip;
                let spoken = match tip.is_empty() {
                    true => "Synchronize Changes".to_owned(),
                    false => tip.to_string(),
                };
                let item = items.add("git-sync", item, press, cx).says(spoken);
                status = status.child(item.when(!tip.is_empty(), |s| {
                    s.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                }));
            }
        }
        if self.terminals.records() {
            let spinner = self.status_spinner(colors.status_text);
            let item = row().gap(px(4.)).child(spinner);
            status = status.child(item.child(say("Recording terminal session...")));
        }
        status = self.scm_status_bar(status, &items, cx);
        status = self.problem_status(status, &items, cx);
        if let Some((count, tip)) = self.ports_note() {
            let item = row()
                .gap(px(4.))
                .child(glyph("radio-tower", icons::drawn('\u{eb34}'), 14.))
                .child(count);
            let item = items.add("ports-status", item, command(LIST_PORTS), cx);
            status = status.child(
                item.says(tip.clone())
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay()),
            );
        }
        status = self.profile_status(status, &items, cx);
        if self.debug_status_item() {
            let launch = self.debug.last_launch.clone().unwrap_or_default();
            let spoken = roles::words(["Debug", &launch]);
            let item = row()
                .gap(px(4.))
                .min_w_0()
                .max_w(px(170.))
                .child(glyph("debug-alt-small", debug::ICON, 15.))
                .child(div().truncate().child(launch));
            status = status.child(
                items
                    .add("debug-status", item, command("debug.selectAndStart"), cx)
                    .says(spoken)
                    .tooltip(|w, cx| {
                        Tooltip::new("Select and Start Debug Configuration").build(w, cx)
                    })
                    .tooltip_show_delay(tip_delay::delay()),
            );
        }
        for progress in self.progress.values().rev() {
            let id = progress.id;
            // A message or a view says it already.
            if progress.place == host::ProgressPlace::View || self.progress_is_seen(id) {
                continue;
            }
            let mut label = notices::text::Text::linked(&progress.title).shown;
            let percent = progress.percent.map(|percent| format!("{percent:.0}%"));
            if !progress.message.is_empty() {
                label.push_str(" · ");
                label.push_str(&progress.message);
            }
            let spoken = label.clone();
            let stop = if progress.skips { "Skip" } else { "Cancel" };
            let item = row()
                .gap(px(5.))
                .min_w_0()
                .max_w(px(300.))
                .child(glyph("refresh", icons::REFRESH, 13.))
                .child(
                    div()
                        .id(("progress", id as usize))
                        .min_w_0()
                        .truncate()
                        .child(label.clone())
                        .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay()),
                )
                // Also beside a text that is too long.
                .children(percent.map(|percent| div().flex_shrink_0().child(percent)))
                .when(progress.cancellable, |s| {
                    s.child(
                        tool_button(("cancel-progress", id as usize), stop, cx)
                            .size(px(16.))
                            .child(glyph("close", icons::CLOSE, 13.))
                            .on_click(
                                cx.listener(move |app, _, w, cx| app.stop_progress(id, w, cx)),
                            ),
                    )
                });
            let press = match progress.place {
                host::ProgressPlace::View => None,
                _ => command(notices::SHOW),
            };
            let item = items.add(format!("progress-{id}"), item, press, cx);
            status = status.child(item.says(spoken));
        }
        status = self.status_items(status, &items, w, cx);
        if self.notice_corner() == [false, false] {
            status = status.child(self.status_bell(f64::NEG_INFINITY, &items, colors, cx));
        }
        if self.is_metered() {
            status = status.child(self.metered_item(&items, cx));
        }
        status.children(items.finish())
    }

    /// The internet costs money.
    pub(super) fn metered_item(&self, items: &Items, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = self.status_palette(cx);
        let look = theme::status::style(cx, colors, None, Some("statusBarItem.warningBackground"));
        let glyph = (self.product_icons).get("radio-tower", icons::drawn('\u{eb34}'));
        let item = (row().h_full().justify_center())
            .bg(rgb(look.background))
            .child(icon(glyph, 14., look.foreground));
        let press = run(|app, w, cx| app.command(&Cmd(metered::CONFIGURE), w, cx));
        let item = items.add_at(f64::NEG_INFINITY, "metered", item, press, cx);
        item.says(translated("Metered Connection Enabled"))
            .tooltip(|w, cx| Tooltip::new(metered::TIP).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
    }

    fn status_bell(
        &self,
        order: f64,
        items: &Items,
        colors: theme::Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bell = self.notices.list.bell(self.notices.is_muted());
        let glyph = self.product_icons.get(bell.icon, icons::drawn(bell.glyph));
        let back = self.notices.list.center();
        let item = (row().h_full().justify_center())
            .when(back, |s| s.bg(rgb(colors.hover)))
            .child(icon(glyph, 14., colors.status_text));
        let press = run(|app, w, cx| app.notice_command(notices::TOGGLE, w, cx));
        let item = items.add_at(order, "notifications", item, press, cx);
        item.says(bell.tip.clone())
            .tooltip(move |w, cx| Tooltip::new(bell.tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
    }

    /// The zoom, the dimensions and the file size of the active picture.
    fn image_items(&self, items: &Items, cx: &mut Context<Self>) -> Vec<(f64, gpui::AnyElement)> {
        let (scale, size, bytes) = match self.active_viewer(cx) {
            Some(viewer) => {
                let viewer = viewer.read(cx);
                (viewer.scale().label(), viewer.size(), viewer.bytes())
            }
            None => (String::new(), None, self.played_bytes(cx)),
        };
        let press = run(|app, w, cx| app.command(&Cmd(media::ZOOM_LEVEL), w, cx));
        let mut shown = vec![];
        if size.is_some() {
            let item = div().child(scale.clone());
            let zoom = (items.add_at(102., "image-zoom", item, press, cx))
                .says(format!("Zoom: {scale}"))
                .tooltip(|w, cx| Tooltip::new("Select Zoom Level").build(w, cx))
                .tooltip_show_delay(tip_delay::delay());
            shown.push((102., zoom.into_any_element()));
        }
        let texts = [
            (
                101.,
                "image-dimensions",
                size.map(|(w, h)| format!("{w}x{h}")),
            ),
            (100., "media-file-size", bytes.map(unopened::size_text)),
        ];
        for (order, id, text) in texts {
            if let Some(text) = text {
                let item = items.add_at(order, id, div().child(text.clone()), None, cx);
                let item = item.says(text);
                shown.push((order, item.into_any_element()));
            }
        }
        shown
    }

    fn detected_language(
        &self,
        items: &Items,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(f64, gpui::AnyElement)> {
        let id = self.offered_language()?;
        let press = run(|app, w, cx| app.command(&Cmd(detection::DETECT), w, cx));
        let title = format!(
            "Accept Detected Language: {}",
            document::languages::title(id)
        );
        let key = self.list_key(detection::DETECT, [detection::KEY].into_iter(), w, cx);
        let title = key.map_or(title.clone(), |key| format!("{title} ({key})"));
        let bulb = div().child(icon(
            self.product_icons
                .get("lightbulb-autofix", icons::drawn('\u{eb13}')),
            14.,
            self.status_palette(cx).status_text,
        ));
        let bulb = (items.add_at(100.15, "language-detection", bulb, press, cx))
            .says(title.clone())
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay());
        Some((100.15, bulb.into_any_element()))
    }

    /// What the bar says about the active editor of its window.
    pub(super) fn editor_items(
        &self,
        items: &Items,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<(f64, gpui::AnyElement)> {
        let mut right = vec![];
        right.extend(self.image_items(items, cx));
        right.extend(self.detected_language(items, w, cx));
        let mut push = |order, id, item, text: &str, tip, command, cx: &mut Context<Self>| {
            let press = run(move |app, w, cx| app.command(&Cmd(command), w, cx));
            let item = (items.add_at(order, id, item, press, cx))
                .says(text.to_owned())
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                .tooltip_show_delay(tip_delay::delay());
            right.push((order, item.into_any_element()));
        };
        if self.scroll_lock.on() {
            push(
                102.,
                "scroll-lock",
                div().child(say("Scrolling Locked")),
                "Scrolling Locked",
                "Lock Scrolling Enabled",
                scroll_lock::TOGGLE,
                cx,
            );
        }
        if self.reader_optimized() {
            push(
                100.6,
                "status.editor.screenReaderMode",
                div().child(say("Screen Reader Optimized")),
                "Screen Reader Optimized",
                "Screen Reader Mode",
                signals::ASK_READER,
                cx,
            );
        }
        if self.tab_focus.on {
            push(
                100.7,
                "tab-focus-mode",
                div().child(say("Tab Moves Focus")),
                "Tab Moves Focus",
                "Let Tab Type Again",
                tab_focus::TOGGLE,
                cx,
            );
        }
        let tab = self.tabs.get(self.active);
        let compared = tab.filter(|tab| matches!(tab, Tab::Diff(..)));
        if let Some(doc) = compared.and_then(Tab::read_text) {
            let pos = doc.current_selection(cx).1;
            let place = format!("Ln {}, Col {}", pos.line + 1, pos.character + 1);
            let place = phrase(&place).into_owned();
            let tip = "Go to Line/Column";
            let text = format!("Line {}, Column {}", pos.line + 1, pos.character + 1);
            push(100.5, "cursor", div().child(place), &text, tip, "line", cx);
        }
        if let Some(indent) = self.cell_indentation() {
            let indent = phrase(&indent).into_owned();
            push(
                100.4,
                "notebook-indentation",
                div().child(indent.clone()),
                &indent,
                "Select Indentation",
                notebook::INDENTATION,
                cx,
            );
        }
        if let Some(doc) = self.tabs.get(self.active).and_then(Tab::text) {
            let position = match &self.tabs[self.active] {
                Tab::Custom(editor) if editor.navigation.is_some() => editor
                    .navigation
                    .as_ref()
                    .and_then(|nav| nav.selection)
                    .map(|(_, at)| at),
                _ => Some(doc.selection.1),
            };
            let lang = document::languages::title(doc.language());
            let tab = doc.indent;
            let indent = if tab.insert_spaces {
                format!("Spaces: {}", tab.step())
            } else {
                format!("Tab Size: {}", tab.tab_size)
            };
            let indent = phrase(&indent).into_owned();
            let columns = self.tabs.get(self.active).and_then(Tab::editor);
            if columns.is_some_and(|editor| self.selects_columns(editor)) {
                push(
                    100.8,
                    "column-selection-mode",
                    div().child(say("Column Selection")),
                    "Column Selection",
                    "Disable Column Selection Mode",
                    selecting::COLUMNS,
                    cx,
                );
            }
            // Editor indicators occupy the same priority range as in Code - OSS.
            if let Some(pos) = position {
                let place = format!("Ln {}, Col {}", pos.line + 1, pos.character + 1);
                let place = phrase(&place).into_owned();
                push(
                    100.5,
                    "cursor",
                    div().child(place),
                    &format!("Line {}, Column {}", pos.line + 1, pos.character + 1),
                    "Go to Line/Column",
                    "line",
                    cx,
                );
            }
            if self.typing.overtype {
                push(
                    100.45,
                    "editor-input-mode",
                    div().child(say("OVR")),
                    "Overtype",
                    "Enable Insert Mode",
                    typing::OVERTYPE,
                    cx,
                );
            }
            // A notebook has one encoding. Its indentation is also shown for a
            // cell without the cursor.
            let in_cell = matches!(self.tabs[self.active], Tab::Notebook(_));
            if !in_cell {
                push(
                    100.4,
                    "editor-indentation",
                    div().child(indent.clone()),
                    &indent,
                    "Select Indentation",
                    "indentation",
                    cx,
                );
            }
            // An extension decides how it keeps its files.
            let tab = &self.tabs[self.active];
            let encoded = !in_cell && !matches!(tab, Tab::Virtual(_) | Tab::Search(_));
            let encoding = div();
            #[cfg(feature = "smoke")]
            let encoding = encoding.on_children_prepainted(cx.processor(
                |app, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                    app.encoding_bounds = bounds.last().copied();
                },
            ));
            if encoded {
                push(
                    100.3,
                    "editor-encoding",
                    encoding.child(doc.format().short()),
                    doc.format().short(),
                    "Change File Encoding",
                    encoding::COMMAND,
                    cx,
                );
            }
            let language = row()
                .gap(px(4.))
                .child(icon(
                    self.product_icons.get("json", icons::JSON),
                    14.,
                    self.status_palette(cx).status_text,
                ))
                .child(lang.clone());
            push(
                100.1,
                "language-mode",
                language,
                &lang,
                "Select Language Mode",
                "languageMode",
                cx,
            );
        }
        let crlf = match self.tabs.get(self.active) {
            Some(Tab::Doc(doc)) => Some(doc.crlf),
            Some(Tab::Virtual(doc)) if doc.writable => Some(doc.crlf),
            _ => None,
        };
        if let Some(crlf) = crlf {
            let indicator = div();
            #[cfg(feature = "smoke")]
            let indicator = indicator.on_children_prepainted(cx.processor(
                |app, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                    app.eol_bounds = bounds.last().copied();
                },
            ));
            push(
                100.2,
                "editor-eol",
                indicator.child(if crlf { "CRLF" } else { "LF" }),
                if crlf { "CRLF" } else { "LF" },
                "Select End of Line Sequence",
                eol::COMMAND,
                cx,
            );
        }
        right
    }

    fn status_items(
        &self,
        mut bar: Stateful<Div>,
        items: &Items,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut right = Vec::new();
        for item in &self.status {
            let label = self.extension_status_item(item, items, cx);
            if item.entry.left {
                bar = bar.child(label);
            } else {
                right.push((item.entry.priority, label.into_any_element()));
            }
        }
        right.extend(self.editor_items(items, w, cx));
        if let Some(text) = &self.blame.status {
            let tip = self.blame.tooltip.clone();
            let generation = self.blame.generation;
            let bar_item = row();
            #[cfg(feature = "smoke")]
            let bar_item = bar_item.on_children_prepainted(cx.processor(
                |app, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                    app.blame.bounds = bounds.last().copied();
                },
            ));
            let bar_item = bar_item
                .h_full()
                .min_w_0()
                .max_w(px(270.))
                .px(px(4.))
                .gap(px(4.))
                .overflow_hidden()
                .child(icon(
                    self.product_icons.get("git-commit", icons::git_commit()),
                    14.,
                    self.status_palette(cx).status_text,
                ))
                .child(div().min_w_0().truncate().child(text.clone()));
            let press = run(move |app, w, cx| {
                if app.blame.generation == generation {
                    app.git_command("git.viewCommit", w, cx);
                }
            });
            let committed = self.blame.committed();
            let press = press.filter(|_| committed);
            let bar_item = items
                .add_at(200., "git-blame", bar_item, press, cx)
                .says(text.clone())
                .map(|s| match committed {
                    true => self.card_above(s, Self::blame_subject, cx),
                    false => s
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay()),
                });
            right.push((200., bar_item.into_any_element()));
        }
        if let Some((id, name)) = self.quiet_output() {
            let style = theme::status::prominent(cx, self.status_palette(cx));
            let glyph = icons::drawn('\u{eb9d}');
            let label = row()
                .h_full()
                .px(px(5.))
                .bg(rgb(style.background))
                .child(icon(
                    self.product_icons.get("output", glyph),
                    14.,
                    style.foreground,
                ));
            let tip = format!("Show {name} Output Channel");
            let id = id.clone();
            let press = run(move |app, w, cx| app.choose_output(Some(id.clone()), false, w, cx));
            // The last one before the bell.
            let lit = lit(&style, cx);
            let label = items
                .add_lit(f64::MIN, "quiet-output", label, press, Some(lit), cx)
                .says(tip.clone())
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay());
            right.push((f64::MIN, label.into_any_element()));
        }
        self.language_status_items(&mut right, items, cx);
        right.sort_by(|a, b| b.0.total_cmp(&a.0));
        bar.child(spacer())
            .children(right.into_iter().map(|(_, element)| element))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_order_is_stable_across_updates_and_disposals() {
        let mut items = Vec::new();
        let entry = |id: &str, p: f64, s: i64| {
            serde_json::from_value(json!({
            "id":id,"text":"label","secondary":s,"priority":p,"parts":[{"icon":"\u{ea60}","iconId":"add"},{"text":" Hi"}]
        })).unwrap()
        };
        for (id, p, s) in [
            ("z", 1., 0),
            ("a", 1., 0),
            ("b", 1., 20),
            ("c", 1.25, -3),
            ("z", 1., 0),
        ] {
            update(&mut items, entry(id, p, s));
        }
        let ids =
            |items: &[StatusItem]| items.iter().map(|i| i.entry.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&items), ["c", "b", "z", "a"]);
        assert_eq!(items[0].glyphs.len(), 1);
        update(
            &mut items,
            serde_json::from_value(json!({"id":"z","text":""})).unwrap(),
        );
        assert_eq!(ids(&items), ["c", "b", "a"]);
    }
}
