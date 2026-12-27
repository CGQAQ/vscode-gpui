//! What tabs say after their names: the folder of a file, or as much of it as
//! it takes to tell two editors with one name apart.
use super::tab_style::Folder;
use super::*;
use std::collections::BTreeMap;
use std::path::MAIN_SEPARATOR_STR;

struct Tagged {
    name: String,
    /// The folder in the workspace, and all of it.
    notes: Option<[String; 2]>,
}

/// Only editors that share their name have a note.
fn apart(tabs: &[Tagged]) -> Vec<String> {
    let mut texts = vec![String::new(); tabs.len()];
    let mut names: BTreeMap<&str, Vec<(usize, &[String; 2])>> = BTreeMap::new();
    for (ix, tab) in tabs.iter().enumerate() {
        if let Some(notes) = &tab.notes {
            names.entry(&tab.name).or_default().push((ix, notes));
        }
    }
    for same in names.into_values().filter(|same| same.len() > 1) {
        // Two folders can have one name in the workspace.
        let is_twin = |a: &[String; 2], b: &[String; 2]| a[0] == b[0] && a[1] != b[1];
        let twins = same
            .iter()
            .any(|(_, a)| same.iter().any(|(_, b)| is_twin(a, b)));
        let mut folders: Vec<String> = vec![];
        for (_, notes) in &same {
            let folder = &notes[usize::from(twins)];
            if !folders.contains(folder) {
                folders.push(folder.clone());
            }
        }
        if folders.len() == 1 {
            continue;
        }
        let short = workspace::shorten(&folders, MAIN_SEPARATOR_STR);
        for (ix, notes) in same {
            let folder = &notes[usize::from(twins)];
            let place = folders.iter().position(|other| other == folder);
            texts[ix] = place.map_or_else(String::new, |place| short[place].clone());
        }
    }
    texts
}

impl Workbench {
    fn notes_of(&self, ix: usize) -> Option<[String; 2]> {
        let tab = &self.tabs[ix];
        if let Tab::Virtual(doc) = tab {
            return doc.description.clone().map(|text| [text.clone(), text]);
        }
        let Some(folder) = tab.named_file().and_then(Path::parent) else {
            let title = tab.title().to_owned();
            return (title != self.tab_name(ix)).then(|| [title.clone(), title]);
        };
        let label = self.workspace.project.label(folder);
        Some([label, workspace::full_label(folder)])
    }

    /// The text behind the name of each of these editors.
    pub(super) fn tab_notes(&self, tabs: &[usize], folder: Folder) -> Vec<Option<String>> {
        let filled = |text: String| Some(text).filter(|text| !text.is_empty());
        if folder == Folder::Ambiguous {
            let tagged = |ix: &usize| Tagged {
                name: self.tab_name(*ix),
                notes: self.notes_of(*ix),
            };
            let tabs: Vec<_> = tabs.iter().map(tagged).collect();
            return apart(&tabs).into_iter().map(filled).collect();
        }
        let note = |ix: &usize| {
            let name = self.tabs[*ix].named_file().and_then(Path::parent);
            let name = name.filter(|_| folder == Folder::Name);
            if let Some(name) = name.and_then(Path::file_name) {
                return filled(name.to_string_lossy().into_owned());
            }
            let [short, full] = self.notes_of(*ix)?;
            filled(if folder == Folder::Absolute {
                full
            } else {
                short
            })
        };
        tabs.iter().map(note).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editors_with_one_name_say_where_they_differ() {
        let path = |text: &str| text.replace('/', MAIN_SEPARATOR_STR);
        let tab = |name: &str, folder: &str| Tagged {
            name: name.into(),
            notes: Some([path(folder), path(&format!("/work/{folder}"))]),
        };
        let mut tabs = vec![
            tab("mod.rs", "app/view/src"),
            tab("mod.rs", "app/model/src"),
            tab("main.rs", "app"),
            tab("mod.rs", ""),
        ];
        let expected = ["…/view/…", "…/model/…", "", "./"].map(path);
        assert_eq!(apart(&tabs), expected);
        // The same file twice, and an editor without a folder.
        let twice = [tab("a", "app"), tab("a", "app")];
        assert_eq!(apart(&twice), ["", ""]);
        tabs.truncate(1);
        tabs.push(Tagged {
            name: "mod.rs".into(),
            notes: None,
        });
        assert_eq!(apart(&tabs), ["", ""]);
        // Two folders of the workspace have one name.
        let far = |folder: &str| Tagged {
            name: "a".into(),
            notes: Some(["app".into(), path(folder)]),
        };
        let expected = ["/one/…", "/two/…"].map(path);
        assert_eq!(apart(&[far("/one/app"), far("/two/app")]), expected);
    }
}
