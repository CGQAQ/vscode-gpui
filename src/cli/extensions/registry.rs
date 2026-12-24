//! What the commands ask the registry.
use crate::{
    installed::Staged,
    registry::{
        exists, split,
        versions::{self, Choice},
    },
};
use anyhow::Result;
use semver::Version;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Want {
    Newest { previews: bool },
    Exactly(Version),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Found {
    Version(Choice),
    /// The registry doesn't know the extension, or not this version.
    Nothing,
    /// There are only pre-releases.
    NoRelease,
    /// No version is for this editor and this computer.
    Unfit,
}

/// Tests have a registry of their own.
pub(super) trait Registry: Sync {
    fn find(&self, id: &str, want: &Want) -> Result<Found>;
    fn fetch(&self, id: &str, choice: &Choice, dir: &Path) -> Result<Staged>;
}

pub(super) struct OpenVsx;

impl Registry for OpenVsx {
    fn find(&self, id: &str, want: &Want) -> Result<Found> {
        if split(id).is_none() {
            return Ok(Found::Nothing);
        }
        let previews = match want {
            Want::Newest { previews } => *previews,
            Want::Exactly(version) => {
                let found = versions::exact(id, version)?;
                return Ok(found.map_or(Found::Nothing, Found::Version));
            }
        };
        // Every other version is newer than the lowest one.
        let news = versions::newest(id, &Version::parse("0.0.0-0")?, previews)?;
        Ok(match news.update {
            Some(choice) => Found::Version(choice),
            None if !news.known && !exists(id)? => Found::Nothing,
            None if news.previews => Found::NoRelease,
            None => Found::Unfit,
        })
    }

    fn fetch(&self, id: &str, choice: &Choice, dir: &Path) -> Result<Staged> {
        Ok(choice.fetch(id, dir)?.0)
    }
}
