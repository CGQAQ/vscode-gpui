//! `code` in a terminal of the other computer. The server there has a program
//! with this name, which asks the window with the terminal. It opens files and
//! folders of its computer, and changes the extensions there.
use super::*;
use crate::{
    cli::{self, MergePaths, StartupEditor, wait::Reply},
    remote::code::{Kind, Open, Order},
    windows::window_id,
    workbench::windows::{Place, arrivals},
};
use anyhow::{Context as _, Result};

mod extensions;

/// The program over there waits for one of these.
struct Answer {
    link: Arc<Link>,
    request: Option<u64>,
}

impl Answer {
    fn give(mut self, answer: Result<String>) {
        self.say(answer.map_err(|error| format!("{error:#}")));
    }

    fn say(&mut self, answer: Result<String, String>) {
        if let Some(request) = self.request.take() {
            self.link.answer_code(request, answer);
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        self.say(Err("The window has closed.".into()));
    }
}

fn there(uri: &str) -> Result<PathBuf> {
    remote::parse(uri).with_context(|| format!("“{uri}” isn't on another computer."))
}

/// The files of an order, as editors.
fn editors(open: &Open) -> Result<Vec<StartupEditor>> {
    let files = open
        .targets
        .iter()
        .filter(|target| target.kind == Kind::File);
    let files = files.map(|target| there(&target.uri));
    let files = files.collect::<Result<Vec<_>>>()?;
    let file = |path: PathBuf| match cli::goto_target(&path) {
        Ok((file, position)) if open.goto => StartupEditor::File(file.into(), position),
        _ => StartupEditor::File(path, None),
    };
    Ok(match &files[..] {
        [left, right, ..] if open.diff => vec![StartupEditor::Diff(left.clone(), right.clone())],
        [current, incoming, base, result] if open.merge => {
            vec![StartupEditor::Merge(Box::new(MergePaths {
                current: current.clone(),
                incoming: incoming.clone(),
                base: base.clone(),
                result: result.clone(),
            }))]
        }
        _ => files.into_iter().map(file).collect(),
    })
}

/// Which window gets a folder.
fn place(open: &Open, setting: &Value) -> Place {
    let new = match setting.as_str() {
        _ if open.fresh => true,
        Some("on") => true,
        Some("off") => false,
        _ => open.roams,
    };
    match new && !open.reuse {
        true => Place::New,
        false => Place::Same,
    }
}

impl Workbench {
    pub(super) fn code_there(
        &mut self,
        request: u64,
        order: Order,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.distant.link.clone() else {
            return;
        };
        let answer = Answer {
            link,
            request: Some(request),
        };
        match order {
            Order::Open(open) => {
                // The program doesn't wait for this, so the window says it.
                if let Err(error) = self.open_order(open, w, cx) {
                    self.message("error", format!("{error:#}"), cx);
                }
                answer.give(Ok(String::new()));
            }
            Order::External { link } => {
                self.open_link_there(&link, w, cx);
                answer.give(Ok(String::new()));
            }
            Order::Status => {
                // Nobody can look at this window while it changes.
                cx.defer(move |cx| {
                    let text = developer::status::collect(cx);
                    cx.background_spawn(async move { answer.give(Ok(text.await)) })
                        .detach();
                });
            }
            Order::Extensions(order) => self.manage_there(order, answer, w, cx),
        }
    }

    fn open_order(&mut self, open: Open, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let marker = open.marker.as_deref().map(there).transpose()?;
        let mut reply = marker.map(Reply::there);
        let settings = windows::preferences(cx);
        if open.targets.is_empty() {
            return self.open_empty(&open, w, cx);
        }
        let mut editors = editors(&open)?;
        let (mut folders, mut projects) = (vec![], vec![]);
        for target in &open.targets {
            match target.kind {
                Kind::File => {}
                Kind::Folder => folders.push(there(&target.uri)?),
                Kind::Workspace => {
                    projects.push(workspace::Project::open(vec![there(&target.uri)?])?);
                }
            }
        }
        if open.add || open.remove {
            front::bring(w, cx);
            self.open_editors(editors, reply, w, cx);
            let (add, remove) = match open.add {
                true => (folders, vec![]),
                false => (vec![], folders),
            };
            self.change_roots(add, remove, w, cx);
            return Ok(());
        }
        if !folders.is_empty() {
            projects.insert(0, workspace::Project::open(folders)?);
        }
        let mut place = place(&open, &settings["window.openFoldersInNewWindow"]);
        for project in &projects {
            let (editors, reply) = (std::mem::take(&mut editors), reply.take());
            if self.shows_project(project, cx) {
                front::bring(w, cx);
                self.open_editors(editors, reply, w, cx);
            } else {
                self.open_for(Ok(project.clone()), editors, reply, place, w, cx);
            }
            place = Place::New;
        }
        if editors.is_empty() {
            return Ok(());
        }
        let apart = match open.reuse || open.fresh {
            true => !open.reuse,
            false => arrivals::apart(arrivals::Source::Elsewhere, cx),
        };
        self.open_editors_there(editors, reply, apart, w, cx)
    }

    /// Only files. The window that was used last on their computer gets them.
    fn open_editors_there(
        &mut self,
        editors: Vec<StartupEditor>,
        reply: Option<Reply>,
        apart: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let there = editors
            .first()
            .and_then(|file| remote::authority(file.path()));
        let there = there.unwrap_or_default().to_owned();
        if !apart && self.authority() == Some(&there) {
            front::bring(w, cx);
            self.open_editors(editors, reply, w, cx);
            return Ok(());
        }
        let others = windows::others(cx.entity_id(), cx).into_iter().rev();
        let other = { others }.find(|(_, view)| {
            let view = view.upgrade().filter(|_| !apart);
            view.is_some_and(|view| view.read(cx).authority() == Some(&there))
        });
        if let Some((handle, view)) = other {
            cx.defer(move |cx| windows::give(handle, &view, editors, reply, cx));
            return Ok(());
        }
        let project = self.empty_there(&there)?;
        self.open_for(Ok(project), editors, reply, Place::New, w, cx);
        Ok(())
    }

    fn empty_there(&self, authority: &str) -> Result<workspace::Project> {
        workspace::Project::empty_at(window_id(), authority)
            .with_context(|| format!("Invalid name of a computer: {authority}"))
    }

    fn open_empty(&mut self, open: &Open, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let project = match open.authority.as_deref().or(self.authority()) {
            Some(authority) if !open.local => self.empty_there(authority)?,
            _ => workspace::Project::empty(window_id()),
        };
        let place = match open.reuse {
            true => Place::Same,
            false => Place::New,
        };
        self.open_project(Ok(project), place, w, cx);
        Ok(())
    }

    /// A link that a program over there wants to show. The browser of this
    /// computer can only see its ports through the window.
    fn open_link_there(&mut self, link: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.opens_port(link, w, cx) {
            return;
        }
        let page = ["http:", "https:", "mailto:"];
        if page.iter().any(|scheme| link.starts_with(scheme)) {
            self.open_page(link, sites::From::Elsewhere, false, w, cx);
        } else {
            // This asks before another program starts.
            self.visit(link, sites::From::Extension, w, cx).detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Pos, remote::code::Target};

    fn open(files: &[&str]) -> Open {
        let target = |path: &&str| Target {
            kind: Kind::File,
            uri: format!("vscode-remote://test%2Bcode{path}"),
        };
        Open {
            targets: files.iter().map(target).collect(),
            roams: true,
            ..Default::default()
        }
    }

    #[test]
    fn files_become_editors_as_the_options_say() {
        let at = |path| remote::path("test+code", path).unwrap();
        let file = |path, position| StartupEditor::File(at(path), position);
        let mut order = open(&["/a%20b.txt", "/c%3A/d.txt%3A3%3A2"]);
        assert_eq!(
            editors(&order).unwrap()[0],
            file("/a b.txt", None),
            "the address is an address"
        );
        order.goto = true;
        let position = Pos {
            line: 2,
            character: 1,
        };
        assert_eq!(
            editors(&order).unwrap(),
            [file("/a b.txt", None), file("/c:/d.txt", Some(position))]
        );
        // As in VS Code, a comparison takes the first two.
        let mut order = open(&["/a", "/b", "/c"]);
        order.diff = true;
        assert_eq!(
            editors(&order).unwrap(),
            [StartupEditor::Diff(at("/a"), at("/b"))]
        );
        order.targets.truncate(1);
        assert_eq!(editors(&order).unwrap(), [file("/a", None)]);
        let mut order = open(&["/a", "/b", "/c", "/d"]);
        order.merge = true;
        let merged = editors(&order).unwrap();
        assert!(matches!(&merged[..], [StartupEditor::Merge(paths)] if paths.result == at("/d")));
        order.targets[0].uri = "file:///etc/hosts".into();
        assert!(editors(&order).is_err(), "never a file of this computer");
    }

    #[test]
    fn a_folder_gets_a_window_of_its_own_unless_somebody_says_otherwise() {
        let new = |order: &Open, setting: &str| place(order, &json!(setting)) == Place::New;
        let mut order = open(&[]);
        assert!(new(&order, "default") && new(&order, "on") && !new(&order, "off"));
        order.fresh = true;
        assert!(new(&order, "off"));
        order.fresh = false;
        order.reuse = true;
        assert!(!new(&order, "on"));
        order = Open::default();
        assert!(!new(&order, "default") && new(&order, "on"));
    }
}
