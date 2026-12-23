use super::*;
use host::{StatusEntry, StatusPart};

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
                StatusPart::Icon { icon: ch, icon_id } => {
                    if let Some(svg) = self
                        .product_icons
                        .lookup(icon_id)
                        .or_else(|| glyphs.get(ch).map(Vec::as_slice))
                    {
                        label = label.child(icon(svg, 14., foreground));
                    }
                }
            }
        }
        label
    }

    fn extension_status_item(&self, item: &StatusItem, cx: &mut Context<Self>) -> Stateful<Div> {
        let entry = &item.entry;
        let style = theme::status::style(
            cx,
            self.status_palette(cx),
            entry.color.as_ref(),
            entry.background.as_deref(),
        );
        let mut label = row()
            .id(SharedString::from(format!("status-{}", entry.id)))
            .h_full()
            .min_w_0()
            .max_w(px(300.))
            .overflow_hidden()
            .text_color(rgb(style.foreground))
            .when(entry.background.is_some(), |s| {
                s.px(px(5.)).bg(rgb(style.background))
            });
        if entry.parts.is_empty() {
            label = label.child(div().truncate().child(entry.text.clone()));
        }
        self.status_label(label, &entry.parts, &item.glyphs, style.foreground)
            .when_some(entry.tooltip.clone(), |s, text| {
                s.tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
            })
            .when(entry.command.is_some(), |s| {
                let id = entry.id.clone();
                let revision = entry.revision;
                s.cursor_pointer()
                    .hover(move |s| {
                        s.bg(rgb(style.hover))
                            .text_color(rgb(style.hover_foreground))
                    })
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.send(json!({"type":"statusClick","id":id,"revision":revision}));
                    }))
            })
    }

    pub(super) fn status_items(&self, mut bar: Div, cx: &mut Context<Self>) -> Div {
        let mut right = Vec::new();
        for item in &self.status {
            let label = self.extension_status_item(item, cx);
            if item.entry.left {
                bar = bar.child(label);
            } else {
                right.push((item.entry.priority, label.into_any_element()));
            }
        }
        if let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc) {
            let position = match &self.tabs[self.active] {
                Tab::Custom(editor) if editor.navigation.is_some() => editor
                    .navigation
                    .as_ref()
                    .and_then(|nav| nav.selection)
                    .map(|(_, at)| at),
                _ => Some(doc.selection.1),
            };
            let lang = picker::mode_name(doc.language());
            let tab = doc.indent;
            let indent = if tab.insert_spaces {
                format!("Spaces: {}", tab.step())
            } else {
                format!("Tab Size: {}", tab.tab_size)
            };
            let columns = self.tabs.get(self.active).and_then(Tab::editor);
            if columns.is_some_and(|editor| self.selects_columns(editor)) {
                right.push((
                    100.8,
                    div()
                        .id("column-selection-mode")
                        .child("Column Selection")
                        .cursor_pointer()
                        .tooltip(|w, cx| Tooltip::new("Disable Column Selection Mode").build(w, cx))
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.command(&Cmd(selecting::COLUMNS), w, cx);
                        }))
                        .into_any_element(),
                ));
            }
            // Editor indicators occupy the same priority range as in Code - OSS.
            if let Some(pos) = position {
                right.push((
                    100.5,
                    div()
                        .id("cursor")
                        .cursor_pointer()
                        .child(format!("Ln {}, Col {}", pos.line + 1, pos.character + 1))
                        .on_click(cx.listener(|this, _, w, cx| this.command(&Cmd("line"), w, cx)))
                        .into_any_element(),
                ));
            }
            if self.typing.overtype {
                right.push((
                    100.45,
                    div()
                        .id("editor-input-mode")
                        .child("OVR")
                        .cursor_pointer()
                        .tooltip(|w, cx| Tooltip::new("Enable Insert Mode").build(w, cx))
                        .on_click(
                            cx.listener(|app, _, w, cx| app.command(&Cmd(typing::OVERTYPE), w, cx)),
                        )
                        .into_any_element(),
                ));
            }
            right.push((
                100.4,
                div()
                    .id("editor-indentation")
                    .child(indent)
                    .cursor_pointer()
                    .tooltip(|w, cx| Tooltip::new("Select Indentation").build(w, cx))
                    .on_click(cx.listener(|app, _, w, cx| app.command(&Cmd("indentation"), w, cx)))
                    .into_any_element(),
            ));
            let encoding = div();
            #[cfg(feature = "smoke")]
            let encoding = encoding.on_children_prepainted(cx.processor(
                |app, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                    app.encoding_bounds = bounds.last().copied();
                },
            ));
            right.push((
                100.3,
                encoding
                    .id("editor-encoding")
                    .child(doc.format().label())
                    .cursor_pointer()
                    .tooltip(|w, cx| Tooltip::new("Change File Encoding").build(w, cx))
                    .on_click(
                        cx.listener(|app, _, w, cx| app.command(&Cmd(encoding::COMMAND), w, cx)),
                    )
                    .into_any_element(),
            ));
            right.push((
                100.1,
                row()
                    .id("language-mode")
                    .cursor_pointer()
                    .gap(px(4.))
                    .child(icon(
                        self.product_icons.get("json", icons::JSON),
                        14.,
                        self.status_palette(cx).status_text,
                    ))
                    .child(lang)
                    .on_click(cx.listener(|this, _, w, cx| this.choose_mode(w, cx)))
                    .into_any_element(),
            ));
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
            right.push((
                100.2,
                indicator
                    .id("editor-eol")
                    .child(if crlf { "CRLF" } else { "LF" })
                    .cursor_pointer()
                    .tooltip(|w, cx| Tooltip::new("Select End of Line Sequence").build(w, cx))
                    .on_click(cx.listener(|app, _, w, cx| app.command(&Cmd(eol::COMMAND), w, cx)))
                    .into_any_element(),
            ));
        }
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
                .id("git-blame")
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
                .child(div().min_w_0().truncate().child(text.clone()))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .when(self.blame.committed(), |item| {
                    item.cursor_pointer()
                        .hover(|s| s.bg(gpui::rgba(0x80808030)))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            if app.blame.generation == generation {
                                app.git_command("git.viewCommit", w, cx);
                            }
                        }))
                });
            right.push((200., bar_item.into_any_element()));
        }
        self.language_status_items(&mut right, cx);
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
