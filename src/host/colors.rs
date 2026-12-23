//! Colors that are in a text, and how another one can be written there.
use lsp_types::Range;
use serde::Deserialize;

/// Each is between 0 and 1.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Channels {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Found {
    pub range: Range,
    pub color: Channels,
    /// Who can write another color there. It is negative for the usual ways.
    pub provider: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Edit {
    pub range: Range,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Format {
    pub label: String,
    /// Without it, the label takes the place of the old color.
    pub edit: Option<Edit>,
    /// Changes elsewhere that belong to it.
    #[serde(default)]
    pub more: Vec<Edit>,
}
