//! The same for `code` in a terminal of another computer. The window that shows
//! this terminal does it, and the packages go over there.
use super::{
    Run,
    install::Options,
    place::{Package, Source, Store},
    registry::{OpenVsx, Registry},
};
use crate::{
    disk,
    installed::{Staged, channels::Wish, plan::Plan},
    profile_lock::ProfileLock,
    registry, remote,
    remote::{code, link::Link},
    vsix,
};
use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Write},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};
use tempfile::TempDir;

/// How much of a package comes at once, so that other messages get through.
const PART: u64 = 4 * 1024 * 1024;

/// An extension over there. Its manifest has a copy here.
#[derive(Clone, Debug)]
pub(crate) struct Known {
    pub id: String,
    pub version: String,
    pub copy: PathBuf,
    /// The server has brought it.
    pub builtin: bool,
}

/// The other computer, for one order.
#[derive(Clone)]
pub(crate) struct There {
    pub place: String,
    pub link: Arc<Link>,
    pub root: PathBuf,
    pub known: Vec<Known>,
    /// Where the user wants extensions to run.
    pub kinds: Value,
}

/// What an order has changed over there.
#[derive(Debug, Default)]
pub(crate) struct Changes {
    pub any: bool,
    /// Which versions the user wants from now on.
    pub wishes: Vec<(Vec<String>, Wish)>,
}

/// All lines of an order, in their order.
#[derive(Clone, Default)]
struct Lines(Rc<RefCell<Vec<u8>>>);

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Far {
    there: There,
    packages: Vec<Package>,
    problems: Vec<String>,
    /// For packages on their way.
    dir: TempDir,
    /// For those that came from there.
    files: TempDir,
    changes: Changes,
}

impl There {
    /// This waits, so only a thread in the background may call it.
    fn ask(&self, what: &str, question: Value) -> Result<Value> {
        let answer = self.link.ask(what, &self.root, question, None);
        let answer = answer.recv_blocking();
        Ok(answer.context("The connection has ended.")??.value)
    }

    /// Do it, and tell what the program over there prints.
    pub fn run(self, order: &code::Extensions) -> (Result<String>, Changes) {
        self.run_with(order, &OpenVsx)
    }

    fn run_with<R: Registry>(
        self,
        order: &code::Extensions,
        registry: &R,
    ) -> (Result<String>, Changes) {
        let far = match Far::new(self) {
            Ok(far) => far,
            Err(error) => return (Err(error), Changes::default()),
        };
        let lines = Lines::default();
        let (mut out, mut err) = (lines.clone(), lines.clone());
        let mut run = Run {
            place: far,
            registry,
            out: &mut out,
            err: &mut err,
            news: false,
        };
        let done = run.order(order);
        let changes = std::mem::take(&mut run.place.changes);
        let text = String::from_utf8_lossy(&lines.0.borrow())
            .trim_end()
            .to_owned();
        (done.map(|()| text), changes)
    }
}

impl<R: Registry> Run<'_, R, Far> {
    fn order(&mut self, order: &code::Extensions) -> Result<()> {
        if let Some(list) = &order.list {
            return self.list(list.versions, list.category.as_deref());
        }
        let names = |all: &[String]| all.iter().map(OsString::from).collect::<Vec<_>>();
        if !order.install.is_empty() {
            // Not all packages fit every system.
            let answer = self.place.there.ask("sides", json!({"manifests": []}));
            let options = Options {
                previews: false,
                force: order.force,
            };
            let done = answer.and_then(|answer| {
                let target = answer["target"].as_str().context("Unexpected answer")?;
                let system = registry::system(target);
                registry::on_system(system, || self.install(&names(&order.install), options))
            });
            self.report(done.map(drop));
        }
        if !order.uninstall.is_empty() {
            let done = self.uninstall(&names(&order.uninstall));
            self.report(done);
        }
        Ok(())
    }

    /// The program over there ends well, whatever happens.
    fn report(&mut self, done: Result<()>) {
        if let Err(error) = done {
            self.error(format!("{error:#}"));
        }
    }
}

impl Far {
    fn new(there: There) -> Result<Self> {
        let (mut packages, mut problems) = (vec![], vec![]);
        for known in there.known.iter().filter(|known| !known.builtin) {
            match Package::read(&known.copy) {
                Ok(package) => packages.push(package),
                Err(error) => problems.push(format!("Cannot read {}. {error:#}", known.id)),
            }
        }
        packages.sort_by_cached_key(|package| package.id.to_lowercase());
        Ok(Self {
            there,
            packages,
            problems,
            dir: tempfile::tempdir()?,
            files: tempfile::tempdir()?,
            changes: Changes::default(),
        })
    }

    fn versions(&self) -> BTreeMap<String, String> {
        let version =
            |package: &Package| (package.id.to_ascii_lowercase(), package.version.clone());
        self.packages.iter().map(version).collect()
    }
}

/// Whether an extension or its user says that it never runs over there.
fn stays_here(manifest: &Value, wish: &Value) -> bool {
    let kinds = |value: &Value| -> Vec<String> {
        let one = value.as_str().into_iter();
        let more = value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        let all = one.chain(more).filter(|kind| !kind.starts_with('-'));
        all.map(str::to_owned).collect()
    };
    let all = [wish, &manifest["extensionKind"]].map(kinds);
    let said = all.iter().find(|kinds| !kinds.is_empty());
    said.is_some_and(|kinds| !kinds.iter().any(|kind| kind == "workspace"))
}

impl Store for Far {
    fn computer(&self) -> Option<&str> {
        Some(&self.there.place)
    }

    /// The window has seen to it that nobody else changes something.
    fn hold(&self) -> Result<Option<ProfileLock>> {
        Ok(None)
    }

    fn create(&self) -> Result<PathBuf> {
        Ok(self.dir.path().to_owned())
    }

    fn packages(&self) -> Result<(Vec<Package>, Vec<String>)> {
        // What can't be read stays so. Once is enough.
        let problems = match self.changes.any {
            true => vec![],
            false => self.problems.clone(),
        };
        Ok((self.packages.clone(), problems))
    }

    fn built_in(&self, id: &str) -> Option<String> {
        let mut all = self.there.known.iter().filter(|known| known.builtin);
        let known = all.find(|known| known.id.eq_ignore_ascii_case(id))?;
        Some(known.version.clone())
    }

    /// Get a package that lies over there.
    fn open(&self, name: &OsStr) -> Result<Source> {
        let address = name.to_string_lossy();
        let path = remote::parse(&address);
        let path = path.with_context(|| format!("“{address}” isn't on another computer."))?;
        let shown = remote::label(&path);
        let mut to = tempfile::Builder::new()
            .suffix(".vsix")
            .tempfile_in(self.files.path())?;
        let mut done = 0;
        loop {
            let (meta, bytes) =
                disk::part(&path, done, PART).with_context(|| format!("Cannot read {shown}"))?;
            ensure!(!meta.folder, "Cannot install {shown}. It is a folder.");
            ensure!(meta.len <= vsix::MAX_ARCHIVE, "{shown} exceeds 512 MiB");
            if bytes.is_empty() {
                break;
            }
            to.write_all(&bytes)?;
            done += bytes.len() as i64;
        }
        let (file, path): (File, _) = to.keep()?;
        drop(file);
        Ok(Source { file: path, shown })
    }

    fn refuses(&self, staged: &Staged) -> Result<Option<String>> {
        let kinds = self.there.kinds.as_object().into_iter().flatten();
        let mut kinds = kinds.filter(|(id, _)| id.eq_ignore_ascii_case(&staged.id));
        let wish = kinds.next().map_or(&Value::Null, |(_, kind)| kind);
        let id = &staged.id;
        Ok(stays_here(&staged.manifest()?, wish).then(|| format!("Cannot install the '{id}' extension because it is declared to not run in this setup.")))
    }

    fn prepare(&self, plan: &mut Plan) -> Result<()> {
        plan.send_there(&self.versions())
    }

    fn commit(&mut self, mut plan: Plan) -> Result<()> {
        // It can have more packages now.
        self.prepare(&mut plan)?;
        let exact = matches!(plan.wish, Wish::Exactly(_));
        let mut all: Vec<_> = plan.packages().enumerate().collect();
        // Those that it needs come first.
        all.reverse();
        for (index, staged) in all {
            let exact = exact && index < plan.roots();
            let question = json!({"vsix": staged.path(), "exact": exact});
            self.changes.any = true;
            self.there
                .ask("install", question)
                .with_context(|| format!("Cannot install {}", staged.id))?;
            let package = Package::of(&staged.manifest()?, staged.path())?;
            self.packages.retain(|own| !own.is(&package.id));
            self.packages.push(package);
        }
        self.packages
            .sort_by_cached_key(|package| package.id.to_lowercase());
        let roots = plan.root_ids().map(str::to_owned).collect();
        self.changes.wishes.push((roots, plan.wish));
        Ok(())
    }

    fn remove(&mut self, packages: &[&Package]) -> Result<()> {
        if packages.is_empty() {
            bail!("Nothing to remove");
        }
        for package in packages {
            self.changes.any = true;
            self.there
                .ask("uninstall", json!({"extension": package.id}))
                .with_context(|| format!("Cannot uninstall {}", package.id))?;
            self.packages.retain(|own| !own.is(&package.id));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_extension_says_where_it_never_runs() {
        let stays = |kind: Value, wish: Value| stays_here(&json!({"extensionKind": kind}), &wish);
        assert!(stays(json!(["ui"]), Value::Null) && stays(json!("ui"), Value::Null));
        for kind in [json!(["ui", "workspace"]), json!("workspace"), Value::Null] {
            assert!(!stays(kind, Value::Null));
        }
        // The user knows better.
        assert!(!stays(json!(["ui"]), json!(["workspace"])));
        assert!(stays(Value::Null, json!(["ui"])));
        assert!(!stays(Value::Null, json!(["-web"])));
    }
}
