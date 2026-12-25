//! The rows for branches, stashes, tags and worktrees in the list of
//! repositories.
use super::*;
use crate::workbench::source_control::{
    artifacts::{Group, Item, Line, Part, What},
    ref_rows::Look,
    repositories::{Id, Repo},
};
use menus::{
    items::Fact,
    rows::{RowMenu, opener, tools},
};

const STASH: &str = "git.repositories.stash";

fn glyph(group: Group) -> (&'static str, char) {
    match group {
        Group::Branches => ("git-branch", '\u{ec6f}'),
        Group::Stashes => ("git-stash", '\u{ec26}'),
        Group::Tags => ("tag", '\u{ea66}'),
        Group::Worktrees => ("worktree", '\u{ec7e}'),
    }
}

impl Workbench {
    pub(super) fn artifact_row(
        &self,
        ix: usize,
        line: &Line,
        repo: &Repo,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let part = line.part.clone()?;
        let Id::Git(id) = repo.id else { return None };
        let (group, items) = match &part {
            Part::Group(group) | Part::Folder(group, _) | Part::Item(group, _) => {
                (*group, self.repositories.artifacts.items(id, *group))
            }
        };
        let item = line.item.and_then(|ix| items?.get(ix));
        let above = line.item.and_then(|ix| items?.get(ix.checked_sub(1)?));
        let checked_out = item.is_some_and(|item| self.is_checked_out(id, item));
        let glyph = match (&part, item.map(|item| &item.what)) {
            (Part::Folder(..), _) => ("folder", '\u{ea83}'),
            _ if checked_out => ("target", '\u{ebf8}'),
            (_, Some(What::Tree(tree))) if tree.main => ("repo", '\u{ea62}'),
            _ => glyph(group),
        };
        let picture = |(name, ch)| self.product_icons.get(name, icons::drawn(ch));
        let about = item.map(|item| item.about(look)).unwrap_or_default();
        let age = item.and_then(|item| item.age(above, look.now));
        let at = self.repositories.at == Some(repo.id) && self.repositories.part == line.part;
        let shown = at && self.repositories.focused;
        let spot = repo.root.as_deref().and_then(|root| match &part {
            Part::Group(group) => Some(self.artifacts_spot(root, *group)),
            Part::Folder(..) => None,
            Part::Item(..) => {
                let item = (line.item?, item?);
                Some(self.artifact_spot(root, group, item, checked_out, look))
            }
        });
        let key = (repo.id, &part);
        let bar = self.row_buttons("artifact", at.then_some(&self.repositories.focus), &key);
        let own_menu = match &part {
            Part::Group(_) => toolbars::rows::ARTIFACTS,
            _ => toolbars::rows::ARTIFACT,
        };
        let own_bar = self.row_bar(own_menu, cx);
        let tools = match &part {
            Part::Folder(..) => vec![],
            _ => {
                let facts = self.artifact_facts(id, group, checked_out, cx);
                self.artifact_tools(&own_bar, (own_menu, facts), (ix, id, &part), cx)
            }
        };
        let hidden = move |s: Stateful<Div>| {
            s.when(!shown, |s| {
                s.invisible().group_hover("artifact", |s| s.visible())
            })
        };
        let twistie = match line.open {
            None => div().w(px(16.)).flex_shrink_0().into_any_element(),
            Some(_) => {
                let part = part.clone();
                div()
                    .id(("artifact-twistie", ix))
                    .flex_shrink_0()
                    .child(self.chevron(line.open, cx))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.turn_artifact(id, Some(part.clone()), cx);
                    }))
                    .into_any_element()
            }
        };
        let name = line.name.clone();
        let tip = item.map(tip);
        let (own, menu_part) = (part.clone(), part.clone());
        let menu_name = name.clone();
        let spoken = roles::words([&*name, &about]);
        let row = list_row(ix, at, colors)
            .says(spoken)
            .branch(line.depth, line.open)
            .follows(shown, self)
            .group("artifact")
            .pl(px(4. + self.indent_of(line.depth)))
            .text_size(px(13.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(shown, |s| s.border_color(rgb(colors.accent)))
            .child(twistie)
            .child(icon(picture(glyph), 14., colors.sidebar_text))
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(relative(0.7))
                    .truncate()
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .child(about),
            )
            .when_some(tip, |s, tip| {
                s.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            })
            .when_some(age, |s, (text, same)| {
                let text = div()
                    .id(("artifact-age", ix))
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .child(text);
                s.child(if same { hidden(text) } else { text })
            })
            .children(tools.into_iter().map(hidden))
            .when_some(spot.as_ref(), |s, spot| {
                s.children(self.spot_buttons_on(Some(&own_bar), spot, ("artifact", shown), cx))
            })
            .children(self.hidden_in_row(
                &own_bar,
                ("artifact", shown),
                {
                    let part = part.clone();
                    move |app, w, cx| app.choose_artifact(id, part.clone(), w, cx)
                },
                cx,
            ));
        let row = bar
            .close(row, cx)
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                app.choose_artifact(id, own.clone(), w, cx);
                match &own {
                    Part::Item(Group::Stashes, _) if event.click_count() == 1 => {
                        app.artifact_command("git.repositories.stashView", w, cx);
                    }
                    Part::Group(_) | Part::Folder(..) if event.click_count() == 2 => {
                        app.turn_artifact(id, Some(own.clone()), cx);
                    }
                    _ => {}
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    // The folders of names have no menu.
                    let Some(spot) = spot.clone() else {
                        return;
                    };
                    app.repositories.at = Some(Id::Git(id));
                    app.repositories.part = Some(menu_part.clone());
                    let facts = app.artifact_facts(id, group, checked_out, cx);
                    let menu = RowMenu::new(own_menu).with(facts);
                    app.ask_and_show(&menu_name, menu, spot, event.position, w, cx);
                }),
            );
        Some(row)
    }

    fn artifact_tools(
        &self,
        bar: &toolbars::Bar,
        (menu, facts): (&'static str, Vec<Fact>),
        (ix, id, part): (usize, usize, &Part),
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let all = self.plain_facts().with(facts.iter().cloned());
        let tools = tools(menu, &all).into_iter();
        let mut tools: Vec<_> = tools
            .map(|tool| (tool.id, tool.title, tool.enabled))
            .collect();
        tools.extend(opener(menu, &all).map(|(name, title)| (name, title, true)));
        let color = theme::palette(cx).sidebar_text;
        let buttons = tools.into_iter().filter_map(|(command, title, enabled)| {
            let (name, glyph) = git_menus::glyph(command);
            let glyph = self.product_icons.get(name, glyph);
            let (part, facts) = (part.clone(), facts.clone());
            let stash = move |app: &Self| {
                let menu = RowMenu::new(STASH).with(facts.iter().cloned());
                app.plain_menu(menu)
            };
            let own = (command == STASH).then(|| stash(self));
            let button = tool_button((command, ix), title, cx)
                .size(px(18.))
                .child(icon(glyph, 15., color))
                .when(!enabled, |s| s.opacity(0.5))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.choose_artifact(id, part.clone(), w, cx);
                    if command == STASH {
                        app.open_menu(STASH, stash(app), w, cx);
                    } else if enabled {
                        app.artifact_command(command, w, cx);
                    }
                }));
            // A button with a menu has no command.
            let name = if own.is_some() { title } else { command };
            let run = enabled.then(|| Box::new(Cmd(command)) as Box<dyn gpui::Action>);
            let button = self.on_row(bar, "button", (name, title), run, button, cx);
            if let Some(menu) = own {
                bar.opens(menu);
            }
            button
        });
        buttons.collect()
    }
}

fn tip(item: &Item) -> String {
    match &item.what {
        What::Tree(tree) => crate::remote::label(&tree.path),
        _ => item.name.clone(),
    }
}
