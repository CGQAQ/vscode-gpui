use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Review {
    pub name: String,
    #[serde(default)]
    pub step: usize,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub more: bool,
    pub source: String,
    pub command: Vec<String>,
    pub definition: Option<String>,
    pub cwd: String,
    pub environment: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum TaskEvent {
    Started {
        name: String,
    },
    Output {
        text: String,
    },
    Ended {
        code: Option<i32>,
        error: Option<String>,
        cancelled: bool,
    },
}
