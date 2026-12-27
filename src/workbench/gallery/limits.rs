//! Extensions that need a trusted workspace, or files on a disk. They say so
//! in their manifests. The extension host only knows about those that it was
//! started with, so the packages are read here.
use super::{
    query::{Filter, Source},
    *,
};
use crate::{
    document::Stamp,
    host::restricted::{SUPPORT, VIRTUAL},
    installed::support::{Level, Support},
};

/// The files that were read, and when they were changed.
type Read = Vec<(PathBuf, Option<Stamp>)>;

#[derive(Default)]
pub(in crate::workbench) struct Limits {
    known: BTreeMap<String, Support>,
    task: Option<Task<()>>,
}

impl Limits {
    /// The user can know better than the manifest, for all versions or for one.
    fn untrusted(&self, id: &str, wishes: &Value) -> Option<Level> {
        let own = self.known.get(id)?;
        let mut wishes = wishes.as_object().into_iter().flatten();
        let wish = wishes.rfind(|(name, _)| own.runs && name.eq_ignore_ascii_case(id));
        let wish = wish.filter(|(_, wish)| {
            let version = wish.get("version");
            version.is_none_or(|version| *version == *own.version)
        });
        let level = wish.and_then(|(_, wish)| Level::parse(wish.get("supported")?));
        Some(level.unwrap_or(own.untrusted))
    }

    /// Whether it, or something that it needs, only runs in a trusted workspace.
    fn needs_trust(&self, id: &str, wishes: &Value) -> bool {
        let (mut ids, mut at) = (vec![id], 0);
        while let Some(support) = ids.get(at).map(|id| self.known.get(*id)) {
            at += 1;
            let Some(support) = support else { continue };
            if self.untrusted(&support.id, wishes) == Some(Level::Off) {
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

    /// Whether an extension can do less than usual in a window without trust,
    /// or in one whose files are on no disk.
    fn is_held(&self, id: &str, [free, virtual_]: [bool; 2], values: [&Value; 2]) -> bool {
        let passes = |filter| self.passes(id, filter, values[0], values[1]);
        !free && (passes(Filter::Untrusted) || passes(Filter::UntrustedPartly))
            || virtual_ && (passes(Filter::Virtual) || passes(Filter::VirtualPartly))
    }

    fn passes(&self, id: &str, filter: Filter, wishes: &Value, overrides: &Value) -> bool {
        let untrusted = |level| self.untrusted(id, wishes) == Some(level);
        let on_disk = |level| self.virtual_folders(id, overrides) == Some(level);
        match filter {
            Filter::Untrusted => self.needs_trust(id, wishes),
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
        let overrides = self.settings.get(VIRTUAL, "");
        let limits = &self.gallery.limits;
        let wishes = &self.settings.user[SUPPORT];
        let id = id.to_ascii_lowercase();
        on && match filter {
            Filter::Unsupported => {
                let window = [self.is_trusted(), self.is_virtual()];
                limits.is_held(&id, window, [wishes, overrides])
            }
            _ => limits.passes(&id, filter, wishes, overrides),
        }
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
                version: "1.0.0".into(),
                runs: id != "a.theme",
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

    fn found(filter: Filter, wishes: &Value, overrides: &Value) -> Vec<String> {
        let limits = limits();
        let ids = limits.known.keys().cloned();
        ids.filter(|id| limits.passes(id, filter, wishes, overrides))
            .collect()
    }

    #[test]
    fn an_extension_can_do_no_more_than_those_that_it_needs() {
        let found = |filter| found(filter, &Value::Null, &Value::Null);
        assert_eq!(found(Filter::Untrusted), ["a.needy", "a.off"]);
        assert_eq!(found(Filter::UntrustedPartly), ["a.some"]);
    }

    #[test]
    fn one_list_has_all_that_this_window_holds_back() {
        let none = &Value::Null;
        let held = |free, virtual_| {
            let limits = limits();
            let ids = limits.known.keys().cloned();
            let held = |id: &String| limits.is_held(id, [free, virtual_], [none, none]);
            ids.filter(held).collect::<Vec<_>>()
        };
        assert_eq!(held(true, false), [""; 0]);
        assert_eq!(held(false, false), ["a.needy", "a.off", "a.some"]);
        assert!(!limits().is_held("a.gone", [false, true], [none, none]));
        let mut there = found(Filter::Virtual, none, none);
        there.extend(found(Filter::VirtualPartly, none, none));
        there.sort();
        assert_eq!(held(true, true), there);
    }

    #[test]
    fn the_user_can_say_which_extensions_need_no_trust() {
        let off = |wishes: Value| found(Filter::Untrusted, &wishes, &Value::Null);
        assert_eq!(off(json!({"A.Off": {"supported": true}})), [""; 0]);
        let one = |version| json!({"a.off": {"supported": "limited", "version": version}});
        assert_eq!(off(one("1.0.0")), [""; 0]);
        assert_eq!(off(one("2.0.0")), ["a.needy", "a.off"]);
        assert_eq!(off(json!({"a.off": true})), ["a.needy", "a.off"]);
        // It works the other way round, too. A theme has nothing to turn off.
        let fewer = json!({"a.some": {"supported": false}, "a.theme": {"supported": false}});
        assert_eq!(off(fewer), ["a.needy", "a.off", "a.some", "a.theme"]);
    }

    #[test]
    fn the_setting_wins_over_the_manifest() {
        let found = |filter, own: &Value| found(filter, &Value::Null, own);
        assert_eq!(found(Filter::Virtual, &Value::Null), ["a.some"]);
        assert_eq!(found(Filter::VirtualPartly, &Value::Null), ["a.needy"]);
        let own = json!({"A.some": true, "a.theme": false, "a.needy": "yes"});
        assert_eq!(found(Filter::Virtual, &own), ["a.theme"]);
        assert_eq!(found(Filter::VirtualPartly, &own), ["a.needy"]);
    }
}
