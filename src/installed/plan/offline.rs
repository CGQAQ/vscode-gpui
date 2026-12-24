//! Replaced VSIX files are inert until explicitly selected. There is no
//! fallback to a registry, including for pack members or dependencies.
use super::*;
use serde::{Deserialize, Serialize};

mod history;
pub(super) use history::History;
use history::{Index, Record};
pub(crate) use history::{forget, outdate, replaced};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Origin {
    Local,
    OpenVsx(Option<crate::registry::Proof>),
    Unrecorded,
}

impl Origin {
    pub fn is_signed(&self) -> bool {
        matches!(self, Self::OpenVsx(Some(_)))
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Local => "Local VSIX · No verified signature",
            Self::OpenVsx(None) => {
                "Open VSX · No verified signature · Registry checksum verified on download"
            }
            Self::OpenVsx(Some(_)) => "Open VSX · Ed25519 signature checked with saved public key",
            Self::Unrecorded => "Previously installed VSIX · Original source and signature unknown",
        }
    }
}

struct Choice {
    entry: Record,
    stamp: Stamp,
}

impl Choice {
    fn verify(&self, dir: &Path, output: impl io::Write) -> Result<()> {
        let index = Index::read(dir)?;
        ensure!(
            index.previous.contains(&self.entry),
            "Cached version changed"
        );
        let path = self.entry.path(dir);
        ensure!(
            stamp(&path)? == self.stamp
                && profiles::digest(&path, output)? == self.entry.hash
                && stamp(&path)? == self.stamp,
            "Cached VSIX changed or failed SHA-256 verification"
        );
        Ok(())
    }
}

pub struct Catalog {
    dir: PathBuf,
    target: VersionTarget,
    live: profiles::Snapshot,
    choices: Vec<Choice>,
}

impl Catalog {
    pub fn read(dir: &Path, id: &str, installed: &Path) -> Result<Self> {
        let id = identity(id)?;
        let target = VersionTarget::capture(dir, &id, Some(installed))?;
        let current = target
            .current()
            .context("Extension is no longer installed")?;
        let index = Index::read(dir)?;
        let mut choices = Vec::new();
        for entry in index.previous {
            if entry.id == id && (newer(current, &entry.version) || newer(&entry.version, current))
            {
                let stamp = stamp(&entry.path(dir))?;
                choices.push(Choice { entry, stamp });
            }
        }
        ensure!(
            !choices.is_empty(),
            "No earlier copies of {id} are cached here."
        );
        let live = profiles::Snapshot::capture(dir)?;
        ensure!(
            live.packages.get(&id).is_some_and(|p| p.version == current),
            "Installed version changed while reading the offline cache"
        );
        // Receipts predate this picker. Reject even same-version modifications.
        for (id, package) in &live.packages {
            if let Some(record) = index.active.iter().find(|r| r.id == *id) {
                ensure!(
                    record.hash == package.hash && record.version == package.version,
                    "Installed package {id} no longer matches its installation receipt"
                );
            }
        }
        Ok(Self {
            dir: dir.to_owned(),
            target,
            live,
            choices,
        })
    }

    pub fn current(&self) -> Option<&str> {
        self.target.current()
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (i, choice) in self.choices.iter().enumerate() {
            let entry = &choice.entry;
            let action = if newer(self.current().unwrap_or_default(), &entry.version) {
                "Downgrade"
            } else {
                "Update"
            };
            add(
                i,
                &entry.version,
                &format!("{action} · Offline · SHA-256 {}…", &entry.hash[..12]),
            );
        }
    }

    pub fn plan(
        self,
        index: usize,
        dir: &Path,
        paths: &[PathBuf],
        session: BTreeSet<String>,
    ) -> Result<Plan> {
        ensure!(
            self.dir == dir && self.live == profiles::Snapshot::capture(dir)?,
            "Installed extensions or enablement changed. Select the cached version again."
        );
        let choice = self
            .choices
            .into_iter()
            .nth(index)
            .context("No cached version selected")?;
        let mut file = NamedTempFile::new_in(dir)?;
        choice.verify(dir, &mut file)?;
        let entry = &choice.entry;
        if let Origin::OpenVsx(Some(proof)) = &entry.origin {
            proof.verify(file.path())?;
        }
        let mut staged = inspect(file)?;
        ensure!(
            staged.id == entry.id && staged.version == entry.version,
            "Cached extension identity does not match its receipt"
        );
        staged.origin = entry.origin.clone();
        let mut plan = Plan::new(
            dir,
            paths,
            session,
            staged,
            entry.origin.description().to_owned(),
            Some((self.target, entry.version.clone())),
        )?;
        ensure!(
            plan.packages[0].hash == entry.hash,
            "Cached VSIX changed during verification"
        );
        let missing = plan.missing()?;
        ensure!(
            missing.is_empty(),
            "Offline restore requires installed dependencies: {}. Install them separately first.",
            missing.join(", ")
        );
        ensure!(
            plan.required.keys().all(|id| !plan.session.contains(id)),
            "A required extension is overridden for this session. Reopen without overrides."
        );
        for (id, version) in &plan.required {
            ensure!(
                version.len() <= 128 && Version::parse(version).is_ok(),
                "Invalid version of {id}"
            );
        }
        let mut trial = self.live.clone();
        trial.packages.insert(
            entry.id.clone(),
            profiles::Package {
                version: entry.version.clone(),
                hash: entry.hash.clone(),
            },
        );
        plan.offline = Some(Guard {
            choice,
            live: self.live,
            trial,
        });
        plan.check()?;
        Ok(plan)
    }
}

pub(super) struct Guard {
    choice: Choice,
    live: profiles::Snapshot,
    trial: profiles::Snapshot,
}

impl Guard {
    pub(super) fn check(&self, dir: &Path) -> Result<()> {
        self.choice.verify(dir, io::sink())?;
        ensure!(
            self.live == profiles::Snapshot::capture(dir)?,
            "Installed extensions or enablement changed after selecting the cached version"
        );
        Ok(())
    }

    // Check the actual published package set before committing receipts.
    // A change during replacement still goes through transaction rollback.
    pub(super) fn check_published(&self, dir: &Path) -> Result<()> {
        self.choice.verify(dir, io::sink())?;
        ensure!(
            self.trial == profiles::Snapshot::capture(dir)?,
            "Restored packages do not match the approved trial"
        );
        Ok(())
    }

    pub(super) fn summary(&self, plan: &Plan) -> String {
        let entry = &self.choice.entry;
        let id = &entry.id;
        let state = |id: &str| {
            if plan.disabled.contains(id) {
                "Disabled"
            } else {
                "Enabled"
            }
        };
        let mut lines = vec![
            format!("Offline restore · {id} {} → {} · {}", plan.previous[id], entry.version, state(id)),
            format!("Recorded source: {}", entry.origin.description()),
            format!("Verified SHA-256: {}", entry.hash),
            "Offline verification uses local records. Registry keys and revocations cannot be refreshed.".into(),
        ];
        if plan.required.len() > 1 {
            lines.push("Required installed dependencies:".into());
            for (other, version) in &plan.required {
                if other != id {
                    lines.push(format!(
                        "{other} {version} · {} · SHA-256 {}",
                        state(other),
                        self.live.packages[other].hash
                    ));
                }
            }
        } else {
            lines.push("No required dependencies.".into());
        }
        lines.push(
            "No optional pack members will be added. Existing enablement is preserved.".into(),
        );
        lines.join("\n")
    }
}

impl Plan {
    pub fn offline_prior(&self) -> Option<&profiles::Snapshot> {
        self.offline.as_ref().map(|guard| &guard.live)
    }

    pub fn offline_trial(&self) -> Option<&profiles::Snapshot> {
        self.offline.as_ref().map(|guard| &guard.trial)
    }
}

#[cfg(test)]
mod tests;
