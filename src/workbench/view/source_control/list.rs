//! The rows of changes: groups, folders and files of Git or a provider.
use super::*;
use crate::workbench::list_commands::List;
use crate::workbench::source_control::changes::{Key, Row};
use menus::{ScmTarget, rows::RowMenu};
use toolbars::rows;

/// Space before a file in a list.
const START: f32 = 21.;

impl Workbench {
    /// Whether the buttons of a row show without the mouse.
    pub(super) fn shows_actions(&self, key: Option<&Key>) -> bool {
        self.settings.get("scm.alwaysShowActions", "") == true
            || (key.is_some()
                && key == self.changes.selected.as_ref()
                && self.changes.together.holds(self.shown_repository()))
    }

    pub(super) fn change_list(&self, cx: &mut Context<Self>) -> Div {
        let rows = uniform_list(
            "changes",
            self.changes.rows.len(),
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                let start = range.start;
                let line = |ix| app.change_line(ix, ix == start, cx);
                range.filter_map(line).collect()
            }),
        )
        .size_full()
        .track_scroll(&self.changes.scroll);
        let rows = div()
            .id("change-list")
            .rows("Changes", self.changes.rows.len())
            .flex_1()
            .min_h_0()
            .key_context("ScmChanges")
            .track_focus(&self.changes.focus)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, event: &gpui::MouseDownEvent, w, cx| {
                    app.view_and_sort(w, cx).show(event.position, w, cx);
                }),
            )
            .child(self.dress(List::Changes, rows, cx));
        let field = self.search_field(List::Changes, cx);
        col().flex_1().min_h_0().children(field).child(rows)
    }

    /// A row of the repository that commands are about.
    pub(super) fn plain_change_line(
        &self,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let found = self.changes.rows.get(ix)?;
        let (key, group) = (found.key.clone(), found.key.group());
        let mut target = self.scm.active.map(|handle| ScmTarget {
            handle,
            group: Some(group),
            resource: None,
            menu: usize::MAX,
        });
        let provided = self.scm.active.and_then(|id| self.scm.entries.get(&id));
        let provided = provided.and_then(|entry| {
            let mut groups = entry.model.groups.iter();
            groups.find(|other| other.handle == group)
        });
        let selected = self.changes.is_selected(found);
        let name = (found.repo, &key);
        let bar = self.row_buttons("change", selected.then_some(&self.changes.focus), &name);
        let line = list_row(ix, selected, theme::palette(cx))
            .branch(found.depth, found.open)
            .follows(selected, self)
            .text_size(px(13.));
        let line = match &key {
            Key::Repository | Key::Message(_) => return None,
            Key::Group(_) => {
                if let (Some(target), Some(group)) = (&mut target, provided) {
                    target.menu = group.menu;
                }
                self.group_line((line, ix), found, target, cx)
            }
            Key::Folder(_, path) => {
                let line = self.folder_line((line, ix), path, found, cx);
                let line = if self.scm.active.is_none() {
                    let shown = self.shows_actions(Some(&key));
                    let line = line.group("change").child(spacer());
                    self.change_tools(line, (ix, &key), None, shown, cx)
                } else if let (Some(target), Some(menu)) =
                    (&mut target, provided.and_then(|group| group.folders))
                {
                    target.menu = menu;
                    let shown = self.shows_actions(Some(&key));
                    self.scm_actions_in(line.child(spacer()), *target, Some(path), shown, cx)
                } else {
                    line.child(spacer())
                };
                self.mark_file(line, path, (In::Changes, false), cx)
            }
            Key::File(..) => match (target.as_mut(), provided) {
                (Some(target), Some(group)) => {
                    let resource = group.resources.get(found.item)?;
                    target.resource = Some(resource.handle);
                    target.menu = resource.menu;
                    let line = (self.indented(line, found), ix);
                    self.resource_line(line, resource, *target, &key, cx)
                }
                _ => {
                    let change = self.git.changes.get(found.item)?;
                    self.change_row(ix, self.indented(line, found), change, &key, cx)
                }
            },
        };
        let line = self.drag_change(bar.close(line, cx), &key, cx);
        Some(
            line.on_click(cx.listener(move |app, event, w, cx| {
                if app.takes_pinned(List::Changes, ix, event, w, cx) {
                    return;
                }
                match app.click_takes_all(event, cx) {
                    true => app.turn_change_rows(ix, w, cx),
                    false => app.open_change_row(ix, true, w, cx),
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                self.here(cx, move |app, _: &gpui::MouseDownEvent, w, cx| {
                    app.view_change_in_group(ix, w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                self.here(cx, move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.changes.mark(ix);
                    app.change_menu(&key, target, event.position, w, cx);
                    cx.notify();
                }),
            ),
        )
    }

    fn change_menu(
        &self,
        key: &Key,
        target: Option<ScmTarget>,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = match target {
            Some(target) => {
                let menu = match key {
                    Key::Folder(_, path) => {
                        self.add_scm_menu(NativeMenu::new(), target, Some(path))
                    }
                    _ => self.scm_menu(target),
                };
                let own = matches!(key, Key::Group(_)).then(|| RowMenu::new(rows::GROUP));
                let own = own.map(|own| self.menu_of(own, None, w, cx));
                menu.then(own.unwrap_or_default())
            }
            None => {
                let menu = self.change_row_menu(key, cx);
                self.menu_of(menu, self.git_spot(key).as_ref(), w, cx)
            }
        };
        if !menu.is_empty() {
            menu_key::show(&format!("{key:?}"), menu, position, w, cx);
        }
    }

    /// Files in a tree stand below the names of their folders.
    fn indented(&self, line: Stateful<Div>, row: &Row) -> Stateful<Div> {
        let depth = match self.changes.is_tree() {
            true => row.depth,
            false => self.changes.together.depth(),
        };
        line.pl(px(START + self.indent_of(depth)))
    }

    pub(in crate::workbench) fn chevron(&self, open: Option<bool>, cx: &gpui::App) -> gpui::Svg {
        let glyph = if open == Some(false) {
            (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT)
        } else {
            self.product_icons.get("chevron-down", icons::CHEVRON_DOWN)
        };
        icon(glyph, 16., theme::palette(cx).sidebar_text)
    }

    fn group_line(
        &self,
        (line, ix): (Stateful<Div>, usize),
        row: &Row,
        target: Option<ScmTarget>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (title, count) = self.change_group(row.key.group());
        let shown = self.shows_actions(Some(&row.key));
        line.says(roles::words([&*title, &roles::counted(count, "change")]))
            .pl(px(4. + self.indent_of(row.depth)))
            .child(self.fold_mark((List::Changes, ix), self.chevron(row.open, cx), cx))
            .child(label(cards::heading(&title)))
            .child(spacer())
            .map(|s| match target {
                Some(target) => self.scm_row_actions(s, target, shown, cx),
                None => self.change_tools(s.group("change"), (ix, &row.key), None, shown, cx),
            })
            .child(count_badge(count as u64, theme::palette(cx)))
    }

    fn folder_line(
        &self,
        (line, ix): (Stateful<Div>, usize),
        path: &Path,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = row.open == Some(true);
        let tip = self.path_tip(path);
        let line = line
            .says(row.names.clone())
            .pl(px(4. + self.indent_of(row.depth)))
            .child(self.fold_mark((List::Changes, ix), self.chevron(row.open, cx), cx))
            .children(self.file_icons.folder(path, false, open, cx))
            .child(div().min_w_0().truncate().child(self.found_text(
                List::Changes,
                &row.names,
                cx,
            )));
        self.tip(line, (List::Changes, ix), tip, cx)
    }

    fn resource_line(
        &self,
        (line, ix): (Stateful<Div>, usize),
        resource: &host::scm::Resource,
        target: ScmTarget,
        key: &Key,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = &resource.path;
        let tip = resource.tooltip.clone();
        let colors = theme::palette(cx);
        let is_light = cx.global::<theme::Active>().is_light();
        let look = (resource.icons.as_ref()).and_then(|[light, dark]| match is_light {
            true => light.as_ref(),
            false => dark.as_ref(),
        });
        let look = look.and_then(|look| {
            self.item_picture(look, false, colors.sidebar_text, colors.sidebar, cx)
        });
        let tree = self.changes.is_tree();
        let line = line.says(roles::words([&*resource.name, &resource.folder, &tip]));
        let folder = if tree { "" } else { &resource.folder };
        let [title, folder] = self.found_path(List::Changes, &resource.name, folder, cx);
        self.tip(line, (List::Changes, ix), tip, cx)
            .when(resource.faded, |s| s.opacity(0.65))
            .child(self.file_icons.file(path, document::language(path), cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(resource.strike, |s| s.line_through())
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .when(!tree, |s| s.child(folder)),
            )
            .map(|s| self.scm_row_actions(s, target, self.shows_actions(Some(key)), cx))
            .map(|s| match look {
                Some(look) => s.child(look),
                None => self.mark_file(s, path, (In::Provided, false), cx),
            })
    }
}
