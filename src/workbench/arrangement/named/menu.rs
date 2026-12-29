//! The lists of layouts, and the box for a name.
use super::DEFAULT;
use crate::workbench::locale::{phrase, say};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    Switch,
    Rename,
    Delete,
}

pub(in crate::workbench) enum Menu {
    List {
        task: Task,
        rows: Vec<(String, String)>,
        active: String,
    },
    Name {
        /// The layout that gets another name.
        of: Option<String>,
        note: String,
        taken: Vec<String>,
        /// Someone pressed Enter, so that an empty name is a mistake.
        tried: bool,
    },
}

impl Menu {
    pub(super) fn list(task: Task, known: Vec<(String, String)>, active: &str) -> Self {
        let usual = (task == Task::Switch).then(|| (DEFAULT.to_owned(), "Default".to_owned()));
        Self::List {
            task,
            rows: usual.into_iter().chain(known).collect(),
            active: active.to_owned(),
        }
    }

    pub(super) fn new_name(known: Vec<(String, String)>) -> Self {
        Self::Name {
            of: None,
            note: say("Name of the new layout, created from the current layout of the window")
                .into(),
            taken: known.into_iter().map(|(_, name)| name).collect(),
            tried: false,
        }
    }

    pub(super) fn rename(id: String, known: Vec<(String, String)>) -> Self {
        let old = known.iter().find(|(other, _)| *other == id);
        let name = old.map_or("", |(_, name)| name);
        let note = phrase(&format!("New name of the layout {name}")).into_owned();
        let others = known.into_iter().filter(|(other, _)| *other != id);
        Self::Name {
            note,
            taken: others.map(|(_, name)| name).collect(),
            of: Some(id),
            tried: false,
        }
    }

    pub fn is_input(&self) -> bool {
        matches!(self, Self::Name { .. })
    }

    pub fn prompt(&self) -> &'static str {
        match self {
            Self::Name { .. } => "Layout name",
            Self::List { task, .. } => match task {
                Task::Switch => "Select the layout to switch to",
                Task::Rename => "Select the layout to rename",
                Task::Delete => "Select the layout to delete",
            },
        }
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        if let Self::List { rows, active, .. } = self {
            for (ix, (id, name)) in rows.iter().enumerate() {
                add(ix, name, if id == active { say("Active") } else { "" });
            }
        }
    }

    pub fn current(&self) -> Option<usize> {
        match self {
            Self::List { rows, active, .. } => rows.iter().position(|(id, _)| id == active),
            Self::Name { .. } => None,
        }
    }

    pub fn note(&self) -> Option<&str> {
        match self {
            Self::Name { note, .. } => Some(note),
            Self::List { .. } => None,
        }
    }

    fn mistake(&self, typed: &str) -> Option<String> {
        let Self::Name { taken, .. } = self else {
            return None;
        };
        let typed = typed.trim();
        if typed.is_empty() {
            return Some(say("Provide a name for the layout.").into());
        }
        // The list would show two rows that look the same.
        let low = typed.to_lowercase();
        let mut names = taken.iter().map(String::as_str).chain(["Default"]);
        names.any(|name| name.to_lowercase() == low).then(|| {
            let text = format!("A layout with the name {typed} already exists.");
            phrase(&text).into_owned()
        })
    }

    pub fn shown_mistake(&self, typed: &str) -> Option<String> {
        let ready = !typed.is_empty() || matches!(self, Self::Name { tried: true, .. });
        self.mistake(typed).filter(|_| ready)
    }

    /// Whether Enter can end the list. A wrong name stays, to be corrected.
    pub fn accepts(&mut self, typed: &str) -> bool {
        let mistake = self.mistake(typed).is_some();
        if let Self::Name { tried, .. } = self {
            *tried |= mistake;
        }
        !mistake
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<(String, String)> {
        [("1", "Debugging"), ("2", "Writing")]
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .into()
    }

    fn rows(menu: &Menu) -> Vec<(String, String)> {
        let mut rows = vec![];
        menu.choices(|_, name, detail| rows.push((name.to_owned(), detail.to_owned())));
        rows
    }

    #[test]
    fn only_a_switch_offers_the_default_layout() {
        let menu = Menu::list(Task::Switch, known(), "2");
        let names: Vec<_> = rows(&menu).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Default", "Debugging", "Writing"]);
        assert_eq!(rows(&menu)[2].1, "Active");
        assert_eq!(menu.current(), Some(2));
        let menu = Menu::list(Task::Delete, known(), DEFAULT);
        assert_eq!(rows(&menu).len(), 2);
        assert_eq!(menu.current(), None);
    }

    #[test]
    fn a_name_is_there_only_once() {
        let mut menu = Menu::new_name(known());
        assert_eq!(menu.shown_mistake(""), None);
        assert!(!menu.accepts(" "));
        assert_eq!(
            menu.shown_mistake("").as_deref(),
            Some("Provide a name for the layout.")
        );
        assert_eq!(
            menu.shown_mistake(" writing").as_deref(),
            Some("A layout with the name writing already exists.")
        );
        assert!(!menu.accepts("default"));
        assert!(menu.accepts("Reviews"));
        let mut menu = Menu::rename("2".into(), known());
        assert_eq!(menu.note(), Some("New name of the layout Writing"));
        assert!(menu.accepts("WRITING") && !menu.accepts("debugging"));
    }
}
