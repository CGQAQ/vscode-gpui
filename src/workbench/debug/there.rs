//! Files of another computer that a list or a text of the debugger names.
//! Nobody can look at them while the window is drawn. So the first time there
//! is no answer, and the window is drawn again once it has come.
use super::*;
use crate::{disk, remote, workbench::distant::shells::folder_from};
use gpui::Task;

/// Lines of larger files aren't shown.
const LARGEST: u64 = 1 << 20;
/// Then the oldest answers don't matter any more.
const MOST: usize = 4096;

type Lines = std::sync::Arc<Vec<String>>;

#[derive(Clone, Debug, PartialEq)]
enum Want {
    File(PathBuf),
    Text(PathBuf),
}

enum Found {
    File(PathBuf, bool),
    Text(PathBuf, Lines),
}

/// What is known by now. None is on its way.
#[derive(Default)]
pub(in crate::workbench) struct Known {
    files: HashMap<PathBuf, Option<bool>>,
    texts: HashMap<PathBuf, Option<Lines>>,
    wanted: Vec<Want>,
    call: Option<async_channel::Sender<()>>,
    looks: Option<Task<()>>,
}

impl Want {
    async fn look(self) -> Found {
        match self {
            Self::File(path) => {
                let is_file = disk::look(&path).await.is_ok_and(|meta| meta.file);
                Found::File(path, is_file)
            }
            Self::Text(path) => {
                let file = disk::load(path.clone(), LARGEST).await;
                let text = disk::with(file, || disk::read(&path, LARGEST)).unwrap_or_default();
                let text = String::from_utf8_lossy(&text);
                Found::Text(path, Lines::new(text.lines().map(str::to_owned).collect()))
            }
        }
    }
}

impl Known {
    fn want(&mut self, want: Want) {
        self.wanted.push(want);
        if let Some(call) = &self.call {
            let _ = call.try_send(());
        }
    }

    fn is_file(&mut self, path: &Path) -> Option<bool> {
        if let Some(known) = self.files.get(path) {
            return *known;
        }
        if self.files.len() >= MOST {
            self.files.clear();
        }
        self.files.insert(path.to_owned(), None);
        self.want(Want::File(path.to_owned()));
        None
    }

    /// The lines of a file. Without any it can't be read.
    pub(in crate::workbench) fn text(&mut self, path: &Path) -> Option<Lines> {
        if let Some(known) = self.texts.get(path) {
            return known.clone();
        }
        self.texts.insert(path.to_owned(), None);
        self.want(Want::Text(path.to_owned()));
        None
    }

    fn arrived(&mut self, found: Found) {
        match found {
            Found::File(path, is_file) => self.files.insert(path, Some(is_file)).map(|_| ()),
            Found::Text(path, lines) => self.texts.insert(path, Some(lines)).map(|_| ()),
        };
    }

    /// These files are other ones now.
    pub(in crate::workbench) fn forget(&mut self, which: impl Fn(&Path) -> bool) {
        self.files
            .retain(|path, known| known.is_none() || !which(path));
        self.texts
            .retain(|path, known| known.is_none() || !which(path));
    }
}

/// A path as a program over there writes it.
fn path_there(root: &Path, home: Option<&Path>, text: &str) -> Option<PathBuf> {
    let text = match remote::on_windows(root) {
        true => text.replace('\\', "/"),
        false => text.to_owned(),
    };
    match text.as_bytes().first()? {
        b'~' => Some(home?.join(text[1..].trim_start_matches('/'))),
        b'.' => folder_from(root, &text),
        _ if text.starts_with("//") => None,
        _ => match remote::authority(root) {
            Some(authority) => remote::shells::folder(authority, &text),
            None => remote::beside(root, &text),
        },
    }
}

impl Workbench {
    /// Links in a text of a program over there, and whether that are all.
    pub(super) fn links_there(&self, text: &str) -> (links::Links, bool) {
        let root = &self.workspace.root;
        let home = self.distant.home.as_deref();
        let mut all = true;
        let found = links::find(text, remote::on_windows(root), &mut |text| {
            let path = path_there(root, home, text)?;
            let is_file = self.debug.known.borrow_mut().is_file(&path);
            all &= is_file.is_some();
            is_file?.then_some(path)
        });
        (found, all)
    }

    /// Bring what the window has missed, as long as it is open.
    pub(in crate::workbench) fn look_for_debugger(&mut self, cx: &mut Context<Self>) {
        let (call, calls) = async_channel::bounded(1);
        let looks = cx.spawn(async move |this, cx| {
            while calls.recv().await.is_ok() {
                let looks = this.update(cx, |app, cx| {
                    let wanted = std::mem::take(&mut app.debug.known.borrow_mut().wanted);
                    let looks = wanted.into_iter();
                    let looks = looks.map(|want| cx.background_spawn(want.look()));
                    looks.collect::<Vec<_>>()
                });
                let Ok(looks) = looks else {
                    return;
                };
                let mut found = vec![];
                for look in looks {
                    found.push(look.await);
                }
                let shown = this.update(cx, |app, cx| {
                    for found in found {
                        app.debug.known.borrow_mut().arrived(found);
                    }
                    app.link_exception();
                    app.fill_result_frames(cx);
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        });
        let known = self.debug.known.get_mut();
        (known.call, known.looks) = (Some(call), Some(looks));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_asked_for_only_once() {
        let mut known = Known::default();
        let path = remote::path("test+box", "/work/a.js").unwrap();
        assert_eq!(known.is_file(&path), None);
        assert_eq!(known.is_file(&path), None);
        assert_eq!(known.wanted, [Want::File(path.clone())]);
        known.forget(|_| true);
        assert_eq!(known.files.len(), 1);
        known.arrived(Found::File(path.clone(), true));
        assert_eq!(known.is_file(&path), Some(true));
        assert_eq!(known.text(&path), None);
        known.arrived(Found::Text(path.clone(), Lines::new(vec!["one".into()])));
        assert_eq!(known.text(&path).unwrap()[0], "one");
        known.forget(|found| found == path);
        assert_eq!((known.is_file(&path), known.text(&path)), (None, None));
        assert_eq!(known.wanted.len(), 4);
    }

    #[test]
    fn a_program_names_files_of_its_own_computer() {
        let root = remote::path("test+box", "/work").unwrap();
        let home = remote::path("test+box", "/home/me").unwrap();
        let there = |text| remote::there(&path_there(&root, Some(&home), text)?);
        assert_eq!(there("/work/a.js").as_deref(), Some("/work/a.js"));
        assert_eq!(there("./b.js").as_deref(), Some("/work/b.js"));
        assert_eq!(there("~/c.js").as_deref(), Some("/home/me/c.js"));
        assert_eq!(there("//host/c.js"), None);
        assert_eq!(path_there(&root, None, "~/c.js"), None);
        let root = remote::path("test+box", "/c:/work").unwrap();
        let path = path_there(&root, None, "C:\\work\\sub\\a.js").unwrap();
        assert_eq!(path, root.join("sub").join("a.js"));
        let path = path_there(&root, None, ".\\a.js").unwrap();
        assert_eq!(path, root.join("a.js"));
    }
}
