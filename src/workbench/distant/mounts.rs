//! Folders that an extension provides. The extension host of the window asks
//! it for them, so a new host is a new way to all of them.
use super::*;
use crate::remote::provided;
use std::collections::BTreeMap;

/// The way to the files with one scheme.
struct Mount {
    link: Arc<Link>,
    _events: Task<()>,
    state: Option<link::State>,
    /// What the extension watches for this window.
    watched: Option<Vec<link::Watched>>,
}

#[derive(Default)]
pub(super) struct Mounts(BTreeMap<String, Mount>);

impl Workbench {
    /// Whether the folder of this window isn't on a disk of this computer.
    pub(in crate::workbench) fn is_off_disk(&self) -> bool {
        remote::is(&self.workspace.root)
    }

    /// Whether an extension provides the folder of this window.
    pub(in crate::workbench) fn is_virtual(&self) -> bool {
        provided::key(&self.workspace.root).is_some()
    }

    /// Whether tasks, debuggers and tests may start for the folder. Nothing
    /// runs for one that an extension provides.
    pub(in crate::workbench) fn runs_programs(&self) -> bool {
        self.is_trusted() && !self.is_virtual()
    }

    /// What a view says that has to wait for a later version.
    pub(in crate::workbench) fn not_yet(&self) -> &'static str {
        match self.is_virtual() {
            true => "This doesn't work in a virtual folder yet.",
            false => NOT_YET,
        }
    }

    /// Reach the folders through the extension host that has just started, or
    /// only those with a scheme that is new.
    pub(in crate::workbench) fn mount(
        &mut self,
        only_new: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let keys = self.workspace.schemes.keys().into_iter();
        let keys: Vec<_> = keys
            .filter(|key| !(only_new && self.distant.mounts.0.contains_key(key)))
            .collect();
        if keys.is_empty() {
            return;
        }
        self.distant.links += 1;
        for key in keys {
            let (link, events) = host.provide(&key);
            let scheme = key.clone();
            let task = cx.spawn_in(w, async move |this, cx| {
                while let Ok(event) = events.recv().await {
                    let told =
                        this.update_here(cx, |app, w, cx| app.mount_event(&scheme, event, w, cx));
                    if told.is_err() {
                        break;
                    }
                }
            });
            let mount = Mount {
                link,
                _events: task,
                state: None,
                watched: None,
            };
            self.distant.mounts.0.insert(key, mount);
        }
        self.workspace.refresh();
    }

    fn mount_event(
        &mut self,
        key: &str,
        event: link::Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            link::Event::Listed => self.workspace.refresh(),
            link::Event::Changed(changes) => self.changed_there(&changes, w, cx),
            link::Event::Unwatched(text) | link::Event::Log(text) => self.log(text),
            link::Event::State(state) => self.mount_state(key, state, w, cx),
            link::Event::Address { .. }
            | link::Event::Printed { .. }
            | link::Event::Code { .. } => {}
        }
        cx.notify();
    }

    fn mount_state(
        &mut self,
        key: &str,
        state: link::State,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let connected = matches!(state, link::State::Connected { .. });
        if let Some(mount) = self.distant.mounts.0.get_mut(key) {
            mount.state = Some(state);
            mount.watched = None;
        }
        self.refresh_all_readonly(cx);
        if !connected {
            // Rows and text that are here already stay.
            return;
        }
        let folders = self.workspace.project.folders.iter();
        for folder in folders.filter(|folder| provided::key(&folder.path) == Some(key)) {
            known::outdated_below(&folder.path);
        }
        self.workspace.refresh();
        self.look_at_files(|path| provided::key(path) == Some(key), w, cx);
        self.read_failed(key, w, cx);
        self.load_settings(cx);
        self.refresh_recommendations(cx);
        self.restore_there(w, cx);
    }

    /// Editors that nobody could read before get their files now.
    fn read_failed(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let failed = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Unopened(page) if matches!(page.why, unopened::Why::Failed(_)) => Some(&page.path),
            _ => None,
        });
        let failed = failed.filter(|path| provided::key(path) == Some(key));
        let failed: Vec<_> = failed.cloned().collect();
        for path in failed {
            let (limit, file) = (self.most_bytes(&path), path.clone());
            self.loads_then(&path, limit, w, cx, move |app, w, cx| {
                app.appeared(&file, w, cx);
            });
        }
    }

    /// Whether an extension lets nobody change its files, and what it says
    /// about that.
    pub(in crate::workbench) fn provider_forbids(&self, path: &Path) -> Option<Option<String>> {
        let mount = self.distant.mounts.0.get(provided::key(path)?)?;
        match mount.state.as_ref()? {
            link::State::Connected {
                readonly: true,
                why,
                ..
            } => Some(why.clone()),
            _ => None,
        }
    }

    /// How far the way to a file is open.
    pub(in crate::workbench) fn reach_of(&self, path: &Path) -> Reach {
        let Some(key) = provided::key(path) else {
            return self.distant.reach();
        };
        let mount = self.distant.mounts.0.get(key);
        match mount.and_then(|mount| mount.state.as_ref()) {
            Some(link::State::Connected { .. }) => Reach::Here,
            Some(_) => Reach::Lost,
            None => Reach::Opening,
        }
    }

    /// Whether this window has the way to a file.
    pub(in crate::workbench) fn has_way_to(&self, path: &Path) -> bool {
        match provided::key(path) {
            Some(key) => self.workspace.schemes.keys().iter().any(|own| own == key),
            None => remote::authority(path) == self.authority(),
        }
    }

    pub(super) fn watch_mounts(&mut self) {
        let keys: Vec<_> = self.distant.mounts.0.keys().cloned().collect();
        for key in keys {
            let wanted = self.watched_there(|path| provided::key(path) == Some(&key));
            if let Some(mount) = self.distant.mounts.0.get_mut(&key)
                && matches!(mount.state, Some(link::State::Connected { .. }))
                && mount.watched.as_ref() != Some(&wanted)
            {
                mount.link.watch(&wanted);
                mount.watched = Some(wanted);
            }
        }
    }
}
