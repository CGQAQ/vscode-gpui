//! Copies and moves where at least one side isn't on a disk of this computer.
//! The names in the folder have to come first, so the questions do so too.
use super::*;
use crate::{
    disk::{self, there::How},
    remote,
};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use transfer::{Action, Naming, Selection};
use transfers::{Ask, CopyWork};

/// Files and folders for a folder.
pub(super) struct Wish {
    pub action: Action,
    /// Whether each of them is a folder.
    pub items: Vec<(PathBuf, bool)>,
    pub folder: PathBuf,
    pub naming: Naming,
    pub ask: Ask,
    /// A file on its own opens.
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Item {
    from: PathBuf,
    to: PathBuf,
    folder: bool,
    replaces: bool,
}

/// Where everything goes in a folder with these names.
fn places(wish: &Wish, taken: HashSet<String>) -> Result<Vec<Item>> {
    let folds = remote::on_windows(&wish.folder);
    let key = |name: &str| match folds {
        true => name.to_lowercase(),
        false => name.to_owned(),
    };
    let taken: HashSet<_> = taken.iter().map(|name| key(name)).collect();
    let mut given = HashSet::new();
    let mut items = vec![];
    for (from, folder) in &wish.items {
        let is_inside = from.parent() == Some(&*wish.folder);
        if is_inside && wish.action == Action::Move {
            continue;
        }
        let naming = match wish.naming {
            Naming::Replace if is_inside => Naming::Simple,
            naming => naming,
        };
        let replaces = wish.action == Action::Move || naming == Naming::Replace;
        let mut own = name(from);
        let free = |own: &str| {
            let own = key(own);
            !given.contains(&own) && (replaces || !taken.contains(&own))
        };
        for _ in 0..1000 {
            if free(&own) {
                break;
            }
            own = transfer::increment(&own, *folder, naming);
        }
        ensure!(free(&own), "No free name for {}", name(from));
        ensure!(
            remote::usable(&own),
            "“{own}” isn't possible as a name there"
        );
        given.insert(key(&own));
        items.push(Item {
            from: from.clone(),
            to: wish.folder.join(&own),
            folder: *folder,
            replaces: taken.contains(&key(&own)),
        });
    }
    ensure!(!items.is_empty(), "The selection is already in this folder");
    Ok(items)
}

fn listed(items: &[&Item]) -> String {
    let mut names: Vec<_> = items.iter().take(10).map(|item| name(&item.to)).collect();
    if items.len() > names.len() {
        names.push(format!("and {} more", items.len() - names.len()));
    }
    names.join("\n")
}

/// The question before something is replaced. Nothing brings it back.
fn replace_question(items: &[Item]) -> Option<(String, String)> {
    const LOST: &str = "You can’t undo this.";
    let replaced: Vec<_> = items.iter().filter(|item| item.replaces).collect();
    match &replaced[..] {
        [] => None,
        [item] => Some((
            format!(
                "A file or folder with the name “{}” already exists in the destination folder. Do you want to replace it?",
                name(&item.to)
            ),
            LOST.into(),
        )),
        all => Some((
            format!(
                "{} files or folders with these names already exist in the destination folder. Do you want to replace them?",
                all.len()
            ),
            format!("{}\n{LOST}", listed(all)),
        )),
    }
}

impl Workbench {
    pub(super) fn transfer_there(&mut self, wish: Wish, w: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.busy() || self.picker.is_some() {
            return self.message("info", "Finish the pending operation first.", cx);
        }
        if let Err(error) = self.check_wish(&wish) {
            return self.message("warn", format!("{error:#}"), cx);
        }
        let folder = wish.folder.clone();
        self.explorer.trashing = Some(folder.clone());
        let names = cx.background_spawn(async move {
            let rows = disk::items_now(&folder)?;
            Ok::<_, std::io::Error>(rows.iter().map(|row| name(&row.path)).collect())
        });
        cx.spawn_in(w, async move |this, cx| {
            let names = names.await;
            let planned = names.map_err(Into::into).and_then(|it| places(&wish, it));
            let _ = this.update_here(cx, |app, w, cx| {
                app.explorer.trashing = None;
                app.workspace.refresh();
                match planned {
                    Ok(items) => app.ask_to_carry(wish, items, w, cx),
                    Err(error) => app.message("warn", format!("{error:#}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// What was cut, copied or dragged in a window without files on a disk.
    pub(super) fn select_there(&self, action: Action, paths: &[PathBuf]) -> Result<Selection> {
        let paths = deletion::outermost(paths.to_vec());
        ensure!(
            !paths.is_empty(),
            "Select a file or folder in Explorer first."
        );
        for path in &paths {
            self.check_inside(path)?;
            if action == Action::Move {
                self.check_entry(path, false)?;
                self.may_change(path)?;
            }
        }
        let item = |path: PathBuf| {
            let folder = self.is_folder(&path);
            (path, folder)
        };
        let items = paths.into_iter().map(item).collect();
        Ok(Selection::elsewhere(action, items))
    }

    fn check_wish(&self, wish: &Wish) -> Result<()> {
        ensure!(
            (1..=128).contains(&wish.items.len()),
            "Choose up to 128 files or folders at a time"
        );
        self.may_change(&wish.folder)?;
        for (path, _) in &wish.items {
            ensure!(
                !wish.folder.starts_with(path),
                "Cannot transfer a folder into itself or a descendant"
            );
            if wish.action == Action::Move {
                self.may_change(path)?;
            }
        }
        Ok(())
    }

    fn ask_to_carry(
        &mut self,
        wish: Wish,
        items: Vec<Item>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = match wish.ask {
            Ask::Always(setting) => {
                let folder = name(&wish.folder);
                let (title, detail) = match &items[..] {
                    [item] => (
                        format!("Move “{}” into “{folder}”?", name(&item.from)),
                        String::new(),
                    ),
                    all => (
                        format!("Move these {} items into “{folder}”?", all.len()),
                        listed(&all.iter().collect::<Vec<_>>()),
                    ),
                };
                let buttons = ["Move", "Move and Don’t Ask Again", "Cancel"];
                let prompt = w.ask(PromptLevel::Info, &title, Some(&detail), &buttons, cx);
                Some((setting, prompt))
            }
            Ask::Conflicts => None,
        };
        cx.spawn_in(w, async move |this, cx| {
            if let Some((setting, prompt)) = first {
                match prompt.await {
                    Ok(0) => {}
                    Ok(1) => {
                        let _ = this.update(cx, |app, cx| app.remember_answer(setting, cx));
                    }
                    _ => return,
                }
            }
            if let Some((title, detail)) = replace_question(&items) {
                let prompt = this.update_here(cx, |_, w, cx| {
                    let buttons = ["Replace", "Cancel"];
                    w.ask(PromptLevel::Warning, &title, Some(&detail), &buttons, cx)
                });
                let Ok(prompt) = prompt else { return };
                if !matches!(prompt.await, Ok(0)) {
                    return;
                }
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let (action, open) = (wish.action, wish.open);
                if let Err(error) = app.carry_there(items, action, open, Origin::User, w, cx) {
                    app.message("warn", format!("{error:#}"), cx);
                }
            });
        })
        .detach();
    }

    /// Move each of these to the place next to it.
    pub(super) fn move_there(
        &mut self,
        pairs: Vec<(PathBuf, PathBuf)>,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let item = |(from, to): (PathBuf, PathBuf)| Item {
            folder: self.is_folder(&from),
            from,
            to,
            replaces: false,
        };
        let items = pairs.into_iter().map(item).collect();
        self.carry_there(items, Action::Move, false, origin, w, cx)
    }

    fn check_items(&self, items: &[Item], action: Action) -> Result<()> {
        for item in items {
            if action == Action::Move {
                self.check_entry(&item.from, false)?;
            }
            self.check_place(&item.to)?;
            // A saved text that a copy replaces is read again later.
            let reloads = item.replaces && action == Action::Copy;
            let is_open = self.tabs.iter().any(|tab| {
                let path = entry_path(tab);
                let clean = matches!(tab, Tab::Doc(doc) if !doc.dirty());
                path.is_some_and(|path| {
                    path.starts_with(&item.to) && !(reloads && path == item.to && clean)
                })
            });
            ensure!(
                !is_open,
                "An editor at {} is already open.",
                workspace::full_label(&item.to)
            );
        }
        Ok(())
    }

    fn carry_there(
        &mut self,
        mut items: Vec<Item>,
        action: Action,
        open: bool,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !self.explorer.busy(),
            "Finish the pending file operation first."
        );
        self.check_items(&items, action)?;
        let saves = self.saves_there();
        let stop = Arc::new(AtomicBool::new(false));
        self.explorer.copying = Some(CopyWork::new(stop.clone(), action == Action::Move));
        // This stays after a cancel, until the last piece is through.
        self.explorer.trashing = Some(items[0].to.clone());
        cx.spawn_in(w, async move |this, cx| {
            for save in saves {
                let _ = save.recv().await;
            }
            let flag = stop.clone();
            let carried = cx.background_spawn(async move {
                let copy = action == Action::Copy;
                let mut done = 0;
                let mut error = None;
                for item in &items {
                    if flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let how = How {
                        copy,
                        replace: item.replaces,
                    };
                    if let Err(cause) = workspace::carry::carry(&item.from, &item.to, how, &flag) {
                        error = Some(cause);
                        break;
                    }
                    done += 1;
                }
                items.truncate(done);
                (items, error)
            });
            let (items, error) = carried.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.explorer.copying = None;
                app.explorer.trashing = None;
                let failure = origin.failure();
                app.arrived_there(&items, action, open, origin, w, cx);
                if let Some(error) = error.filter(|_| !stop.load(Ordering::Relaxed)) {
                    let failure = failure.map_or(String::new(), |failure| failure + ". ");
                    app.message("warn", format!("{failure}{error:#}"), cx);
                }
            });
        })
        .detach();
        cx.notify();
        Ok(())
    }

    fn arrived_there(
        &mut self,
        items: &[Item],
        action: Action,
        open: bool,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action == Action::Move {
            let moved: Vec<_> = items.iter().map(|item| (&*item.from, &*item.to)).collect();
            self.history_moved_there(&moved, cx);
            for item in items {
                if item.folder {
                    self.workspace.remap_expansion(&item.from, Some(&item.to));
                }
                self.remap_entry_state(&item.from, Some(&item.to), w, cx);
            }
            self.forget_copied(cx);
            self.finish_remap(w, cx);
        }
        self.workspace.refresh();
        cx.notify();
        if items.is_empty() {
            // Undo can try it again.
            return self.explorer.history.put_back(origin);
        }
        let operations: Vec<_> = (items.iter())
            .map(|item| match action {
                Action::Move => json!({"operation":"rename","path":item.from,"newPath":item.to,
                    "folder":item.folder}),
                Action::Copy => json!({"operation":"create","path":item.to,"folder":item.folder}),
            })
            .collect();
        self.send(json!({"type":"fileOperation","operations":operations}));
        self.expanded = true;
        for folder in items.iter().filter_map(|item| item.to.parent()) {
            self.workspace.expand(folder);
        }
        let paths: Vec<_> = items.iter().map(|item| item.to.clone()).collect();
        self.explorer.selection.these(&paths);
        let step = match action {
            Action::Copy => undo::copied(paths.clone()),
            Action::Move => {
                let pairs = items.iter().map(|item| (&*item.from, &*item.to));
                undo::moved(&pairs.collect::<Vec<_>>())
            }
        };
        self.did(origin, step, w, cx);
        if let Some(ix) = self.workspace.position(&paths[0]) {
            self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        if self.side_visible(Sidebar::Explorer) && self.picker.is_none() {
            w.focus(&self.explorer.focus, cx);
        }
        self.quick_files = Default::default();
        for item in (items.iter()).filter(|item| item.replaces && remote::is(&item.to)) {
            self.look_again_there(&item.to, w, cx);
        }
        if let [item] = items
            && open
            && !item.folder
        {
            let placement = host::Placement {
                preview: Some(false),
                preserve_focus: true,
                ..Default::default()
            };
            self.open_file_as(&item.to, None, true, placement, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(action: Action, naming: Naming, items: &[(&str, bool)]) -> Wish {
        let at = |path| remote::provided::folder(path).unwrap();
        Wish {
            action,
            items: items.iter().map(|&(path, is)| (at(path), is)).collect(),
            folder: at("memfs:/to"),
            naming,
            ask: Ask::Conflicts,
            open: true,
        }
    }

    fn found(wish: &Wish, taken: &[&str]) -> Result<Vec<(String, bool)>> {
        let taken = taken.iter().copied().map(Into::into).collect();
        let items = places(wish, taken)?;
        let item = |item: &Item| (name(&item.to), item.replaces);
        Ok(items.iter().map(item).collect())
    }

    #[test]
    fn copies_get_free_names_and_moves_ask() {
        let new = |name: &str| (name.to_owned(), false);
        let old = |name: &str| (name.to_owned(), true);
        let files = [("memfs:/a.txt", false), ("memfs:/b/a.txt", false)];
        let copy = wish(Action::Copy, Naming::Simple, &files);
        assert_eq!(
            found(&copy, &["a.txt", "A copy.txt"]).unwrap(),
            [new("a copy.txt"), new("a copy 2.txt")]
        );
        let smart = wish(Action::Copy, Naming::Smart, &[("memfs:/lib", true)]);
        assert_eq!(found(&smart, &["lib"]).unwrap(), [new("lib.1")]);
        let over = wish(Action::Copy, Naming::Replace, &files);
        assert_eq!(
            found(&over, &["a.txt"]).unwrap(),
            [old("a.txt"), new("a copy.txt")]
        );
        // A file can't take its own place.
        let same = wish(Action::Copy, Naming::Replace, &[("memfs:/to/a.txt", false)]);
        assert_eq!(found(&same, &["a.txt"]).unwrap(), [new("a copy.txt")]);
        let moves = wish(
            Action::Move,
            Naming::Simple,
            &[("memfs:/to/c", true), ("memfs:/a.txt", false)],
        );
        assert_eq!(found(&moves, &["a.txt", "c"]).unwrap(), [old("a.txt")]);
        let stays = wish(Action::Move, Naming::Simple, &[("memfs:/to/c", true)]);
        assert!(found(&stays, &["c"]).is_err());
    }

    #[test]
    fn one_question_names_everything_that_goes() {
        let taken = ["a", "b", "c"].map(str::to_owned).into();
        let files = [("memfs:/a", false), ("memfs:/b", true), ("memfs:/d", false)];
        let all = places(&wish(Action::Move, Naming::Simple, &files), taken).unwrap();
        let (title, detail) = replace_question(&all).unwrap();
        assert!(title.starts_with("2 files or folders") && detail.starts_with("a\nb\n"));
        assert!(
            replace_question(&all[..1])
                .unwrap()
                .0
                .contains("the name “a”")
        );
        assert_eq!(replace_question(&all[2..]), None);
    }
}
