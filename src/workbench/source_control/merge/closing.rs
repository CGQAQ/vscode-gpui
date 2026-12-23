//! Merges ask with words of their own before they close: about their changes,
//! or whether to leave conflicts that nobody has handled. The last question
//! can be turned off for the profile.
use super::{complete::Goal, *};

/// What a question says about the merges that close.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Question {
    count: usize,
    changed: bool,
    /// Whether conflicts are left.
    open: bool,
}

impl Question {
    fn texts(self, name: &str) -> (String, String, [&'static str; 3]) {
        let Self {
            count,
            changed,
            open,
        } = self;
        let many = count > 1;
        let title = match (changed, many) {
            (true, false) => format!("Do you want to save the changes you made to {name}?"),
            (true, true) => format!("Do you want to save the changes you made to {count} files?"),
            (false, false) => format!("Do you want to close the merge editor for {name}?"),
            (false, true) => format!("Do you want to close {count} merge editors?"),
        };
        let left = match (open, many) {
            (false, _) => "",
            (true, false) => "The file contains unhandled conflicts.",
            (true, true) => "The files contain unhandled conflicts.",
        };
        let lost = "Your changes will be lost if you don't save them.";
        let detail = [left, lost][..1 + usize::from(changed)].join(" ");
        let buttons = match (changed, open) {
            (true, true) => ["Save with Conflicts", "Cancel", "Don't Save"],
            (true, false) => ["Save", "Cancel", "Don't Save"],
            (false, _) => [
                "Close with Conflicts",
                "Cancel",
                "Close and Don't Ask Again",
            ],
        };
        (title, detail.trim_start().to_owned(), buttons)
    }
}

/// The merges behind some tabs, and what to do with them.
#[derive(Default)]
pub(in crate::workbench) struct Leaving {
    changed: Vec<String>,
    open: Vec<String>,
    save: bool,
}

impl Leaving {
    pub(in crate::workbench) fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.open.is_empty()
    }

    /// Whether the user has decided about the changes of a merge, and how.
    pub(in crate::workbench) fn saves(&self, id: &str) -> Option<bool> {
        let asked = self.changed.iter().any(|own| own == id);
        asked.then_some(self.save)
    }
}

impl Workbench {
    fn merge_of(&self, ix: usize) -> Option<(&MergeEditor, &Document)> {
        let doc = self.tabs[self.model_index(ix)?].doc()?;
        Some((self.merge_for(doc)?, doc))
    }

    pub(in crate::workbench) fn is_merge(&self, ix: usize) -> bool {
        self.merge_of(ix).is_some()
    }

    /// The merges among these tabs that have changes or open conflicts.
    pub(in crate::workbench) fn leaving_merges(&self, tabs: &[usize]) -> Leaving {
        let mut leaving = Leaving::default();
        for &ix in tabs {
            let Some((merge, doc)) = self.merge_of(ix) else {
                continue;
            };
            if doc.dirty() {
                leaving.changed.push(self.tabs[ix].tab_id());
            } else if merge.model().open_count() > 0 {
                leaving.open.push(self.tabs[ix].tab_id());
            }
        }
        if !leaving.open.is_empty() && layout::closes_with_conflicts() {
            leaving.open.clear();
        }
        leaving
    }

    /// Ask about changes, or otherwise about open conflicts. The task has
    /// nothing if the merges have to stay.
    pub(in crate::workbench) fn ask_merges(
        &self,
        mut leaving: Leaving,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<Leaving>> {
        let changed = !leaving.changed.is_empty();
        let ids = if changed {
            &leaving.changed
        } else {
            &leaving.open
        };
        let tabs = (0..self.tabs.len()).filter(|&ix| ids.contains(&self.tabs[ix].tab_id()));
        let merges: Vec<_> = tabs.filter_map(|ix| Some(self.merge_of(ix)?.0)).collect();
        let Some(first) = merges.first() else {
            return Task::ready(Some(leaving));
        };
        let question = Question {
            count: merges.len(),
            changed,
            open: merges.iter().any(|merge| merge.model().open_count() > 0),
        };
        let (title, mut detail, buttons) = question.texts(&name(first.review.path()));
        if merges.len() > 1 {
            let names = merges.iter().map(|merge| name(merge.review.path()));
            detail = format!("{}\n\n{detail}", names.collect::<Vec<_>>().join("\n"));
        }
        let answer = w.prompt(PromptLevel::Warning, &title, Some(&detail), &buttons, cx);
        cx.spawn(async move |owner, cx| {
            let answer = answer.await.ok().filter(|answer| *answer != 1)?;
            leaving.save = answer == 0;
            if !changed && answer == 2 {
                let _ = owner.update(cx, |app, cx| app.close_with_conflicts(true, cx));
            }
            Some(leaving)
        })
    }

    /// Remember that merges with conflicts close without a question, or
    /// forget it.
    pub(super) fn close_with_conflicts(&mut self, always: bool, cx: &mut Context<Self>) {
        if let Err(error) = layout::close_with_conflicts(always) {
            self.message("warn", format!("Could not keep this choice. {error:#}"), cx);
        }
    }

    /// Write the results into their files, one after the other, and close
    /// their merges. One that cannot be written stays open.
    pub(in crate::workbench) fn save_merges(
        &mut self,
        ids: Vec<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(w, async move |this, cx| {
            for id in ids {
                let write = this.update_in(cx, |app, w, cx| {
                    let ix = app.tabs.iter().position(|tab| tab.tab_id() == id)?;
                    app.activate(ix, w, cx);
                    let (merge, doc) = app.merge_of(ix)?;
                    let (review, choice) = (merge.review.clone(), merge.choice);
                    let ready = doc.has_first_format()
                        && app.git_update.is_none()
                        && app.same_result(&review, choice, doc.version, cx);
                    if !ready {
                        app.message("warn", complete::UNREADY, cx);
                        return None;
                    }
                    Some(app.write_merge(Goal::Save, w, cx))
                });
                match write {
                    Ok(Some(write)) => write.await,
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_questions_tell_what_would_be_lost() {
        let ask = |count, changed, open| {
            Question {
                count,
                changed,
                open,
            }
            .texts("a.txt")
        };
        let (title, detail, buttons) = ask(1, true, true);
        assert_eq!(title, "Do you want to save the changes you made to a.txt?");
        assert_eq!(
            detail,
            "The file contains unhandled conflicts. Your changes will be lost if you don't save them."
        );
        assert_eq!(buttons[0], "Save with Conflicts");
        let (title, detail, buttons) = ask(3, true, false);
        assert_eq!(
            title,
            "Do you want to save the changes you made to 3 files?"
        );
        assert_eq!(detail, "Your changes will be lost if you don't save them.");
        assert_eq!(buttons[0], "Save");
        let (title, detail, buttons) = ask(1, false, true);
        assert_eq!(title, "Do you want to close the merge editor for a.txt?");
        assert_eq!(detail, "The file contains unhandled conflicts.");
        assert_eq!(buttons[2], "Close and Don't Ask Again");
        let (title, detail, _) = ask(2, false, true);
        assert_eq!(title, "Do you want to close 2 merge editors?");
        assert_eq!(detail, "The files contain unhandled conflicts.");
    }
}
