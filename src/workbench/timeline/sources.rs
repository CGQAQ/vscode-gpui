//! Which sources the Timeline leaves out, how far back it can show rows, and
//! what it says without any.
use super::*;
use crate::workbench::locale::say;
use std::{collections::BTreeSet, fs};

const GIT: &str = "git-history";
const LOCAL: &str = "timeline.localHistory";
const FILE: &str = "timeline.json";

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct ToggleSource(pub String);

/// The names of sources, as extensions gave them.
pub(super) type Excluded = BTreeSet<String>;

fn read(dir: &Path) -> Option<Excluded> {
    crate::small_file::read(fs::File::open(dir.join(FILE)).ok()?).ok()
}

fn write(dir: &Path, excluded: &Excluded) -> anyhow::Result<()> {
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(&mut file, excluded)?;
    Ok(document::replace(file, &dir.join(FILE))?)
}

impl Row {
    /// What comes from extensions is left out before it gets here.
    fn source(&self) -> Option<&'static str> {
        match self {
            Self::Commit(_) | Self::Open(_) => Some(GIT),
            Self::Local(_) => Some(LOCAL),
            Self::Provider(_) => None,
        }
    }
}

impl Timeline {
    fn shows(&self, source: &str) -> bool {
        !self.excluded.contains(source)
    }

    /// As VS Code keeps them.
    pub(in crate::workbench) fn hidden_sources(&self) -> String {
        json!(self.excluded).to_string()
    }

    pub(super) fn shows_git(&self) -> bool {
        self.shows(GIT)
    }

    /// A source with more rows can have some between the older ones of the
    /// others, so those wait until it is there.
    pub(super) fn waits(&self, row: &Row) -> bool {
        let git = self.git_until.filter(|_| self.shows_git());
        let until = git.max(self.provider_until);
        until.is_some_and(|until| row.timestamp() < until)
            || row.source().is_some_and(|source| !self.shows(source))
            || (self.wanted.as_ref()).is_some_and(|query| query.hits(row.title()).is_none())
    }
}

/// The sentence in place of rows.
fn nothing(sources: &[(String, String)], excluded: &Excluded, local: bool, scm: bool) -> String {
    let hidden = |(id, _): &(String, String)| excluded.contains(id);
    let why = if !sources.is_empty() && sources.iter().all(hidden) {
        say("All timeline sources have been filtered out.")
    } else if local && !excluded.contains(LOCAL) {
        say(
            "Local History will track recent changes as you save them unless the file has been excluded or is too large.",
        )
    } else if sources.iter().any(hidden) {
        "No filtered timeline information was provided."
    } else {
        "No timeline information was provided."
    };
    match scm {
        true => why.into(),
        false => format!("{why} Source Control has not been configured."),
    }
}

impl Workbench {
    /// The names of all sources with their titles, in the order of the menu.
    pub(in crate::workbench) fn timeline_sources(&self) -> Vec<(String, String)> {
        let state = &self.timeline;
        let mut all = state.providers.clone();
        if state.path().is_some() {
            if !self.repositories.all.is_empty() {
                all.push((GIT.into(), say("Git History").into()));
            }
            if self.history_available(local_history::FIND) {
                all.push((LOCAL.into(), say("Local History").into()));
            }
        }
        all.sort_by_key(|(_, title)| title.to_lowercase());
        all
    }

    pub(in crate::workbench) fn timeline_filter(&self) -> NativeMenu {
        let sources = self.timeline_sources().into_iter();
        sources.fold(NativeMenu::new(), |menu, (id, title)| {
            let on = self.timeline.shows(&id);
            menu.menu_with_check(title, on, Box::new(ToggleSource(id)))
        })
    }

    pub(super) fn read_excluded(&mut self) {
        let dir = self.profiles.folder().ok();
        self.timeline.excluded = dir.and_then(|dir| read(&dir)).unwrap_or_default();
    }

    pub(in crate::workbench) fn toggle_source(
        &mut self,
        ToggleSource(id): &ToggleSource,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.timeline;
        if !state.excluded.remove(id) {
            state.excluded.insert(id.clone());
        }
        state.change(|_| {});
        let excluded = state.excluded.clone();
        let event = json!({"type":"timeline","op":"exclude","id":state.id,"sources":excluded});
        let kept = (self.profiles.folder()).and_then(|dir| write(&dir, &excluded));
        if let Err(error) = kept {
            self.log(format!(
                "Could not keep the sources of the Timeline: {error:#}"
            ));
        }
        self.send(event);
        cx.notify();
    }

    /// What the Timeline says while it has no rows.
    pub(in crate::workbench) fn timeline_message(&self) -> String {
        let state = &self.timeline;
        let Some(label) = state.label() else {
            return say("The active editor cannot provide timeline information.").into();
        };
        if state.loading() || state.reads_history() {
            return match state.workspace() {
                true => "Loading workspace timeline...".into(),
                false => phrase(&format!("Loading timeline for {label}...")).into_owned(),
            };
        }
        let local = !state.workspace() && self.history_available(local_history::FIND);
        let scm = !self.repositories.all.is_empty();
        nothing(&self.timeline_sources(), &state.excluded, local, scm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // From the unit tests of Code - OSS, Copyright (c) Microsoft Corporation,
    // MIT License. See host/CODE-OSS-LICENSE.txt.
    #[test]
    fn an_empty_timeline_says_why() {
        let say = |sources: &[&str], excluded: &[&str]| {
            let sources = sources.iter().map(|id| (id.to_string(), id.to_string()));
            let excluded = excluded.iter().map(|id| id.to_string()).collect();
            nothing(&sources.collect::<Vec<_>>(), &excluded, false, false)
        };
        let end = "Source Control has not been configured.";
        let none = format!("No timeline information was provided. {end}");
        assert_eq!(say(&[], &[]), none);
        assert_eq!(say(&[], &["git"]), none);
        assert_eq!(say(&["other"], &["git"]), none);
        assert_eq!(
            say(&["git"], &["git"]),
            format!("All timeline sources have been filtered out. {end}")
        );
        assert_eq!(
            say(&["git", "other"], &["git"]),
            format!("No filtered timeline information was provided. {end}")
        );
        let local = [(LOCAL.to_owned(), String::new())];
        let text = nothing(&local, &Excluded::new(), true, true);
        assert!(text.starts_with("Local History will track"));
    }

    #[test]
    fn a_choice_of_sources_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        let some = Excluded::from([GIT.to_owned()]);
        write(dir.path(), &some).unwrap();
        assert_eq!(read(dir.path()), Some(some));
        fs::write(dir.path().join(FILE), "[").unwrap();
        assert_eq!(read(dir.path()), None);
    }
}
