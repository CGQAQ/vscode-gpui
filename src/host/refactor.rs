//! The changes of a refactoring that the user wants to see first.
use crate::document::Pos;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Text,
    Create,
    Delete,
    Rename,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Place {
    pub uri: String,
    /// `None` for a document that isn't a local file.
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    /// Its number in the answer.
    pub index: usize,
    pub kind: Kind,
    #[serde(flatten)]
    pub place: Place,
    /// The new name of a renamed file.
    pub target: Option<Place>,
    #[serde(default)]
    pub start: Pos,
    #[serde(default)]
    pub end: Pos,
    /// What a text edit writes, or what is in a new file.
    #[serde(default)]
    pub text: String,
    pub label: Option<String>,
    pub description: Option<String>,
    pub icon: Option<char>,
    pub icon_id: Option<String>,
    pub confirm: bool,
}

#[derive(Debug, Deserialize)]
pub struct Source {
    pub uri: String,
    /// `None` without a file.
    pub text: Option<String>,
}
