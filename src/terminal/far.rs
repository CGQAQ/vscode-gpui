//! A terminal whose program runs on another computer. It shows the text as
//! any other does, and never looks at files or processes of this computer.
use super::*;
use crate::{
    disk,
    remote::{
        self,
        link::Link,
        shells::{self, Far, Kept, Order},
    },
};

/// What a terminal there starts with.
pub struct Start {
    pub link: Arc<Link>,
    pub order: Order,
    /// The folder of the window, or where the shell starts, as a path here.
    pub folder: PathBuf,
    pub windows: bool,
    pub home: Option<PathBuf>,
    /// The terminal shows it above the text of the program.
    pub message: Option<String>,
    /// Someone can start the program again after it has ended.
    pub again: bool,
    /// The extension host reads all of its output, and says when the terminal goes.
    pub task: bool,
    /// Only go on with the program that the order names.
    pub found: bool,
}

/// Where the program of a terminal is.
#[derive(Clone)]
pub(super) struct There {
    pub far: Far,
    pub place: Place,
}

/// A computer with its own paths.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    authority: String,
    pub windows: bool,
    /// As it is written over there.
    pub home: Option<PathBuf>,
}

/// A path as programs over there write it.
fn written(path: &Path) -> Option<PathBuf> {
    remote::is(path).then(|| remote::label(path).into())
}

impl Place {
    /// A path that a program over there wrote, as a path here.
    pub fn path(&self, path: &Path) -> Option<PathBuf> {
        shells::folder(&self.authority, &path.to_str()?.replace('\\', "/"))
    }

    /// The same computer as that of this path.
    pub fn of(path: &Path) -> Option<Self> {
        Some(Self {
            authority: remote::authority(path)?.into(),
            windows: remote::on_windows(path),
            home: None,
        })
    }

    /// What is on the disk over there. Never ask in the thread of the window.
    pub fn look(&self, path: &Path) -> Option<bool> {
        Some(disk::metadata(&self.path(path)?).ok()?.folder)
    }
}

impl Start {
    fn program(&self) -> &str {
        self.order.shell.path.as_deref().unwrap_or_default()
    }

    fn args(&self) -> Vec<String> {
        match &self.order.shell.args {
            Value::String(line) => vec![line.clone()],
            args => (args.as_array().into_iter().flatten())
                .filter_map(|arg| Some(arg.as_str()?.to_owned()))
                .collect(),
        }
    }

    fn place(&self) -> Place {
        Place {
            authority: self.link.authority.clone(),
            windows: self.windows,
            home: self.home.as_deref().and_then(written),
        }
    }
}

/// A program that has just been asked for.
pub(super) struct Begun {
    pub session: Session,
    pub changed: async_channel::Receiver<Vec<u8>>,
    news: async_channel::Receiver<()>,
}

impl Session {
    fn spawn_there(text: &str, start: &Start, size: PtySize, stream: OutputStream) -> Begun {
        let (link, order) = (&start.link, &start.order);
        let (far, output, news) = match order.kept.filter(|_| start.found) {
            Some(kept) => Far::find(link, kept, size),
            None => Far::open(link, order, start.again, size),
        };
        let there = There {
            far: far.clone(),
            place: start.place(),
        };
        let (session, changed) = Self::run(
            text,
            size,
            Ends {
                master: Master::There(there),
                child: Box::new(far.clone()),
                reader: Box::new(output),
                writer: Box::new(far),
                slave: None,
            },
            stream,
        );
        Begun {
            session,
            changed,
            news,
        }
    }

    pub(super) fn there(&self) -> Option<&There> {
        match &self.master {
            Some(Master::There(there)) => Some(there),
            _ => None,
        }
    }
}

impl Terminal {
    /// Start a program on another computer.
    pub fn open_there(
        start: &Start,
        past: Option<Past>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let size = past.as_ref().map(Past::size).unwrap_or_default();
        let text = past
            .as_ref()
            .map(|past| past.replay(size.rows, start.windows));
        let text = text.unwrap_or_default() + start.message.as_deref().unwrap_or_default();
        let stream = match start.task {
            true => OutputStream::Required,
            false => OutputStream::events(false),
        };
        let begun = Session::spawn_there(&text, start, size, stream);
        let folder = start.again.then(|| start.folder.clone());
        let terminal = Self::from_session(folder, begun.session, Some(begun.changed), window, cx);
        terminal.update(cx, |term, cx| {
            term.past = past;
            term.began_there(start);
            term.session.task = start.task;
            term.run = term.run.take().filter(|_| !start.task);
            Self::hear_news(begun.news, 0, cx);
        });
        terminal
    }

    /// A program that the debugger wants. Nobody else hears what it prints.
    pub fn debug_there(start: &Start, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let terminal = Self::open_there(start, None, window, cx);
        terminal.update(cx, |term, _| {
            term.session.task = true;
            term.session.stream = OutputStream::Private;
        });
        terminal
    }

    /// The number over there, even if the program has ended.
    pub fn last_number(&self) -> Option<u32> {
        self.session.there()?.far.facts().pid
    }

    /// The same after its program has ended.
    pub fn restart_there(&mut self, start: &Start, cx: &mut Context<Self>) {
        if self.restart_dir.is_none() || self.session.child.is_some() {
            return;
        }
        let size = self.size();
        let text = match self.past.as_ref().filter(|_| self.untouched()) {
            Some(past) => past.replay(size.rows, start.windows),
            None => String::new(),
        };
        let stream = self.session.stream.clone();
        let begun = Session::spawn_there(&text, start, size, stream);
        self.replace_session(begun.session, text.is_empty(), cx);
        self.began_there(start);
        self.follow_session(begun.changed, cx);
        Self::hear_news(begun.news, self.turn, cx);
    }

    fn began_there(&mut self, start: &Start) {
        self.links.base = Some(start.folder.clone());
        let (program, args) = (start.program(), start.args());
        self.shell = Shell::named(Path::new(program), start.windows);
        self.run = Some(ending::Run::of(program, &args));
        self.program = program::Program::named(Path::new(program));
        self.program.args = args;
        let secret = &start.order.secret;
        self.trust((start.order.scripts && !secret.is_empty()).then(|| secret.clone()));
    }

    /// The number of the process, the program in front and whether it is busy
    /// come without output.
    fn hear_news(news: async_channel::Receiver<()>, turn: usize, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut started = false;
            while news.recv().await.is_ok() {
                let heard = this.update(cx, |this, cx| {
                    let Some(there) = this.session.there().filter(|_| this.turn == turn) else {
                        return;
                    };
                    let facts = there.far.facts();
                    if !facts.title.is_empty() {
                        this.program.rename(&facts.title);
                    }
                    if facts.pid.is_some() && !std::mem::replace(&mut started, true) {
                        cx.emit(Wish::Started);
                    }
                    cx.emit(Wish::Named);
                    cx.notify();
                });
                if heard.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// The other computer that the paths in the text belong to.
    pub(super) fn far_place(&self) -> Option<Place> {
        match self.session.there() {
            Some(there) => Some(there.place.clone()),
            None => Place::of(self.links.base.as_deref()?),
        }
    }

    pub fn is_far(&self) -> bool {
        self.session.there().is_some()
    }

    /// The other computer that the program runs on.
    pub fn authority(&self) -> Option<&str> {
        let there = self.session.there()?;
        Some(&there.place.authority)
    }

    /// The home folder of the user over there.
    pub fn home_there(&self) -> Option<PathBuf> {
        let place = &self.session.there()?.place;
        place.path(place.home.as_deref()?)
    }

    /// A folder in a variable that a shell over there told about.
    pub fn variable_folder(&self, name: &str) -> Option<PathBuf> {
        let value = self.variables()?.remove(name)?;
        self.session.there()?.place.path(Path::new(&value))
    }

    /// Whether the program runs on Windows, wherever that is.
    pub fn on_windows(&self) -> bool {
        self.far_place()
            .map_or(cfg!(windows), |place| place.windows)
    }

    /// The console of Windows is between the program and this terminal.
    pub(super) fn through_console(&self) -> bool {
        self.session.master.is_some() && self.on_windows()
    }

    /// Go on over a new connection.
    pub fn attach(&self, link: &Arc<Link>) {
        if let Some(there) = self.session.there() {
            there.far.attach(link);
        }
    }

    /// How another window finds a program over there.
    pub fn kept(&self) -> Option<Kept> {
        self.session.there()?.far.kept()
    }

    /// The same for the next start.
    pub fn spare(&self) -> Option<Kept> {
        self.session.there()?.far.spare()
    }

    /// The program over there goes on without this terminal.
    pub fn let_go(&self) {
        if let Some(there) = self.session.there() {
            there.far.let_go();
        }
    }

    /// The connection has ended, and there is no other one yet.
    pub fn give_up(&self) {
        if let Some(there) = self.session.there() {
            there.far.give_up();
        }
    }

    /// A folder that a program told, as a path here.
    pub(super) fn told_folder(&self, folder: &str) -> Option<PathBuf> {
        match self.far_place() {
            Some(place) => place.path(Path::new(folder)),
            None => Some(PathBuf::from(folder)).filter(|folder| folder.is_absolute()),
        }
    }

    /// How to write a path as one word for this shell.
    pub fn quote(&self, path: &Path) -> String {
        let there = written(path);
        let path = there.as_deref().unwrap_or(path).to_string_lossy();
        self.shell.quoted(&path, self.on_windows())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_go_to_the_computer_of_the_program() {
        let root = remote::path("ssh-remote+box", "/work").unwrap();
        let place = Place::of(&root).unwrap();
        assert!(!place.windows);
        let path = place.path(Path::new("/work/a.txt")).unwrap();
        assert_eq!(path, root.join("a.txt"));
        // The system of this computer has changed the slashes.
        assert_eq!(place.path(Path::new(r"\work\a.txt")).unwrap(), path);
        assert_eq!(place.path(Path::new("a.txt")), None);
        assert_eq!(place.look(&path), None);

        let root = remote::path("ssh-remote+box", "/c:/work").unwrap();
        let place = Place::of(&root).unwrap();
        assert!(place.windows);
        let path = place.path(Path::new(r"C:\work\a.txt")).unwrap();
        assert_eq!(path, root.join("a.txt"));
        assert_eq!(written(&path).unwrap(), Path::new("c:/work/a.txt"));
        assert_eq!(Place::of(Path::new("/work")), None);
    }
}
