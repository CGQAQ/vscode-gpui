//! The message for a commit with its button, and the buttons and menus that
//! stage, unstage and discard.
use super::*;
use crate::workbench::source_control::{
    commits::{self, After},
    elsewhere, files, groups,
    protection::Guard,
    several,
    staging::{self, Act},
    syncing::Next,
};

use toolbars::{Bar, rows};

const DISCARD: char = '\u{eae2}';
const CLOUD_UPLOAD: char = '\u{eac3}';
const LOCK: char = '\u{ea75}';
const SYNC: char = '\u{ea77}';

fn glyph(act: Act) -> &'static [u8] {
    match act {
        Act::Stage => icons::ADD,
        Act::Unstage => icons::DASH,
        Act::Discard => icons::drawn(DISCARD),
    }
}

/// A part of the button below the message.
fn part(id: &'static str, spoken: &str, enabled: bool, cx: &gpui::App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    row()
        .id(id)
        .named(Role::Button, spoken.to_owned())
        .h(px(26.))
        .justify_center()
        .filled(colors)
        .when(!enabled, |s| s.opacity(0.5))
        .when(enabled, |s| {
            s.cursor_pointer().hover(|s| s.bg(rgb(colors.button_hover)))
        })
}

impl Workbench {
    pub(super) fn commit_controls(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (field, button) = (self.shows_message(), self.shows_commit_button());
        if !field && !button {
            return None;
        }
        let running = self.git_commit.running;
        Some(
            col()
                .flex_shrink_0()
                .px(px(12.))
                .pb(px(8.))
                .gap(px(6.))
                .when(field, |s| {
                    s.child(self.message_box(&self.git_commit.input, None, running, cx))
                        .children(self.message_check(cx))
                })
                .children(button.then(|| self.step_button(cx)).flatten()),
        )
    }

    /// What is wrong with the message, with links that put it right.
    fn message_check(&self, cx: &mut Context<Self>) -> Option<Div> {
        let note = self.message_note(cx)?;
        let colors = theme::palette(cx);
        let links = note.fixes.into_iter().map(|fix| {
            div()
                .id(fix.title())
                .text_color(rgb(colors.accent))
                .cursor_pointer()
                .link(fix.title(), cx)
                .child(fix.title())
                .on_click(self.here(cx, move |app, _: &ClickEvent, w, cx| {
                    app.fix_message(fix, w, cx);
                }))
                .map(|s| self.message_part(s, cx))
        });
        Some(
            row()
                .items_start()
                .gap(px(6.))
                .text_size(px(12.))
                .child(severity("warn", cx))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(gpui::text!(note.text))
                        .child(row().flex_wrap().gap_x(px(10.)).children(links)),
                ),
        )
    }

    /// The button for what comes next: a commit, or something with the remote.
    fn step_button(&self, cx: &mut Context<Self>) -> Option<Div> {
        let tracking = &self.git.tracking;
        let branch = &self.git.branch;
        let (id, glyph, title, tip) = match self.next_step()? {
            Next::Commit => return Some(self.commit_button(cx)),
            Next::Publish => (
                "git.publish",
                CLOUD_UPLOAD,
                "Publish Branch".to_owned(),
                format!("Publish Branch \"{branch}\""),
            ),
            Next::Sync => ("git.sync", SYNC, tracking.button_title(), tracking.tip()),
        };
        let colors = theme::palette(cx);
        let enabled = self.git_update.is_none();
        Some(
            row().text_size(px(12.)).child(
                part(id, &tip, enabled, cx)
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .rounded(px(2.))
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
                    .child(icon(icons::drawn(glyph), 14., colors.button_text))
                    .child(div().truncate().child(title))
                    .when(enabled, |s| {
                        let run = self.here(cx, move |app, _: &ClickEvent, w, cx| {
                            app.git_command(id, w, cx);
                        });
                        self.message_part(s.on_click(run), cx)
                    }),
            ),
        )
    }

    /// Lets the keyboard reach a button that other repositories may have
    /// beside this one.
    pub(super) fn message_part(&self, mut button: Stateful<Div>, cx: &gpui::App) -> Stateful<Div> {
        let id = button.interactivity().element_id.as_ref();
        let id = id
            .map(crate::workbench::parts::header_id)
            .unwrap_or_default();
        let id = match (self.scm.active, self.repositories.shown) {
            (Some(provider), _) => format!("{id}-provider-{provider}"),
            (None, repository) => format!("{id}-{}", repository.unwrap_or_default()),
        };
        self.in_header_as(id, button, cx)
    }

    fn commit_button(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let running = self.git_commit.running;
        let enabled = self.can_commit();
        let goes_on = self.git.progress.waits();
        let guard = self.branch_guard();
        let title = if goes_on {
            "Continue"
        } else {
            match self.usual_after() {
                After::Nothing => "Commit",
                After::Push => "Commit & Push",
                After::Sync => "Commit & Sync",
            }
        };
        let tip = if goes_on {
            title.to_owned()
        } else {
            let branch = &self.git.branch;
            let start = if running { "Committing" } else { "Commit" };
            if guard == Guard::NewBranch {
                format!("{start} Changes to New Branch")
            } else {
                format!("{start} Changes on \"{branch}\"")
            }
        };
        let sign = |glyph| icon(glyph, 14., colors.button_text);
        row()
            .gap(px(1.))
            .text_size(px(12.))
            .child(
                part("git.commit", &tip, enabled, cx)
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .rounded_l(px(2.))
                    .when(goes_on, |s| s.rounded_r(px(2.)))
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
                    .map(|s| match guard {
                        Guard::Ask if !goes_on => s.child(sign(icons::drawn(LOCK))),
                        Guard::NewBranch if !goes_on => s.child(sign(icons::GIT_BRANCH)),
                        _ => s.child("✓"),
                    })
                    .child(div().truncate().child(title))
                    .when(enabled, |s| {
                        let run = self.here(cx, |app, _: &ClickEvent, w, cx| {
                            app.git_command(commits::COMMIT, w, cx);
                        });
                        self.message_part(s.on_click(run), cx)
                    }),
            )
            .when(!goes_on, |s| {
                s.child(
                    part("git.commit.more", "More Actions…", enabled, cx)
                        .w(px(24.))
                        .flex_shrink_0()
                        .rounded_r(px(2.))
                        .tooltip(|w, cx| Tooltip::new("More Actions…").build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                        .child(icon(icons::CHEVRON_DOWN, 14., colors.button_text))
                        .when(enabled, |s| {
                            let run = self.here(cx, |app, _: &ClickEvent, w, cx| {
                                let menu = NativeMenu::new()
                                    .menu("Commit", Box::new(Cmd(commits::ONLY)))
                                    .menu("Commit (Amend)", Box::new(Cmd("git.commitAmend")))
                                    .separator()
                                    .menu("Commit & Push", Box::new(Cmd(commits::AND_PUSH)))
                                    .menu("Commit & Sync", Box::new(Cmd(commits::AND_SYNC)));
                                app.open_menu("commit-more", app.more_after_commit(menu), w, cx);
                            });
                            self.message_part(s.on_click(run), cx)
                        }),
                )
            })
    }

    pub(super) fn commit_menu(&self) -> NativeMenu {
        let add = |menu: NativeMenu, all: &[(&'static str, &'static str)]| {
            all.iter().fold(menu, |menu, (id, title)| {
                menu.menu(*title, Box::new(Cmd(id)))
            })
        };
        let menu = add(
            NativeMenu::new(),
            &[
                ("git.commit", "Commit"),
                ("git.commitStaged", "Commit Staged"),
                ("git.commitAll", "Commit All"),
                ("git.undoCommit", "Undo Last Commit"),
            ],
        );
        let mut menu = add(
            menu.separator(),
            &[
                ("git.commitAmend", "Commit (Amend)"),
                ("git.commitStagedAmend", "Commit Staged (Amend)"),
                ("git.commitAllAmend", "Commit All (Amend)"),
            ],
        );
        menu = add(
            menu.separator(),
            &[
                ("git.commitSigned", "Commit (Signed Off)"),
                ("git.commitStagedSigned", "Commit Staged (Signed Off)"),
                ("git.commitAllSigned", "Commit All (Signed Off)"),
            ],
        );
        if self.git_setting_on("allowNoVerifyCommit") {
            menu = add(
                menu.separator(),
                &[
                    ("git.commitNoVerify", "Commit (No Verify)"),
                    ("git.commitStagedNoVerify", "Commit Staged (No Verify)"),
                    ("git.commitAllNoVerify", "Commit All (No Verify)"),
                ],
            );
        }
        menu
    }

    pub(super) fn all_changes_menu(&self) -> NativeMenu {
        NativeMenu::new()
            .menu("Stage All Changes", Box::new(Cmd("git.stageAll")))
            .menu("Unstage All Changes", Box::new(Cmd("git.unstageAll")))
            .menu("Discard All Changes", Box::new(Cmd("git.cleanAll")))
    }

    fn act_button(
        &self,
        id: (&'static str, usize),
        title: &'static str,
        act: Act,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let busy = self.git_update.is_some() || self.git_commit.running;
        tool_button(id, title, cx)
            .size(px(20.))
            .when(!shown, |s| {
                s.invisible().group_hover("change", |s| s.visible())
            })
            .child(icon(
                glyph(act),
                16.,
                if busy { colors.dim } else { colors.text },
            ))
    }

    /// The buttons of a file, or of a folder with all files in it.
    pub(super) fn act_buttons(
        &self,
        line: Stateful<Div>,
        bar: &Bar,
        (ix, key): (usize, &Key),
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (Key::Folder(group, path) | Key::File(group, path)) = key else {
            return line;
        };
        let acts = staging::acts_on(*group).iter();
        line.children(acts.filter_map(|act| {
            let (group, path, act) = (*group, path.clone(), *act);
            let name = match act {
                Act::Discard => "discard",
                _ => "index",
            };
            let button = self
                .act_button((name, ix), act.title(), act, shown, cx)
                .on_click(self.here(cx, move |app, _: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    let changes = app.changes_below(group, &path);
                    app.act_on_changes(act, changes, w, cx);
                }));
            let run = Some(Box::new(Cmd(act.row_command())) as Box<dyn gpui::Action>);
            self.on_row(bar, name, (act.command(), act.title()), run, button, cx)
        }))
    }

    /// Both sides have renamed the file, so staging it would not be enough.
    pub(super) fn rename_button(
        &self,
        ix: usize,
        change: &Change,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let change = change.clone();
        let button = tool_button(("index", ix), "Resolve Rename Conflict", cx)
            .size(px(20.))
            .when(!shown, |s| {
                s.invisible().group_hover("change", |s| s.visible())
            })
            .child(icon(icons::DIFF, 16., theme::palette(cx).text))
            .on_click(self.here(cx, move |app, _: &ClickEvent, w, cx| {
                cx.stop_propagation();
                app.compare_change(change.clone(), true, w, cx);
            }));
        self.in_row("index", button, cx)
    }

    pub(super) fn group_buttons(
        &self,
        line: Stateful<Div>,
        (ix, group): (usize, usize),
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bar = &self.row_bar(rows::GROUP, cx);
        let run = |id| Some(Box::new(Cmd(id)) as Box<dyn gpui::Action>);
        let actions = self.group_actions(group).into_iter();
        let view = several::command_of(group).and_then(|(id, title)| {
            let button = self
                .files_button((id, group), title, cx)
                .when(!shown, |s| {
                    s.invisible().group_hover("change", |s| s.visible())
                })
                .on_click(self.here(cx, move |app, _: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    app.git_command(id, w, cx);
                }));
            self.on_row(bar, id, (id, title), run(id), button, cx)
        });
        line.children(view)
            .children(actions.filter_map(|(id, title, act)| {
                let button = self.act_button((id, group), title, act, shown, cx);
                let button = button.on_click(self.here(cx, move |app, _: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    app.git_command(id, w, cx);
                }));
                self.on_row(bar, id, (id, title), run(id), button, cx)
            }))
            .children(self.added_buttons(bar, (ix, &Key::Group(group)), shown, cx))
    }

    pub(super) fn git_row_menu(&self, key: &Key) -> NativeMenu {
        let menu = NativeMenu::new();
        let group = key.group();
        if let Key::Group(_) = key {
            let menu = match several::command_of(group) {
                Some((id, title)) => menu.menu(title, Box::new(Cmd(id))).separator(),
                None => menu,
            };
            let actions = self.group_actions(group).into_iter();
            return actions.fold(menu, |menu, (id, title, _)| {
                menu.menu(title, Box::new(Cmd(id)))
            });
        }
        let mut menu = menu;
        if matches!(key, Key::File(..)) {
            menu = menu
                .menu("Open Changes", Box::new(Cmd(staging::ROW_CHANGES)))
                .menu("Open File", Box::new(Cmd(staging::ROW_FILE)));
            if group != groups::MERGE {
                menu = menu.menu("Open File (HEAD)", Box::new(Cmd(files::ROW_HEAD)));
            }
            menu = menu.separator();
        }
        let acts = staging::acts_on(group).iter().rev();
        let mut menu = acts.fold(menu, |menu, act| {
            menu.menu(act.title(), Box::new(Cmd(act.row_command())))
        });
        if !matches!(group, groups::STAGED | groups::MERGE) {
            menu = menu.menu("Add to .gitignore", Box::new(Cmd(files::ROW_IGNORE)));
        }
        if group != groups::UNTRACKED && matches!(key, Key::File(..)) {
            menu = menu
                .separator()
                .menu(
                    file_commands::REVEAL_TITLE,
                    Box::new(Cmd(files::REVEAL_OUTSIDE)),
                )
                .menu("Reveal in Explorer View", Box::new(Cmd(files::REVEAL)));
        }
        if self.change_of_worktree().is_some() {
            menu = menu
                .separator()
                .menu("Compare with Workspace", Box::new(Cmd(elsewhere::COMPARE)));
        }
        menu
    }
}
