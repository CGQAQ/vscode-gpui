//! The rows that several repositories in one list add to their changes: the
//! name of each one, and its field for a message with its button.
use super::*;
use crate::workbench::list_commands::List;
use crate::workbench::source_control::changes::{Key, together};
use crate::workbench::source_control::repositories::{Id, Repo};
use together::ROW;

impl Workbench {
    /// Closes the rows of all repositories, or opens them again.
    pub(in crate::workbench::view) fn fold_button(
        &self,
        bar: &Bar,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (any, all) = self.changes.together.folds();
        let (id, title, name, glyph) = if all {
            let title = "Expand All Repositories";
            (
                together::EXPAND_ALL,
                title,
                "expand-all",
                icons::expand_all(),
            )
        } else {
            let title = "Collapse All Repositories";
            (
                together::COLLAPSE_ALL,
                title,
                "collapse-all",
                icons::COLLAPSE,
            )
        };
        let color = theme::palette(cx).icon;
        if !any {
            return None;
        }
        let button = tool_button(id, title, cx)
            .child(icon(self.product_icons.get(name, glyph), 16., color))
            .on_click(cx.listener(move |app, _, w, cx| app.changes_command(id, w, cx)));
        self.on_bar(bar, id, title, button, cx)
    }

    /// A row of the list, whatever repository it belongs to. The first row on
    /// screen draws a field that begins above it.
    pub(in crate::workbench) fn change_line(
        &mut self,
        ix: usize,
        first: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let row = self.changes.rows.get(ix)?;
        let Some(id) = row.repo else {
            return self.plain_change_line(ix, cx);
        };
        match row.key {
            Key::Repository => {
                let all = self.all_repositories();
                let repo = all.into_iter().find(|repo| repo.id == id)?;
                Some(self.repository_title(ix, repo, cx))
            }
            Key::Message(slot) => Some(self.message_slot((ix, slot), id, first, cx)),
            _ => self.with_repository(id, |app| app.plain_change_line(ix, cx)),
        }
    }

    fn repository_title(&self, ix: usize, repo: Repo, cx: &mut Context<Self>) -> Stateful<Div> {
        let found = &self.changes.rows[ix];
        let selected = self.changes.is_selected(found);
        let count = roles::counted(repo.count as usize, "change");
        let (name, glyph) = repo.kind.glyph();
        let glyph = self.product_icons.get(name, icons::drawn(glyph));
        let provider = self.title_of(repo.id);
        let name = (found.repo, &found.key);
        let bar = self.row_buttons("change", selected.then_some(&self.changes.focus), &name);
        let line = list_row(ix, selected, theme::palette(cx))
            .says(roles::words([&*repo.name, &repo.note, &count]))
            .branch(found.depth, found.open)
            .follows(selected, self)
            .text_size(px(13.))
            .pl(px(4.))
            .child(self.fold_mark((List::Changes, ix), self.chevron(found.open, cx), cx));
        let line = self.tip(line, (List::Changes, ix), repo.title(), cx);
        let line = self.repository_content(line, (ix, glyph), &repo, provider, cx);
        bar.close(line, cx)
            .on_click(cx.listener(move |app, event, w, cx| {
                if !app.takes_pinned(List::Changes, ix, event, w, cx) {
                    app.open_change_row(ix, true, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    app.changes.mark(ix);
                    app.open_repository_menu(&repo, event, w, cx);
                }),
            )
    }

    /// A part of the space for a field and its button.
    fn message_slot(
        &mut self,
        (ix, slot): (usize, usize),
        id: Id,
        first: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let line = div().id(("message-slot", ix)).w_full().h(px(ROW));
        if slot > 0 && !first {
            return line;
        }
        let height = self.measured(id);
        let controls = self.with_repository(id, |app| app.repository_controls(cx));
        let owner = cx.weak_entity();
        let measure = gpui::canvas(
            move |bounds, w, _| {
                let now = f32::from(bounds.size.height);
                if (height.replace(now) - now).abs() > 0.5 {
                    w.on_next_frame(move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| (),
        );
        let name = match id {
            Id::Git(id) => ("git-message", id),
            Id::Provider(id) => ("scm-message", id),
        };
        line.relative().child(
            col()
                .id(name)
                .absolute()
                .top(px(-ROW * slot as f32))
                .left_0()
                .w_full()
                .pt(px(2.))
                .child(measure.absolute().size_full())
                .children(controls),
        )
    }

    /// What is above the changes of a repository.
    fn repository_controls(&self, cx: &mut Context<Self>) -> Option<Div> {
        if let Some(handle) = self.scm.active {
            return self.provider_controls(handle, cx);
        }
        if let Some(error) = &self.git.error {
            let text = gpui::text!(error.clone());
            return Some(div().px(px(15.)).py(px(4.)).text_size(px(12.)).child(text));
        }
        if self.git.branch.is_empty() {
            return None;
        }
        self.commit_controls(cx)
    }
}
