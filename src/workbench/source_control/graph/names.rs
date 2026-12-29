//! Which branches and tags the graph starts from, and the list to choose them.
use super::*;
use crate::workbench::locale::say;
use repository::graph::Kind;

/// Belongs to one repository.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::workbench) enum Filter {
    /// The current branch, its remote one and the one that it comes from.
    #[default]
    Auto,
    All,
    Names(Vec<String>),
}

impl Filter {
    pub fn names(&self, refs: &Refs) -> Vec<Ref> {
        match self {
            Self::Auto => refs.current(),
            Self::All => refs.all.clone(),
            Self::Names(names) => {
                let found = names.iter().filter_map(|name| refs.find(name));
                found.cloned().collect()
            }
        }
    }

    /// Forget names that are gone. Without any, the current ones show.
    pub fn settle(&mut self, refs: &Refs) {
        if let Self::Names(names) = self {
            names.retain(|name| refs.find(name).is_some());
            if names.is_empty() {
                *self = Self::Auto;
            }
        }
    }

    pub fn label(&self, refs: &Refs) -> String {
        match self {
            Self::Auto => say("Auto").into(),
            Self::All => say("All").into(),
            Self::Names(names) => match &names[..] {
                [id] => refs
                    .find(id)
                    .map_or_else(String::new, |name| name.name.clone()),
                names => format!("{} Items", names.len()),
            },
        }
    }

    pub fn tip(&self, refs: &Refs) -> String {
        if *self == Self::All {
            return say("All history item references").into();
        }
        let names = self.names(refs).into_iter().map(|name| name.name);
        names.collect::<Vec<_>>().join(", ")
    }
}

const ALL: usize = 0;
const AUTO: usize = 1;

/// The list of names, with a check beside those that are shown.
pub(in crate::workbench) struct Menu {
    names: Vec<Ref>,
    pub checked: BTreeSet<usize>,
    /// Names that were chosen when the list opened. They come first.
    first: usize,
}

impl Menu {
    pub fn new(filter: &Filter, refs: &Refs) -> Self {
        let mut names = refs.all.clone();
        names.sort_by_key(|name| name.kind as u8);
        let mut first = 0;
        let checked = match filter {
            Filter::All => [ALL].into(),
            Filter::Auto => [AUTO].into(),
            Filter::Names(chosen) => {
                names.sort_by_key(|name| !chosen.contains(&name.id));
                first = names
                    .iter()
                    .filter(|name| chosen.contains(&name.id))
                    .count();
                (2..2 + first).collect()
            }
        };
        Self {
            names,
            checked,
            first,
        }
    }

    /// Number, title, detail, and the name of the group that starts there.
    pub fn rows(&self) -> Vec<(usize, String, String, Option<&'static str>)> {
        let mut rows = vec![
            (
                ALL,
                say("All").into(),
                say("All history item references").into(),
                None,
            ),
            (
                AUTO,
                say("Auto").into(),
                say("Current history item reference(s)").into(),
                None,
            ),
        ];
        let mut last = None;
        for (ix, name) in self.names.iter().enumerate() {
            let commit = &name.commit[..7.min(name.commit.len())];
            let (group, detail) = match name.kind {
                Kind::Remote => ("remote branches", format!("Remote branch at {commit}")),
                Kind::Tag => ("tags", format!("Tag at {commit}")),
                _ => ("branches", commit.to_owned()),
            };
            let group = if ix < self.first { "" } else { group };
            let starts = last != Some(group);
            last = Some(group);
            rows.push((ix + 2, name.name.clone(), detail, starts.then_some(group)));
        }
        rows
    }

    /// All and Auto stand for themselves.
    pub fn toggle(&mut self, row: usize) {
        if self.checked.remove(&row) {
            return;
        }
        if row <= AUTO {
            self.checked.clear();
        } else {
            self.checked.retain(|row| *row > AUTO);
        }
        self.checked.insert(row);
    }

    /// Nothing without a check.
    pub fn filter(&self) -> Option<Filter> {
        if self.checked.contains(&ALL) {
            return Some(Filter::All);
        }
        if self.checked.contains(&AUTO) {
            return Some(Filter::Auto);
        }
        let names = self
            .checked
            .iter()
            .filter_map(|row| self.names.get(row - 2));
        let names: Vec<_> = names.map(|name| name.id.clone()).collect();
        (!names.is_empty()).then_some(Filter::Names(names))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs() -> Refs {
        let name = |id: &str, name: &str, kind| Ref {
            id: id.into(),
            name: name.into(),
            kind,
            commit: "0123456789".into(),
        };
        let all = vec![
            name("refs/tags/v1", "v1", Kind::Tag),
            name("refs/heads/main", "main", Kind::Branch),
            name("refs/heads/work", "work", Kind::Branch),
        ];
        Refs {
            head: Some(all[1].clone()),
            all,
            ..Default::default()
        }
    }

    fn ids(names: Vec<Ref>) -> Vec<String> {
        names.into_iter().map(|name| name.name).collect()
    }

    #[test]
    fn a_filter_forgets_names_that_are_gone() {
        let refs = refs();
        let names = |all: &[&str]| Filter::Names(all.iter().map(|id| (*id).into()).collect());
        assert_eq!(ids(Filter::Auto.names(&refs)), ["main"]);
        assert_eq!(ids(Filter::All.names(&refs)).len(), 3);
        let mut work = names(&["refs/heads/work", "refs/heads/gone"]);
        assert_eq!(work.label(&refs), "2 Items");
        work.settle(&refs);
        assert_eq!(work, names(&["refs/heads/work"]));
        assert_eq!(ids(work.names(&refs)), ["work"]);
        let mut gone = names(&["refs/heads/gone"]);
        gone.settle(&refs);
        assert_eq!(gone, Filter::Auto);
        assert_eq!(names(&["refs/tags/v1"]).label(&refs), "v1");
        assert_eq!(Filter::Auto.tip(&refs), "main");
        let saved = serde_json::to_string(&work).unwrap();
        assert_eq!(serde_json::from_str::<Filter>(&saved).unwrap(), work);
    }

    #[test]
    fn all_and_auto_are_chosen_alone() {
        let refs = refs();
        let mut menu = Menu::new(&Filter::Auto, &refs);
        let titles: Vec<_> = menu.rows().into_iter().map(|row| (row.1, row.3)).collect();
        let row = |title: &str, group| (title.to_owned(), group);
        assert_eq!(
            titles,
            [
                row("All", None),
                row("Auto", None),
                row("main", Some("branches")),
                row("work", None),
                row("v1", Some("tags")),
            ]
        );
        menu.toggle(3);
        menu.toggle(4);
        assert_eq!(menu.checked, [3, 4].into());
        let chosen = menu.filter().unwrap();
        assert_eq!(chosen.label(&refs), "2 Items");
        menu.toggle(ALL);
        assert_eq!(menu.filter(), Some(Filter::All));
        menu.toggle(ALL);
        assert_eq!(menu.filter(), None);
        // What was chosen comes first the next time.
        let menu = Menu::new(&chosen, &refs);
        assert_eq!((menu.checked.len(), menu.first), (2, 2));
        assert_eq!(menu.rows()[4].3, Some("branches"));
        assert_eq!(menu.filter(), Some(chosen));
    }
}
