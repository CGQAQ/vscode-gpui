//! The rows for branches, stashes, tags and worktrees in the list of
//! repositories.
use super::*;
use crate::workbench::locale::NativeMenu;
use crate::workbench::source_control::{
    artifacts::{Group, Item, Line, Part, What},
    ref_rows::Look,
    repositories::{Id, Repo},
};

/// Titles and commands in the menu of a row. Lines are between the groups.
type Entries = &'static [&'static [(&'static str, &'static str)]];

const BRANCH: Entries = &[
    &[
        ("Checkout", "git.repositories.checkout"),
        ("Checkout (Detached)", "git.repositories.checkoutDetached"),
    ],
    &[
        ("Merge", "git.repositories.merge"),
        ("Rebase", "git.repositories.rebase"),
    ],
    &[
        ("Create from...", "git.repositories.createFrom"),
        ("Delete", "git.repositories.deleteBranch"),
    ],
    &[("Compare with...", "git.repositories.compareRef")],
    &[
        ("Copy Branch Name", "git.repositories.copyBranchName"),
        ("Copy Commit Hash", "git.repositories.copyCommitHash"),
    ],
];

const TAG: Entries = &[
    &[
        ("Checkout", "git.repositories.checkout"),
        ("Checkout (Detached)", "git.repositories.checkoutDetached"),
    ],
    &[("Delete", "git.repositories.deleteTag")],
    &[("Compare with...", "git.repositories.compareRef")],
    &[
        ("Copy Commit Hash", "git.repositories.copyCommitHash"),
        ("Copy Tag Name", "git.repositories.copyTagName"),
    ],
];

const STASH: Entries = &[
    &[("View Stash", "git.repositories.stashView")],
    &[
        ("Apply Stash", "git.repositories.stashApply"),
        ("Pop Stash", "git.repositories.stashPop"),
    ],
    &[("Drop Stash", "git.repositories.stashDrop")],
    &[
        ("Copy Branch Name", "git.repositories.stashCopyBranchName"),
        ("Copy Stash Name", "git.repositories.copyStashName"),
    ],
];

const TREE: Entries = &[
    &[
        ("Open", "git.repositories.openWorktree"),
        (
            "Open in New Window",
            "git.repositories.openWorktreeInNewWindow",
        ),
    ],
    &[("Delete", "git.repositories.deleteWorktree")],
    &[
        (
            "Copy Branch Name",
            "git.repositories.worktreeCopyBranchName",
        ),
        (
            "Copy Commit Hash",
            "git.repositories.worktreeCopyCommitHash",
        ),
        ("Copy Worktree Path", "git.repositories.worktreeCopyPath"),
    ],
];

fn entries(group: Group) -> Entries {
    match group {
        Group::Branches => BRANCH,
        Group::Stashes => STASH,
        Group::Tags => TAG,
        Group::Worktrees => TREE,
    }
}

/// The button at the end of a row: its title, its command and its picture.
type Button = (&'static str, &'static str, (&'static str, char));

fn button(part: &Part) -> Option<Button> {
    const PLUS: (&str, char) = ("plus", '\u{ea60}');
    const OPENED: (&str, char) = ("folder-opened", '\u{eaf7}');
    Some(match part {
        Part::Group(Group::Branches) => ("Create Branch...", "git.repositories.createBranch", PLUS),
        Part::Group(Group::Tags) => ("Create Tag...", "git.repositories.createTag", PLUS),
        Part::Group(Group::Stashes) => ("Stash", "", PLUS),
        Part::Group(Group::Worktrees) => (
            "Create Worktree...",
            "git.repositories.createWorktree",
            PLUS,
        ),
        Part::Folder(..) => return None,
        Part::Item(Group::Branches | Group::Tags, _) => (
            "Checkout",
            "git.repositories.checkout",
            ("target", '\u{ebf8}'),
        ),
        Part::Item(Group::Stashes, _) => (
            "Apply Stash",
            "git.repositories.stashApply",
            ("git-stash-apply", '\u{ec27}'),
        ),
        Part::Item(Group::Worktrees, _) => (
            "Open in New Window",
            "git.repositories.openWorktreeInNewWindow",
            OPENED,
        ),
    })
}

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
        let enabled = !self.git_is_busy(cx) && !checked_out;
        let spot = repo.root.as_deref().and_then(|root| match &part {
            Part::Group(group) => Some(self.artifacts_spot(root, *group)),
            Part::Folder(..) => None,
            Part::Item(..) => {
                let item = (line.item?, item?);
                Some(self.artifact_spot(root, group, item, checked_out, look))
            }
        });
        let own_bar = match &part {
            Part::Group(_) => toolbars::rows::ARTIFACTS,
            _ => toolbars::rows::ARTIFACT,
        };
        let own_bar = self.row_bar(own_bar, cx);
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
        let key = (repo.id, &part);
        let bar = self.row_buttons("artifact", at.then_some(&self.repositories.focus), &key);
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
            .when_some(button(&part), |s, (title, command, glyph)| {
                let part = part.clone();
                let button = tool_button(("artifact-button", ix), title, cx)
                    .size(px(18.))
                    .child(icon(picture(glyph), 15., colors.sidebar_text))
                    .when(!enabled, |s| s.opacity(0.5))
                    .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                        cx.stop_propagation();
                        app.choose_artifact(id, part.clone(), w, cx);
                        if command.is_empty() {
                            app.stash_menu(cx).show(event.position(), w, cx);
                        } else {
                            app.artifact_command(command, w, cx);
                        }
                    }));
                let name = if command.is_empty() { title } else { command };
                let run = Box::new(Cmd(command)) as Box<dyn gpui::Action>;
                let run = enabled.then_some(run);
                let button = self.on_row(&own_bar, "button", (name, title), run, button, cx);
                if command.is_empty() {
                    own_bar.opens(self.stash_menu(cx));
                }
                s.children(button.map(hidden))
            })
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
                    let added = |spot| !app.spot_entries(spot).is_empty();
                    match menu_part {
                        Part::Item(..) => {}
                        Part::Group(_) if spot.as_ref().is_some_and(added) => {}
                        _ => return,
                    }
                    app.repositories.at = Some(Id::Git(id));
                    app.repositories.part = Some(menu_part.clone());
                    let menu = match menu_part {
                        Part::Item(group, _) => app.artifact_menu(group, cx),
                        _ => NativeMenu::new(),
                    };
                    match spot.clone() {
                        Some(spot) => {
                            app.ask_and_show(&menu_name, menu, spot, event.position, w, cx);
                        }
                        None => menu_key::show(&menu_name, menu, event.position, w, cx),
                    }
                }),
            );
        Some(row)
    }

    fn artifact_menu(&self, group: Group, cx: &gpui::App) -> NativeMenu {
        let busy = self.git_is_busy(cx);
        let item = self.artifact();
        let checked_out = item.is_some_and(|(repo, item)| self.is_checked_out(repo, item));
        let mut menu = NativeMenu::new();
        for (ix, entries) in entries(group).iter().enumerate() {
            if ix > 0 {
                menu = menu.separator();
            }
            for (title, id) in *entries {
                let needs_other = matches!(
                    *id,
                    "git.repositories.checkout"
                        | "git.repositories.deleteBranch"
                        | "git.repositories.deleteTag"
                );
                let off = !title.starts_with("Copy") && (busy || needs_other && checked_out);
                menu = menu.menu_with_disabled(*title, off, Box::new(Cmd(id)));
            }
        }
        menu
    }

    fn stash_menu(&self, cx: &gpui::App) -> NativeMenu {
        let busy = self.git_is_busy(cx);
        NativeMenu::new()
            .menu_with_disabled("Stash", busy, Box::new(Cmd("git.stash")))
            .separator()
            .menu_with_disabled("Stash Staged", busy, Box::new(Cmd("git.stashStaged")))
            .menu_with_disabled(
                "Stash (Include Untracked)",
                busy,
                Box::new(Cmd("git.stashIncludeUntracked")),
            )
    }
}

fn tip(item: &Item) -> String {
    match &item.what {
        What::Tree(tree) => tree.path.display().to_string(),
        _ => item.name.clone(),
    }
}
