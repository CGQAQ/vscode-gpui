//! The list that stands in for the file dialog of the system. The path is
//! typed, and the rows below complete it.
use super::{
    Ask, Kind,
    computer::{Computer, parent},
};
use crate::disk;
use crate::workbench::locale::{phrase, say};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Clone)]
pub(in crate::workbench) struct Row {
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
}

/// What the text field has to show after a change.
#[derive(Debug, PartialEq)]
pub(in crate::workbench) struct Field {
    pub text: String,
    pub selection: Range<usize>,
}

#[derive(Debug, PartialEq)]
pub(in crate::workbench) enum Step {
    Stay(Option<Field>),
    Done(PathBuf),
}

#[derive(Clone)]
pub(in crate::workbench) struct Dialog {
    pub ask: Ask,
    pub rows: Vec<Row>,
    /// The row that Enter opens. Without one, the text counts.
    pub active: Option<usize>,
    pub dots: bool,
    pub error: Option<String>,
    /// Has to be confirmed before the path is used.
    pub question: Option<(PathBuf, String)>,
    pub answer: Option<async_channel::Sender<Vec<PathBuf>>>,
    pub on: Computer,
    /// Questions to another computer that are on their way, and whether the
    /// user has accepted the path meanwhile.
    pub busy: Option<Instant>,
    pub accepts: bool,
    pub id: u64,
    folder: PathBuf,
    /// The name for the new file. It moves along to other folders.
    name: Option<String>,
    /// The text that this list wrote itself.
    shown: String,
    /// Nothing below this path exists.
    bad: Option<String>,
}

fn starts_with(text: &str, start: &str) -> bool {
    let mut text = text.chars().flat_map(char::to_lowercase);
    let mut start = start.chars().flat_map(char::to_lowercase);
    start.all(|c| text.next() == Some(c))
}

/// These wait for an answer if the path is on another computer.
fn exists(path: &Path) -> bool {
    disk::metadata(path).is_ok()
}

fn is_dir(path: &Path) -> bool {
    disk::metadata(path).is_ok_and(|meta| meta.folder)
}

impl Dialog {
    /// Nothing has been listed yet.
    pub fn new(ask: Ask, on: Computer, dots: bool) -> Self {
        let folder = ask.folder.clone();
        let name = ask.name.clone();
        Self {
            ask,
            rows: vec![],
            active: None,
            dots,
            error: None,
            question: None,
            answer: None,
            on,
            busy: None,
            accepts: false,
            id: 0,
            folder,
            name,
            shown: String::new(),
            bad: None,
        }
    }

    pub fn open(&mut self) {
        self.list(self.folder.clone());
    }

    fn save(&self) -> bool {
        self.ask.kind == Kind::Save
    }

    /// The start of the dialog. `select` lets typing replace the whole path.
    pub fn field(&mut self, select: bool) -> Field {
        let mut field = self.folder_field();
        let end = field.text.len();
        if let Some(name) = &self.name {
            let stem = Path::new(name).file_stem().map_or(0, |stem| stem.len());
            field.selection = end - name.len()..end - name.len() + stem;
        } else if select && !self.save() {
            field.selection = 0..end;
        }
        field
    }

    fn folder_field(&mut self) -> Field {
        let mut text = self.on.inside(&self.folder);
        let at = text.len();
        text.push_str(self.name.as_deref().unwrap_or_default());
        self.write(text, at..at)
    }

    fn write(&mut self, text: String, selection: Range<usize>) -> Field {
        self.shown.clone_from(&text);
        Field { text, selection }
    }

    /// Show what is in a folder.
    fn list(&mut self, folder: PathBuf) {
        let files = self.ask.kind != Kind::Folder;
        let items = disk::items_now(&folder);
        if let (Err(error), Some(_)) = (&items, &self.on.there) {
            self.error = Some(error.to_string());
        }
        let mut rows: Vec<_> = (items.into_iter().flatten())
            .filter_map(|item| {
                let path = item.path;
                let name = path.file_name()?.to_string_lossy().into_owned();
                // Another computer says at once where a link leads.
                let link = item.link && self.on.there.is_none();
                let folder = item.folder || (link && is_dir(&path));
                let shown = folder || (files && self.wanted(&name));
                (shown && (self.dots || !name.starts_with('.'))).then_some(Row {
                    name,
                    path,
                    folder,
                })
            })
            .collect();
        rows.sort_by_cached_key(|row| (!row.folder, row.name.to_lowercase()));
        if let Some(path) = parent(&folder) {
            rows.insert(
                0,
                Row {
                    name: "..".into(),
                    path,
                    folder: true,
                },
            );
        }
        self.rows = rows;
        self.folder = folder;
        self.active = None;
        self.bad = None;
    }

    /// Whether a file has one of the types that were asked for.
    fn wanted(&self, name: &str) -> bool {
        let types = &self.ask.types;
        let name = name.to_lowercase();
        types.is_empty()
            || (types.iter()).any(|kind| kind == "*" || name.ends_with(&format!(".{kind}")))
    }

    pub fn show_dots(&mut self, dots: bool) {
        self.dots = dots;
        self.list(self.folder.clone());
    }

    /// Whether this text needs the rows of another folder.
    pub fn leaves_folder(&self, text: &str) -> bool {
        let folder = self.on.split(text).0;
        text.contains('~') || folder.is_none_or(|folder| !self.on.same(&folder, &self.folder))
    }

    /// Someone typed. The result replaces the text.
    pub fn typed(&mut self, text: &str) -> Option<Field> {
        if text == self.shown {
            return None;
        }
        self.shown = text.to_owned();
        self.error = None;
        self.question = None;
        self.active = None;
        let bad = self
            .bad
            .as_deref()
            .is_some_and(|bad| starts_with(text, bad));
        let on = self.on.clone();
        let separator = |c| on.separates(c);
        let home = self.on.home.clone().filter(|_| {
            text.starts_with('~') && (text.len() == 1 || text[1..].starts_with(separator))
                || (bad && text.ends_with('~'))
        });
        if let Some(home) = home {
            let rest = text.strip_prefix('~').unwrap_or_default();
            let whole = on.inside(&home) + rest.trim_start_matches(separator);
            let (folder, name) = on.split(&whole);
            if let Some(folder) = folder.filter(|folder| is_dir(folder)) {
                self.list(folder);
                let mut text = on.inside(&self.folder);
                text.push_str(if name.is_empty() {
                    self.name.as_deref().unwrap_or_default()
                } else {
                    name
                });
                let end = text.len();
                return Some(self.write(text, end..end));
            }
            return None;
        }
        if cfg!(windows) && on.there.is_none() && text == "\\" {
            let root = self.folder.ancestors().last().map(Path::to_owned);
            self.list(root.unwrap_or_default());
            return Some(self.folder_field());
        }
        if bad {
            return None;
        }
        let (folder, name) = on.split(text);
        let shows = |folder: &Path| (on.split(text).0).is_some_and(|it| on.same(&it, folder));
        if !shows(&self.folder) {
            if let Some(folder) = folder.filter(|folder| is_dir(folder)) {
                self.list(folder);
            } else if name.is_empty() && !text.is_empty() {
                self.error = Some(
                    say("The path does not exist. Use ~ to go to your home directory.").into(),
                );
                self.bad = Some(text.to_owned());
                return None;
            }
        }
        if !shows(&self.folder) || name.is_empty() || name == ".." {
            return None;
        }
        let found = self
            .rows
            .iter()
            .position(|row| row.name != ".." && starts_with(&row.name, name));
        match found {
            // The name of a new file may start like that of an old one.
            Some(row) if self.rows[row].folder || self.name.is_none() => self.active = Some(row),
            Some(_) => {}
            None if self.name.is_some() && Path::new(name).extension().is_some() => {
                self.name = Some(name.to_owned());
            }
            None => {}
        }
        None
    }

    /// The arrow keys went to a row. Its name completes the path.
    pub fn moved(&mut self, row: usize) -> Option<Field> {
        let name = match self.rows.get(row)?.name.as_str() {
            ".." => "",
            name => name,
        };
        let mut text = self.on.inside(&self.folder);
        let at = text.len();
        text.push_str(name);
        self.error = None;
        self.question = None;
        self.active = Some(row);
        let end = text.len();
        Some(self.write(text, at..end))
    }

    /// Enter, a click on a row, or the button.
    pub fn accept(&mut self, text: &str) -> Step {
        if let Some((path, _)) = self.question.take() {
            return self.confirmed(path);
        }
        if let Some(row) = self.active.and_then(|row| self.rows.get(row)) {
            let path = row.path.clone();
            if row.folder {
                self.list(path);
                return Step::Stay(Some(self.folder_field()));
            }
            return self.check(path);
        }
        let (folder, name) = self.on.split(text.trim_end());
        let mut name = name.to_owned();
        if self.save()
            && let Some(kind) = self.ask.types.first().filter(|kind| *kind != "*")
            && !name.is_empty()
            && !self.wanted(&name)
        {
            name = format!("{name}.{kind}");
        }
        let path = folder.and_then(|folder| self.on.join(&folder, &name));
        match path {
            Some(path) => self.check(path),
            None => {
                self.error = Some("Please enter a valid path.".into());
                Step::Stay(None)
            }
        }
    }

    /// The path is good, or a message or a question says what isn't.
    fn check(&mut self, path: PathBuf) -> Step {
        let name = crate::document::name(&path);
        let parent = parent(&path).unwrap_or_default();
        let ask = |path: &Path, text: String| Some((path.to_owned(), text));
        let create = |name: String| {
            format!("The folder {name} does not exist. Would you like to create it?")
        };
        let valid = crate::workspace::operations::validate_name(&name).is_ok();
        if self.save() {
            if is_dir(&path) {
                self.error = Some("The folder already exists. Please use a new file name.".into());
            } else if exists(&path) {
                let text = format!("{name} already exists. Are you sure you want to overwrite it?");
                self.question = ask(&path, phrase(&text).into_owned());
            } else if !valid {
                self.error = Some("Please enter a valid file name.".into());
            } else if !exists(&parent) {
                let folder = crate::document::name(&parent);
                self.question = ask(&path, create(folder));
            } else if !is_dir(&parent) {
                self.error = Some("Please enter a path that exists.".into());
            } else {
                return Step::Done(path);
            }
        } else if !exists(&path) {
            let above = path.ancestors().skip(1).find(|folder| exists(folder));
            if self.ask.kind == Kind::Folder && valid && above.is_some_and(is_dir) {
                self.question = ask(&path, create(name));
            } else {
                self.error = Some("Please enter a path that exists.".into());
            }
        } else if self.ask.kind == Kind::File && is_dir(&path) {
            self.error = Some("Please select a file.".into());
        } else if self.ask.kind == Kind::Folder && !is_dir(&path) {
            self.error = Some("Please select a folder.".into());
        } else {
            return Step::Done(path);
        }
        Step::Stay(None)
    }

    fn confirmed(&mut self, path: PathBuf) -> Step {
        let folder = if self.save() {
            path.parent()
        } else {
            Some(path.as_path())
        };
        if let Some(folder) = folder.filter(|folder| !exists(folder))
            && let Err(error) = disk::make_folders(folder)
        {
            self.error = Some(format!("Could not create folder: {error}"));
            return Step::Stay(None);
        }
        Step::Done(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::MAIN_SEPARATOR};

    fn ask(kind: Kind, folder: &Path) -> Ask {
        Ask::new(kind, folder.to_owned())
    }

    fn scratch() -> (tempfile::TempDir, PathBuf) {
        let scratch = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(scratch.path()).unwrap();
        for folder in ["alpha", "beta/deep", ".git"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in ["apple.txt", "Banana.txt", ".env", "beta/leaf.rs"] {
            fs::write(root.join(file), "").unwrap();
        }
        (scratch, root)
    }

    fn opened(ask: Ask, dots: bool) -> Dialog {
        let mut dialog = Dialog::new(ask, Computer::here(), dots);
        dialog.open();
        dialog
    }

    fn inside(folder: &Path) -> String {
        Computer::here().inside(folder)
    }

    fn names(dialog: &Dialog) -> String {
        let names = dialog.rows.iter().map(|row| row.name.as_str());
        names.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn typing_goes_through_folders_and_finds_names() {
        let (_scratch, root) = scratch();
        let mut dialog = opened(ask(Kind::File, &root), true);
        assert_eq!(
            names(&dialog),
            ".. .git alpha beta .env apple.txt Banana.txt"
        );
        let start = dialog.field(false);
        assert_eq!(start.text, inside(&root));
        assert_eq!(start.selection, start.text.len()..start.text.len());
        assert_eq!(dialog.field(true).selection, 0..start.text.len());
        // The dialog doesn't answer to its own text.
        assert_eq!(dialog.typed(&start.text), None);

        let typed = format!("{}bA", start.text);
        assert_eq!(dialog.typed(&typed), None);
        assert_eq!(dialog.active, Some(6));
        assert_eq!(dialog.accept(&typed), Step::Done(root.join("Banana.txt")));

        let typed = format!("{}beta/", start.text);
        dialog.typed(&typed);
        assert_eq!(names(&dialog), ".. deep leaf.rs");
        assert_eq!((dialog.active, &dialog.error), (None, &None));
        assert_eq!(dialog.accept(&typed), Step::Stay(None));
        assert_eq!(dialog.error.as_deref(), Some("Please select a file."));

        // A path that doesn't exist is reported once, and Home leads out.
        let typed = format!("{}gone/", start.text);
        dialog.typed(&typed);
        assert!(dialog.error.is_some());
        dialog.typed(&format!("{typed}more/"));
        assert_eq!(dialog.error, None);
        let home = dialog.typed(&format!("{typed}~")).unwrap();
        assert_eq!(home.text, inside(&std::env::home_dir().unwrap()));

        dialog.show_dots(false);
        dialog.typed(&start.text);
        assert_eq!(names(&dialog), ".. alpha beta apple.txt Banana.txt");
    }

    #[test]
    fn arrows_complete_the_path_and_enter_opens_a_folder() {
        let (_scratch, root) = scratch();
        let mut dialog = opened(ask(Kind::Folder, &root), false);
        assert_eq!(names(&dialog), ".. alpha beta");
        let start = dialog.field(false).text;
        let field = dialog.moved(2).unwrap();
        assert_eq!(field.text, format!("{start}beta"));
        assert_eq!(&field.text[field.selection], "beta");
        let Step::Stay(Some(field)) = dialog.accept(&format!("{start}beta")) else {
            panic!("the folder opens");
        };
        assert_eq!(field.text, inside(&root.join("beta")));
        assert_eq!(names(&dialog), ".. deep");
        // Without a row, Enter takes the folder itself.
        assert_eq!(dialog.accept(&field.text), Step::Done(root.join("beta")));
        assert_eq!(dialog.moved(0).unwrap().text, field.text);
        assert!(matches!(dialog.accept(&field.text), Step::Stay(Some(_))));
        assert_eq!(names(&dialog), ".. alpha beta");

        let typed = format!("{start}new");
        dialog.typed(&typed);
        assert_eq!(dialog.accept(&typed), Step::Stay(None));
        let question = &dialog.question.as_ref().unwrap().1;
        assert_eq!(
            question,
            "The folder new does not exist. Would you like to create it?"
        );
        assert!(!root.join("new").exists());
        assert_eq!(dialog.accept(&typed), Step::Done(root.join("new")));
        assert!(root.join("new").is_dir());
    }

    #[test]
    fn a_new_file_keeps_its_name_and_asks_before_it_replaces_another() {
        let (_scratch, root) = scratch();
        let mut dialog = opened(
            Ask {
                name: Some("notes.txt".into()),
                ..ask(Kind::Save, &root)
            },
            false,
        );
        let field = dialog.field(true);
        assert_eq!(&field.text[field.selection.clone()], "notes");
        let start = field.text.strip_suffix("notes.txt").unwrap().to_owned();
        dialog.moved(1);
        let Step::Stay(Some(field)) = dialog.accept("") else {
            panic!("the folder opens");
        };
        assert!(
            field
                .text
                .ends_with(&format!("alpha{MAIN_SEPARATOR}notes.txt"))
        );
        assert_eq!(
            dialog.accept(&field.text),
            Step::Done(root.join("alpha").join("notes.txt"))
        );

        let typed = format!("{start}apple.txt");
        dialog.typed(&typed);
        assert_eq!(dialog.active, None);
        assert_eq!(dialog.accept(&typed), Step::Stay(None));
        let question = &dialog.question.as_ref().unwrap().1;
        assert!(question.starts_with("apple.txt already exists."));
        // More typing takes the question back.
        dialog.typed(&format!("{start}apple.tx"));
        assert!(dialog.question.is_none());

        let typed = format!("{start}one/two/new.txt");
        dialog.typed(&typed);
        dialog.accept(&typed);
        assert!(dialog.question.as_ref().unwrap().1.contains("folder two "));
        let path = root.join("one").join("two").join("new.txt");
        assert_eq!(dialog.accept(&typed), Step::Done(path));
        assert!(root.join("one/two").is_dir());

        let typed = format!("{start}alpha");
        dialog.typed(&typed);
        dialog.active = None;
        dialog.accept(&typed);
        assert!(dialog.error.as_ref().unwrap().contains("already exists"));
    }

    #[test]
    fn a_file_gets_the_type_that_was_asked_for() {
        let (_scratch, root) = scratch();
        let types = vec!["code-workspace".to_owned()];
        let types = |kind| Ask {
            types: types.clone(),
            ..ask(kind, &root)
        };
        let mut dialog = opened(types(Kind::Save), false);
        assert_eq!(names(&dialog), ".. alpha beta");
        let typed = format!("{}Demo", dialog.field(false).text);
        dialog.typed(&typed);
        assert_eq!(
            dialog.accept(&typed),
            Step::Done(root.join("Demo.code-workspace"))
        );
        fs::write(root.join("A.CODE-workspace"), "").unwrap();
        let dialog = opened(types(Kind::File), false);
        assert_eq!(names(&dialog), ".. alpha beta A.CODE-workspace");
    }
}
