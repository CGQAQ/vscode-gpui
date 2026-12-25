//! The section with all scripts that the running programs have loaded.
use super::*;
use crate::workbench::debug::scripts::{COLLAPSE, Kind, MOST, SECTION, ScriptRow};
use crate::workbench::list_commands::ROW;
use gpui::ClickEvent;

impl Workbench {
    /// Whether a running program can tell what it has loaded.
    fn has_scripts(&self) -> bool {
        self.debug.sessions.iter().any(|session| {
            session.loaded_sources && matches!(session.status, Status::Paused | Status::Running)
        })
    }

    pub(super) fn script_section(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.has_scripts() {
            return None;
        }
        let is_closed = self.debug.collapsed[SECTION];
        let bar = self.toolbar(toolbars::VIEW, cx);
        let header = section(SECTION, "LOADED SCRIPTS", is_closed, self.debug_side(), cx)
            .child(spacer())
            .pr(px(5.))
            .child(self.tool_row("scripts", "Loaded Scripts", cx, |cx| {
                let title = "Open Loaded Script…";
                row()
                    .children(self.header_button(
                        &bar,
                        "debug.loadedSources",
                        title,
                        icons::SEARCH,
                        cx,
                    ))
                    .children(self.header_button(
                        &bar,
                        COLLAPSE,
                        "Collapse All",
                        icons::COLLAPSE,
                        cx,
                    ))
                    .children(self.hidden_button(&bar, "scripts-hidden", cx))
            }));
        let body = col().w_full().flex_shrink_0().child(header);
        if is_closed {
            return Some(body);
        }
        let colors = theme::palette(cx);
        let rows = self.debug.scripts.rows();
        let more = rows.len().saturating_sub(MOST);
        let note = |text: String| {
            div()
                .px(px(18.))
                .py(px(2.))
                .text_color(rgb(colors.dim))
                .child(text)
        };
        let list: Vec<_> = rows
            .iter()
            .take(MOST)
            .enumerate()
            .map(|(index, row)| self.script_row(index, row, cx))
            .collect();
        let depths = rows.iter().take(MOST).map(|row| row.depth).collect();
        let at = &self.debug.scripts.list.chosen;
        let at = (rows.iter()).position(|row| Some(&row.key) == at.as_ref());
        let lines = self.tree_guides(11., depths, at);
        Some(
            body.child(
                col()
                    .id("loaded-scripts")
                    .rows("Loaded Scripts", rows.len())
                    .group(tree_lines::GROUP)
                    .relative()
                    .w_full()
                    .flex_shrink_0()
                    .key_context("LoadedScripts")
                    .on_key_down(cx.listener(|app, event, w, cx| app.script_key(event, w, cx)))
                    .when_some(self.debug.scripts.list.focus.as_ref(), |s, focus| {
                        s.track_focus(focus)
                    })
                    .when(rows.is_empty(), |s| {
                        s.child(note(match self.debug.scripts.sessions.is_empty() {
                            true => "Loading…".into(),
                            false => "No scripts are loaded.".into(),
                        }))
                    })
                    .children(list)
                    .children(
                        lines
                            .map(|lines| lines.draw(0..MOST, px(ROW), cx))
                            .into_iter()
                            .flatten(),
                    )
                    .when(more > 0, |s| {
                        s.child(note(format!("{more} more. Search finds all of them.")))
                    }),
            ),
        )
    }

    fn script_row(&self, index: usize, line: &ScriptRow, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let is_chosen = self.debug.scripts.list.chosen.as_ref() == Some(&line.key);
        let key = line.key.clone();
        let image = match line.kind {
            Kind::Session => Some(icon(ICON, 15., colors.dim).into_any_element()),
            Kind::Folder => {
                let icons = &self.file_icons;
                let image = icons.folder(Path::new(&line.label), false, line.is_open, cx);
                image.map(IntoElement::into_any_element)
            }
            Kind::File => {
                let path = Path::new(&line.label);
                let image = self.file_icons.file(path, document::language(path), cx);
                Some(image.into_any_element())
            }
        };
        let arrow = match line.is_open {
            true => icons::CHEVRON_DOWN,
            false => icons::CHEVRON_RIGHT,
        };
        list_row(index, is_chosen, colors)
            .says(line.label.clone())
            .branch(
                line.depth,
                (line.kind != Kind::File).then_some(line.is_open),
            )
            .follows(is_chosen, self)
            .relative()
            .flex_shrink_0()
            .pl(px(12. + self.indent_of(line.depth)))
            .gap(px(4.))
            .when(is_chosen, |s| {
                s.child(in_view(&self.debug.scripts.list, &self.debug.scroll))
            })
            .child(
                div()
                    .size(px(14.))
                    .flex_shrink_0()
                    .when(line.kind != Kind::File, |s| {
                        s.child(icon(arrow, 14., colors.sidebar_text))
                    }),
            )
            .children(image)
            .child(div().min_w_0().truncate().child(line.label.clone()))
            .when_some(line.script, |s, (_, script)| {
                let place = script.path.clone();
                s.tooltip(move |w, cx| Tooltip::new(place.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            })
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                app.use_script(&key, event.click_count() < 2, w, cx);
            }))
    }
}
