//! Removes extensions as the command line of VS Code does it: a pack goes with
//! its members, and an extension that another one needs stays.
use super::{
    Run, USE_ID,
    install::is_file,
    place::{Package, Store},
    registry::Registry,
};
use anyhow::{Context as _, Result, bail};
use std::ffi::{OsStr, OsString};

/// A package, the installed members of its pack, and those of their packs.
fn with_members<'a>(id: &str, all: &'a [Package]) -> Vec<&'a Package> {
    let mut found: Vec<&Package> = all.iter().filter(|package| package.is(id)).collect();
    let mut at = 0;
    while let Some(package) = found.get(at).copied() {
        for id in &package.pack {
            let more = all.iter().filter(|other| other.is(id));
            let more: Vec<_> = more.filter(|other| !found.contains(other)).collect();
            found.extend(more);
        }
        at += 1;
    }
    found
}

/// Why one of these has to stay.
fn refusal(going: &[&Package], all: &[Package]) -> Option<String> {
    let needs = |other: &&Package, gone: &Package| {
        !going.contains(other) && other.needs.iter().any(|id| gone.is(id))
    };
    let (gone, left) = going.iter().find_map(|gone| {
        let left: Vec<_> = all.iter().filter(|other| needs(other, gone)).collect();
        (!left.is_empty()).then_some((gone, left))
    })?;
    let own = going[0].name();
    let left: Vec<_> = left.iter().map(|package| package.name()).collect();
    let who = match &left[..] {
        [one] => format!("'{one}' extension depends on this."),
        [one, two] => format!("'{one}' and '{two}' extensions depend on this."),
        _ => format!(
            "'{}', '{}' and other extensions depend on this.",
            left[0], left[1]
        ),
    };
    Some(if *gone == going[0] {
        format!("Cannot uninstall '{own}' extension. {who}")
    } else {
        format!(
            "Cannot uninstall '{own}' extension. It includes uninstalling '{}' extension and {who}",
            gone.name()
        )
    })
}

impl<R: Registry, S: Store> Run<'_, R, S> {
    /// The ID in a file, or what the user wrote.
    fn id_of(&self, name: &OsStr) -> Result<String> {
        if is_file(name) {
            let source = self.place.open(name)?;
            let package = Package::read(&source.file);
            return Ok(package
                .with_context(|| format!("Cannot read {}", source.shown))?
                .id);
        }
        Ok(name.to_string_lossy().into_owned())
    }

    pub fn uninstall(&mut self, names: &[OsString]) -> Result<()> {
        let _lock = self.place.hold()?;
        for name in names {
            let id = self.id_of(name)?;
            let all = self.packages()?;
            let mut going = with_members(&id, &all);
            if going.is_empty() {
                if self.place.built_in(&id).is_some() {
                    self.info(format!(
                        "Extension '{id}' is a Built-in extension and cannot be uninstalled"
                    ));
                    continue;
                }
                match self.place.computer() {
                    Some(place) => bail!("Extension '{id}' is not installed on {place}."),
                    None => bail!("Extension '{id}' is not installed.\n{USE_ID}"),
                }
            }
            self.info(format!("Uninstalling {id}..."));
            if let Some(reason) = refusal(&going, &all) {
                bail!(reason);
            }
            going.reverse();
            self.place.remove(&going)?;
            let from = self.place.computer().map(|place| format!(" from {place}"));
            let from = from.unwrap_or_default();
            self.info(format!(
                "Extension '{id}' was successfully uninstalled{from}!"
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(id: &str, needs: &[&str], pack: &[&str]) -> Package {
        let list = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
        Package {
            id: id.to_owned(),
            version: "1.0.0".to_owned(),
            categories: vec![],
            needs: list(needs),
            pack: list(pack),
            path: Default::default(),
        }
    }

    #[test]
    fn a_pack_goes_whole_unless_somebody_needs_a_part() {
        let mut all = vec![
            package("a.pack", &[], &["A.one", "a.inner", "a.far"]),
            package("a.one", &["a.two"], &[]),
            package("a.inner", &[], &["a.two", "a.pack"]),
            package("a.two", &[], &[]),
        ];
        let ids = |going: &[&Package]| {
            let ids = going.iter().map(|package| package.id.clone());
            ids.collect::<Vec<_>>().join(" ")
        };
        let going = with_members("a.PACK", &all);
        assert_eq!(ids(&going), "a.pack a.one a.inner a.two");
        assert!(refusal(&going, &all).is_none());
        let going = with_members("a.two", &all);
        assert_eq!(
            refusal(&going, &all).unwrap(),
            "Cannot uninstall 'a.two' extension. 'a.one' extension depends on this."
        );
        all.push(package("b.other", &["a.TWO"], &[]));
        let going = with_members("a.pack", &all);
        assert_eq!(
            refusal(&going, &all).unwrap(),
            "Cannot uninstall 'a.pack' extension. It includes uninstalling 'a.two' extension and 'b.other' extension depends on this."
        );
        let going = with_members("a.two", &all);
        let text = refusal(&going, &all).unwrap();
        assert!(text.ends_with("'a.one' and 'b.other' extensions depend on this."));
        assert!(with_members("a.away", &all).is_empty());
    }
}
