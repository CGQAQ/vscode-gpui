//! Extensions that need a trusted workspace, or files on a disk. They say so
//! in their manifests. In Restricted Mode no extension runs that could tell,
//! so their packages are read here.
use super::{
    query::{Filter, Source},
    *,
};
use crate::{
    document::Stamp,
    installed::support::{Level, Support},
};

const OVERRIDES: &str = "extensions.supportVirtualWorkspaces";

/// The files that were read, and when they were changed.
type Read = Vec<(PathBuf, Option<Stamp>)>;

#[derive(Default)]
pub(in crate::workbench) struct Limits {
    known: BTreeMap<String, Support>,
    task: Option<Task<()>>,
}

impl Limits {
    fn untrusted(&self, id: &str) -> Option<Level> {
        Some(self.known.get(id)?.untrusted)
    }

    /// Whether it, or something that it needs, only runs in a trusted workspace.
    fn needs_trust(&self, id: &str) -> bool {
        let (mut ids, mut at) = (vec![id], 0);
        while let Some(support) = ids.get(at).map(|id| self.known.get(*id)) {
            at += 1;
            let Some(support) = support else { continue };
            if support.untrusted == Level::Off {
                return true;
            }
            for need in &support.needs {
                if !ids.contains(&need.as_str()) {
                    ids.push(need);
                }
            }
        }
        false
    }

    /// The user can know better than the manifest.
    fn virtual_folders(&self, id: &str, overrides: &Value) -> Option<Level> {
        let own = self.known.get(id)?.virtual_folders;
        let mut chosen = overrides.as_object().into_iter().flatten();
        let chosen = chosen.find(|(name, _)| name.eq_ignore_ascii_case(id));
        Some(match chosen.and_then(|(_, value)| value.as_bool()) {
            Some(true) => Level::Full,
            Some(false) => Level::Off,
            None => own,
        })
    }

    fn passes(&self, id: &str, filter: Filter, overrides: &Value) -> bool {
        let untrusted = |level| self.untrusted(id) == Some(level);
        let on_disk = |level| self.virtual_folders(id, overrides) == Some(level);
        match filter {
            Filter::Unsupported => untrusted(Level::Limited) || self.needs_trust(id),
            Filter::Untrusted => self.needs_trust(id),
            Filter::UntrustedPartly => untrusted(Level::Limited),
            Filter::Virtual => on_disk(Level::Off),
            Filter::VirtualPartly => on_disk(Level::Limited),
            _ => false,
        }
    }
}

impl Workbench {
    pub(super) fn limited(&self, id: &str, filter: Filter) -> bool {
        // One that is off for another reason has no limits.
        let on = matches!(filter, Filter::Virtual | Filter::VirtualPartly)
            || !self.explicitly_disabled(id);
        let overrides = self.settings.get(OVERRIDES, "");
        let limits = &self.gallery.limits;
        on && limits.passes(&id.to_ascii_lowercase(), filter, overrides)
    }

    /// Read the packages while a search asks for limits, and again when one of them changes.
    pub(super) fn read_limits(&mut self, cx: &mut Context<Self>) {
        let query = &self.gallery.asked;
        let asked = query.source() == Source::Local && query.filters.iter().any(|f| f.is_limit());
        if !asked {
            self.gallery.limits.task = None;
            return;
        }
        if self.gallery.limits.task.is_some() {
            return;
        }
        self.gallery.limits.task = Some(cx.spawn(async move |this, cx| {
            let mut read = Read::new();
            loop {
                let paths = this.read_with(cx, |app, _| {
                    let all = app.installed.iter().chain(&app.extension_paths);
                    all.cloned().collect::<Vec<_>>()
                });
                let Ok(paths) = paths else { return };
                let before = read.clone();
                let found = cx.background_spawn(async move {
                    let stamps = paths.iter().map(|path| Stamp::read(path));
                    let next: Read = paths.iter().cloned().zip(stamps).collect();
                    let known = (next != before).then(|| {
                        let read = paths.iter().filter_map(|path| Support::read(path).ok());
                        read.map(|support| (support.id.clone(), support)).collect()
                    });
                    (next, known)
                });
                let (next, known) = found.await;
                read = next;
                if let Some(known) = known {
                    let updated = this.update(cx, |app, cx| {
                        app.gallery.limits.known = known;
                        cx.notify();
                    });
                    if updated.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> Limits {
        let support = |id: &str, untrusted, virtual_folders, needs: &[&str]| {
            let needs = needs.iter().map(|id| (*id).to_owned()).collect();
            let support = Support {
                id: id.to_owned(),
                untrusted,
                virtual_folders,
                needs,
            };
            (id.to_owned(), support)
        };
        Limits {
            known: [
                support("a.off", Level::Off, Level::Full, &[]),
                support("a.some", Level::Limited, Level::Off, &["a.theme"]),
                support("a.theme", Level::Full, Level::Full, &["a.some", "a.gone"]),
                support(
                    "a.needy",
                    Level::Full,
                    Level::Limited,
                    &["a.theme", "a.off"],
                ),
            ]
            .into(),
            task: None,
        }
    }

    fn found(filter: Filter, overrides: &Value) -> Vec<String> {
        let limits = limits();
        let ids = limits.known.keys().cloned();
        ids.filter(|id| limits.passes(id, filter, overrides))
            .collect()
    }

    #[test]
    fn an_extension_can_do_no_more_than_those_that_it_needs() {
        assert_eq!(found(Filter::Untrusted, &Value::Null), ["a.needy", "a.off"]);
        assert_eq!(found(Filter::UntrustedPartly, &Value::Null), ["a.some"]);
        let all = found(Filter::Unsupported, &Value::Null);
        assert_eq!(all, ["a.needy", "a.off", "a.some"]);
        assert!(!limits().passes("a.gone", Filter::Unsupported, &Value::Null));
    }

    #[test]
    fn the_setting_wins_over_the_manifest() {
        assert_eq!(found(Filter::Virtual, &Value::Null), ["a.some"]);
        assert_eq!(found(Filter::VirtualPartly, &Value::Null), ["a.needy"]);
        let own = json!({"A.some": true, "a.theme": false, "a.needy": "yes"});
        assert_eq!(found(Filter::Virtual, &own), ["a.theme"]);
        assert_eq!(found(Filter::VirtualPartly, &own), ["a.needy"]);
    }
}
