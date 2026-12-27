//! The same updates for what is on the computer that has the folder.
use super::*;
use installs::there::Old;

type Fetched = (Option<Load>, Refused);

impl Workbench {
    /// Whether these packages still replace what is over there.
    pub(super) fn fits_there(&self, plan: &Plan) -> bool {
        let changes = plan.changes();
        let mut changes = changes.iter();
        changes.all(|(id, old, _)| self.far_version(id) == Some(old))
    }

    /// Fetch updates for the other computer. Without a connection nobody can
    /// say which packages it needs.
    pub(super) fn fetch_updates_there(
        &self,
        mut wanted: BTreeMap<String, Choice>,
        cx: &mut Context<Self>,
    ) -> Option<Task<anyhow::Result<Fetched>>> {
        let way = self.way("", Aim::There).filter(|way| way.is_open())?;
        let present = (self.all_installed().map(str::to_ascii_lowercase))
            .chain(self.server_ids())
            .collect();
        let here = self.installed.iter();
        let here = here.filter_map(|path| Some(path.file_stem()?.to_str()?.to_ascii_lowercase()));
        let here = here.collect();
        let old = self.far_packages();
        let old: BTreeMap<_, _> = old
            .filter_map(|(id, version, root)| {
                let id = id.to_ascii_lowercase();
                let next = wanted.remove(&id)?;
                let old = Old {
                    version: version.to_owned(),
                    root: root.to_owned(),
                    next,
                };
                Some((id, old))
            })
            .collect();
        Some(cx.background_spawn(async move { way.quiet(&old, &present, &here) }))
    }

    /// Install what is ready over there, and then what is ready here. One
    /// restart of the extensions is enough for both.
    pub(super) fn update_there(
        &mut self,
        load: Load,
        near: Option<Plan>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(way) = self.way("", Aim::There) else {
            return;
        };
        self.gallery.installing = Some(match load.plan.roots() {
            1 => load.plan.root().id.clone(),
            _ => format!("extensions on {}", way.place),
        });
        self.begin_change_there();
        cx.notify();
        let place = way.place.clone();
        let sent = cx.background_spawn(async move {
            let sent = way.send(&load);
            (load, sent)
        });
        cx.spawn_in(w, async move |this, cx| {
            let (load, sent) = sent.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.installing = None;
                match sent {
                    Ok(()) => app.note_updated_there(&load.plan),
                    Err(error) => {
                        let text = format!("Could not update the extensions on {place}. {error:#}");
                        app.message("error", text, cx);
                        app.refuse(true, load.plan.changes());
                    }
                }
                app.gallery.auto.applying = near.is_some();
                app.look_there_again(near, w, cx);
                cx.notify();
            });
        })
        .detach();
    }
}
