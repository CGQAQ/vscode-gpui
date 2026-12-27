//! Installing in a window with a folder of another computer. Most extensions
//! run where the folder is, so their packages go there. Some belong on this
//! computer, and a few on both.
use super::*;
use crate::{
    host::restricted::{KINDS, Off},
    remote::{self, link::Link},
    workbench::distant::extensions::Door,
};
use anyhow::bail;
use semver::Version;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

pub(in crate::workbench) const HERE: &str = "Install Locally";

/// On which computer the user wants an extension.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) enum Aim {
    /// Where it runs.
    #[default]
    Usual,
    Here,
    There,
    /// Updates for both.
    Both,
}

/// Where the extension host says that an extension belongs.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Side {
    Here,
    There,
    Both,
}

#[derive(Deserialize)]
struct Belongs {
    target: String,
    sides: Vec<Side>,
}

/// What is on this computer already.
pub(super) struct Own {
    pub dir: PathBuf,
    pub paths: Vec<PathBuf>,
    pub session: BTreeSet<String>,
}

impl Own {
    pub fn plan(&self, prepare: &impl Prepare) -> Result<Option<Plan>> {
        prepare(&self.dir, &self.paths, self.session.clone())
    }

    fn has(&self, id: &str) -> bool {
        let mut names = self.paths.iter().filter_map(|path| path.file_stem());
        self.session.contains(id) || names.any(|name| name.eq_ignore_ascii_case(id))
    }
}

/// Gets the packages that the user asked for into a folder.
pub(super) trait Prepare:
    Fn(&Path, &[PathBuf], BTreeSet<String>) -> Result<Option<Plan>> + Send + 'static
{
}
impl<T> Prepare for T where
    T: Fn(&Path, &[PathBuf], BTreeSet<String>) -> Result<Option<Plan>> + Send + 'static
{
}

/// Packages for the other computer. They wait in a folder of their own.
pub(in crate::workbench) struct Load {
    pub plan: Plan,
    pub(super) system: &'static str,
    pub(super) _dir: tempfile::TempDir,
}

/// What an update over there replaces: a version with a copy of its manifest.
pub(in crate::workbench) struct Old {
    pub version: String,
    pub root: PathBuf,
    pub next: registry::versions::Choice,
}

/// What one installation brings to each computer.
#[derive(Default)]
pub(super) struct Sides {
    pub far: Option<Load>,
    pub near: Option<Plan>,
}

/// The way to the other computer, for one installation.
#[derive(Clone)]
pub(in crate::workbench) struct Way {
    pub place: String,
    aim: Aim,
    door: Door,
    root: PathBuf,
    /// What is installed there, with its versions.
    pub(super) known: BTreeMap<String, String>,
    kinds: Value,
}

/// Whether an extension says itself that it runs on this computer first.
fn is_ours(manifest: &Value) -> bool {
    let kind = &manifest["extensionKind"];
    kind.get(0).unwrap_or(kind) == "ui"
}

impl Way {
    pub(super) fn link(&self) -> Result<&Arc<Link>> {
        match &self.door {
            Door::Open(link) => Ok(link),
            Door::Closed(reason) => bail!("{reason}"),
        }
    }

    /// This waits, so only a task in the background may call it.
    fn ask(&self, what: &str, question: Value) -> Result<Value> {
        let answer = self.link()?.ask(what, &self.root, question, None);
        let answer = answer.recv_blocking();
        Ok(answer.context("The connection has ended.")??.value)
    }

    /// The system over there, which not all packages fit.
    pub(super) fn target(&self) -> Result<&'static str> {
        Ok(self.sides(None)?.0)
    }

    /// The system over there, and where these packages belong.
    fn sides(&self, plan: Option<&Plan>) -> Result<(&'static str, BTreeMap<String, Side>)> {
        let packages: Vec<_> = plan.into_iter().flat_map(Plan::packages).collect();
        let manifests = packages.iter().map(|package| package.manifest());
        let manifests = manifests.collect::<Result<Vec<_>>>()?;
        let question = json!({"manifests": manifests, "kinds": self.kinds});
        let answer: Belongs = serde_json::from_value(self.ask("sides", question)?)?;
        ensure!(answer.sides.len() == packages.len(), "Unexpected answer");
        let ids = packages.iter().map(|package| package.id.clone());
        Ok((
            registry::system(&answer.target),
            ids.zip(answer.sides).collect(),
        ))
    }

    /// Which packages fit, as far as somebody can say so now.
    pub fn system(&self) -> Option<&'static str> {
        let open = self.aim != Aim::Here && self.link().is_ok();
        open.then(|| Some(self.sides(None).ok()?.0)).flatten()
    }

    /// Get what the user asked for, for the computer where it belongs.
    pub(super) fn prepare(&self, own: &Own, prepare: &impl Prepare) -> Result<Sides> {
        let near = |near| Sides { far: None, near };
        if self.aim == Aim::Both {
            return Ok(Sides {
                near: own.plan(prepare)?,
                far: self.updates(prepare)?,
            });
        }
        if self.aim == Aim::Here {
            return Ok(near(own.plan(prepare)?));
        }
        if self.link().is_err() {
            // One that finds the other computer has to come before anything
            // else works.
            let plan = own.plan(prepare)?;
            for package in plan.iter().flat_map(Plan::packages) {
                if self.aim == Aim::There || !is_ours(&package.manifest()?) {
                    self.link()
                        .with_context(|| format!("{} runs where the folder is", package.id))?;
                }
            }
            return Ok(near(plan));
        }
        let (system, _) = self.sides(None)?;
        let dir = tempfile::tempdir()?;
        let plan = registry::on_system(system, || prepare(dir.path(), &[], BTreeSet::new()))?;
        let Some(mut plan) = plan else {
            return Ok(Sides::default());
        };
        let sides = match self.aim {
            Aim::There => BTreeMap::new(),
            _ => self.sides(Some(&plan))?.1,
        };
        let is_near = |id: &str| sides.get(id) == Some(&Side::Here);
        let near = match plan.root_ids().any(is_near) {
            // The system here can need another package.
            true => own.plan(prepare)?.map(|mut near| {
                near.keep(is_near);
                near
            }),
            false => None,
        };
        plan.keep(|id| !is_near(id));
        let far = match plan.roots() {
            0 => None,
            _ => {
                plan.send_there(&self.known)?;
                Some(Load {
                    plan,
                    system,
                    _dir: dir,
                })
            }
        };
        Ok(Sides { far, near })
    }

    /// Add what belongs on both computers, and what the packages over there
    /// need from this one.
    pub(super) fn share(&self, load: &Load, near: Option<Plan>, own: &Own) -> Result<Option<Plan>> {
        let (_, sides) = self.sides(Some(&load.plan))?;
        let roots = match self.aim {
            // The user has said where these go.
            Aim::There | Aim::Both => load.plan.roots(),
            _ => 0,
        };
        let is_here = |id: &str| {
            let known = near.as_ref().and_then(|plan| plan.staged_version(id));
            own.has(id) || known.is_some()
        };
        let packages = load.plan.packages().skip(roots);
        let ids: Vec<_> = packages
            .filter(|package| sides.get(&package.id) != Some(&Side::There))
            .filter(|package| !is_here(&package.id))
            .map(|package| package.id.clone())
            .collect();
        if ids.is_empty() {
            return Ok(near);
        }
        let fetch = |id: &str, dir: &Path| {
            if let Some(copy) = load.plan.again(id, dir)? {
                return Ok(copy);
            }
            let version = load.plan.staged_version(id).unwrap_or_default();
            let choice = registry::versions::exact(id, &Version::parse(version)?)?;
            let choice = choice
                .with_context(|| format!("Open VSX has no {id} {version} for this computer"))?;
            choice.fetch(id, dir)
        };
        match near {
            Some(mut plan) => {
                plan.download_with(&ids, fetch)?;
                Ok(Some(plan))
            }
            None => Plan::chosen_with(
                &own.dir,
                &own.paths,
                own.session.clone(),
                &ids,
                |id, dir| fetch(id, dir).map(Some),
            ),
        }
    }

    /// Install all of it over there, first what the others need.
    pub fn send(&self, load: &Load) -> Result<()> {
        let exact = matches!(load.plan.wish, Wish::Exactly(_));
        let mut packages: Vec<_> = load.plan.packages().enumerate().collect();
        packages.reverse();
        for (index, package) in packages {
            let exact = exact && index < load.plan.roots();
            let question = json!({"vsix": package.path(), "exact": exact});
            self.ask("install", question)
                .with_context(|| format!("Cannot install {} on {}", package.id, self.place))?;
        }
        Ok(())
    }
}

/// An extension of one computer that the other one gets, too.
pub(super) struct Original {
    pub id: String,
    previews: bool,
    file: Option<PathBuf>,
}

impl Original {
    /// The newest version of the registry. The user can also have it from a
    /// file.
    pub fn fetch(&self, dir: &Path) -> Result<Option<(installed::Staged, String)>> {
        if let Some(choice) = registry::versions::latest(&self.id, self.previews)? {
            return choice.fetch(&self.id, dir).map(Some);
        }
        let own = self.file.as_ref().map(|file| installed::stage(file, dir));
        let own = own.transpose()?.filter(installed::Staged::fits_all);
        let source = "The package that is installed on this computer.";
        Ok(own.map(|own| (own, source.to_owned())))
    }
}

impl Workbench {
    /// The place in the words of the window, such as `SSH: box`.
    pub(in crate::workbench) fn far_place(&self) -> String {
        remote::place(self.authority().unwrap_or_default())
    }

    /// The way that a package goes, if the folder is on another computer.
    pub(in crate::workbench) fn way(&self, label: &str, aim: Aim) -> Option<Way> {
        self.authority()?;
        let aim = match aim {
            // An update replaces what is there.
            Aim::Usual if self.is_installed(label) => Aim::Here,
            Aim::Usual if self.misses(label) == Some(Off::Local) => Aim::Here,
            Aim::Usual if self.far_version(label).is_some() => Aim::There,
            aim => aim,
        };
        Some(Way {
            place: self.far_place(),
            aim,
            door: self.far_door(),
            root: self.workspace.root.clone(),
            known: self.far_versions(),
            kinds: self.settings.get(KINDS, "").clone(),
        })
    }

    /// On which side an extension is missing.
    pub(in crate::workbench) fn misses(&self, id: &str) -> Option<Off> {
        let off = self.local_info(id)?.restricted.as_ref()?.off;
        off.filter(|off| matches!(off, Off::Remote | Off::Local))
    }

    /// The button that puts an extension where it is missing.
    pub(in crate::workbench) fn other_side(&self, id: &str) -> Option<(String, Aim)> {
        if self.disable_extensions || self.explicitly_disabled(id) {
            return None;
        }
        match self.misses(id)? {
            Off::Remote => {
                let title = format!("Install in {}", self.far_place());
                matches!(self.far_door(), Door::Open(_)).then_some((title, Aim::There))
            }
            _ => Some((HERE.to_owned(), Aim::Here)),
        }
    }

    /// Install an extension of one computer on the other one, too.
    pub(in crate::workbench) fn install_on(
        &mut self,
        id: &str,
        aim: Aim,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.side_name(aim);
        let detail = format!(
            "Code GPUI will send this extension ID to Open VSX and download the newest version \
             for {place} for review. Nothing is installed until you approve it.\n\n{id}"
        );
        let question = Question {
            ask: Some(("Look up the extension?", detail)),
            aim,
            ..Default::default()
        };
        let own = self.original(id);
        let label = id.to_owned();
        let wish = Wish::Next;
        self.install_as(label, question, wish, w, cx, move |dir| {
            let found = own.fetch(dir)?;
            let (package, source) =
                found.with_context(|| format!("Open VSX has no {} for that computer", own.id))?;
            Ok(Some((package, source, None)))
        });
    }

    /// What the user calls the computer that gets an extension.
    pub(super) fn side_name(&self, aim: Aim) -> String {
        match aim {
            Aim::Here => "this computer".to_owned(),
            _ => self.far_place(),
        }
    }

    pub(super) fn original(&self, id: &str) -> Original {
        Original {
            id: id.to_owned(),
            previews: self.gallery.channels.previews(id),
            file: self.installed_package(id).cloned(),
        }
    }

    /// The packages are on the other computer now, or some of them.
    pub(super) fn sent_there(
        &mut self,
        load: &Load,
        sent: Result<()>,
        near: Option<Plan>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let near = match sent {
            Ok(()) => {
                let words = match (&*load.plan.changes(), load.plan.roots()) {
                    ([(id, _, version)], 1) => {
                        format!("Updating extension {id} to version {version} completed.")
                    }
                    (_, 1) => format!("Installing extension {} is completed.", load.plan.root().id),
                    (_, count) => format!("Installing {count} extensions is completed."),
                };
                self.speak(&words, cx);
                self.note_updated_there(&load.plan);
                let roots: Vec<_> = load.plan.root_ids().map(str::to_owned).collect();
                self.keep_wish(&roots, load.plan.wish, cx);
                near
            }
            Err(error) => {
                self.message("error", format!("Install failed. {error:#}"), cx);
                None
            }
        };
        self.look_there_again(near, w, cx);
        self.show_side(Sidebar::Extensions, w, cx);
    }

    /// Use an extension from a folder over there, such as one that the user
    /// writes. It stays in that folder.
    pub(in crate::workbench) fn load_there(
        &mut self,
        folder: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gallery.installing.is_some() || !self.host_is_idle(cx) {
            return;
        }
        let label = name(&folder).to_owned();
        let Some(way) = self.way(&label, Aim::There) else {
            return;
        };
        let link = match way.link() {
            Ok(link) => link.clone(),
            Err(error) => return self.message("info", format!("{error:#}"), cx),
        };
        let place = way.place;
        let title = format!("Trust and load {label} on {place}?");
        let detail = format!(
            "{}\n\nThe extension runs from this folder as your user on {place}, also in other \
             windows with a folder of that computer, until you uninstall it. \
             The extension host will restart and close its panels.",
            workspace::full_label(&folder)
        );
        let buttons = ["Cancel", "Load Extension"];
        let prompt = w.ask(PromptLevel::Warning, &title, Some(&detail), &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let free = this.update(cx, |app, cx| {
                let free = app.gallery.installing.is_none();
                if free {
                    app.gallery.installing = Some(label);
                    app.begin_change_there();
                    cx.notify();
                }
                free
            });
            if !matches!(free, Ok(true)) {
                return;
            }
            let answer = link.ask("load", &folder, json!({}), None).recv().await;
            let answer: Result<_> = (|| Ok(answer.context("The connection has ended.")??))();
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.installing = None;
                match answer {
                    Ok(answer) => {
                        let id = answer.value["id"].as_str().unwrap_or_default();
                        app.speak(&format!("Installing extension {id} is completed."), cx);
                    }
                    Err(error) => app.message("error", format!("Install failed. {error:#}"), cx),
                }
                app.look_there_again(None, w, cx);
                app.show_side(Sidebar::Extensions, w, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Ask before an extension goes from the other computer.
    pub(in crate::workbench) fn uninstall_there(
        &mut self,
        id: &str,
        answer: Option<Answer>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gallery.installing.is_some() || !self.host_is_idle(cx) {
            return;
        }
        let Some(way) = self.way(id, Aim::There) else {
            return;
        };
        if let Err(error) = way.link() {
            return self.message("info", format!("{error:#}"), cx);
        }
        let place = way.place.clone();
        let others = self.far_dependents(id);
        let name = self.local_info(id).map_or(id, |ext| &ext.name);
        let title = match others.len() {
            0 => format!("Uninstall {name} from {place}?"),
            1 => format!("Uninstall {name} and another extension from {place}?"),
            count => format!("Uninstall {name} and {count} other extensions from {place}?"),
        };
        let why = match answer {
            Some(_) => "An extension asks for this.\n\n",
            None => "",
        };
        let more = match others.len() {
            0 => String::new(),
            _ => format!("These do not work without it:\n{}\n\n", others.join("\n")),
        };
        let detail = format!(
            "{why}{more}Other windows with a folder of that computer lose it, too. \
             The extension host will restart and close its panels."
        );
        let button = match others.len() {
            0 => "Uninstall",
            _ => "Uninstall All",
        };
        let buttons = ["Cancel", button];
        let prompt = w.ask(PromptLevel::Warning, &title, Some(&detail), &buttons, cx);
        // Those that need others go first.
        let mut ids = others;
        ids.reverse();
        ids.push(id.to_owned());
        cx.spawn_in(w, async move |this, cx| {
            let _answer = answer;
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let label = ids.last().cloned();
            let free = this.update(cx, |app, cx| {
                let free = app.gallery.installing.is_none();
                if free {
                    app.gallery.installing = label;
                    app.begin_change_there();
                    cx.notify();
                }
                free
            });
            if !matches!(free, Ok(true)) {
                return;
            }
            let names = ids.join(", ");
            let gone = cx.background_spawn(async move {
                ids.iter()
                    .try_for_each(|id| way.ask("uninstall", json!({"extension": id})).map(drop))
            });
            let gone = gone.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.installing = None;
                match gone {
                    Ok(()) => app.speak(&format!("Uninstalled {names}."), cx),
                    Err(error) => {
                        app.message("error", format!("Uninstall failed. {error:#}"), cx);
                    }
                }
                app.look_there_again(None, w, cx);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_word_brings_one_here_without_a_connection() {
        for (kind, ours) in [
            (json!("ui"), true),
            (json!(["ui", "workspace"]), true),
            (json!(["workspace", "ui"]), false),
            (json!("workspace"), false),
            (json!([]), false),
            (Value::Null, false),
        ] {
            assert_eq!(is_ours(&json!({"extensionKind": kind})), ours);
        }
    }
}
