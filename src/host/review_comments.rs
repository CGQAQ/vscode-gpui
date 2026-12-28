//! Display data stays separate from the command objects retained by Code OSS.
use super::*;
use std::path::Path;

pub type Range = [usize; 4];
pub type Key = (u64, u64);

#[derive(Debug, Deserialize, Default)]
pub struct Snapshot {
    pub resource: Option<String>,
    pub path: Option<PathBuf>,
    pub controllers: Vec<Controller>,
    /// The other texts in sight.
    #[serde(default)]
    pub others: Vec<Place>,
    pub threads: Vec<Thread>,
    pub reveal: Option<Reveal>,
    pub hide: Option<Reveal>,
}

/// A text, and what each controller allows there.
#[derive(Debug, Deserialize)]
pub struct Place {
    pub resource: String,
    pub path: Option<PathBuf>,
    pub controllers: Vec<Controller>,
}

/// A file by its path, and other texts by their address.
fn key<'a>(path: Option<&'a Path>, uri: &'a str) -> &'a Path {
    path.unwrap_or(Path::new(uri))
}

impl Snapshot {
    /// The address of a text in sight, and where it can have comments.
    pub fn place(&self, text: &Path) -> Option<(&str, &[Controller])> {
        let front = self.resource.as_deref();
        if let Some(uri) = front.filter(|uri| key(self.path.as_deref(), uri) == text) {
            return Some((uri, &self.controllers));
        }
        let mut others = self.others.iter();
        let place = others.find(|place| key(place.path.as_deref(), &place.resource) == text)?;
        Some((&place.resource, &place.controllers))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Controller {
    pub handle: u64,
    pub label: String,
    pub ranges: Vec<Range>,
    pub file_comments: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reveal {
    pub controller: u64,
    pub handle: u64,
    pub comment: Option<u64>,
    #[serde(default)]
    pub focus_reply: bool,
    #[serde(default)]
    pub preserve_focus: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub controller: u64,
    pub handle: u64,
    /// The number of its menu in `commentsView/commentThread/context`.
    pub menu: Option<usize>,
    pub revision: u64,
    pub owner: String,
    pub uri: String,
    pub path: Option<PathBuf>,
    pub range: Option<Range>,
    pub label: Option<String>,
    pub resolved: bool,
    /// Neither of the two if the extension gave no state.
    #[serde(default)]
    pub unresolved: bool,
    pub outdated: bool,
    pub expanded: bool,
    pub draft: bool,
    pub can_reply: bool,
    /// Who would write a reply.
    #[serde(default)]
    pub face: Option<Picture>,
    pub placeholder: Option<String>,
    pub actions: Vec<Command>,
    pub reply_actions: Vec<Command>,
    pub comments: Vec<Comment>,
}

impl Thread {
    pub fn key(&self) -> Key {
        (self.controller, self.handle)
    }
    /// The text that it is about.
    pub fn text(&self) -> &Path {
        key(self.path.as_deref(), &self.uri)
    }
    pub fn line(&self) -> usize {
        self.range.map_or(0, |r| r[0])
    }
    /// Whether it is about a cell of a notebook.
    pub fn in_cell(&self) -> bool {
        self.uri.starts_with("vscode-notebook-cell:")
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: u64,
    pub author: String,
    #[serde(default)]
    pub face: Option<Picture>,
    pub body: String,
    pub markdown: bool,
    pub label: Option<String>,
    pub timestamp: Option<String>,
    pub editing: bool,
    pub actions: Vec<Command>,
    pub edit_actions: Vec<Command>,
    pub reactions: Vec<Reaction>,
}

/// A picture of an extension.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Picture {
    Path(String),
    /// It comes later, under this number.
    Loaded(u64),
}

#[derive(Debug, Deserialize)]
pub struct Reaction {
    pub label: String,
    pub count: usize,
    pub active: bool,
    pub enabled: bool,
    #[serde(default)]
    pub picture: Option<Picture>,
    /// The names of the first ten.
    #[serde(default)]
    pub reactors: Vec<String>,
}

impl Reaction {
    /// What a click does, and who has done so.
    pub fn tip(&self) -> String {
        let (label, count) = (&self.label, self.count);
        let all = self.reactors.len();
        let who = match all {
            0 if count == 0 => format!("{label} reaction"),
            0 if count == 1 => format!("1 reaction with {label}"),
            0 => format!("{count} reactions with {label}"),
            _ if all >= count => format!("{} reacted with {label}", self.reactors.join(", ")),
            _ => {
                let (names, more) = (self.reactors.join(", "), count - all);
                format!("{names} and {more} more reacted with {label}")
            }
        };
        match self.enabled {
            true => format!("Toggle reaction, {who}"),
            false => who,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub id: String,
    pub label: String,
    pub when_empty: bool,
    pub when_filled: bool,
    pub icon: Option<char>,
    pub icon_id: Option<String>,
}

impl Command {
    pub fn enabled(&self, filled: bool) -> bool {
        if filled {
            self.when_filled
        } else {
            self.when_empty
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_text_in_sight_has_ranges_of_its_own() {
        let allowed = |line: usize| json!([{"handle": 1, "label": "A", "ranges": [[line, 0, line, 1]], "fileComments": false}]);
        let data: Snapshot = serde_json::from_value(json!({
            "resource": "file:///a", "path": "/a", "controllers": allowed(1), "threads": [],
            "others": [
                {"resource": "file:///b", "path": "/b", "controllers": allowed(2)},
                {"resource": "review:/c", "controllers": allowed(3)},
            ],
        }))
        .unwrap();
        let at = |text: &str| {
            let (uri, controllers) = data.place(Path::new(text))?;
            Some((uri, controllers[0].ranges[0][0]))
        };
        assert_eq!(at("/a"), Some(("file:///a", 1)));
        assert_eq!(at("/b"), Some(("file:///b", 2)));
        assert_eq!(at("review:/c"), Some(("review:/c", 3)));
        assert_eq!(at("/d"), None);
        assert_eq!(at("file:///a"), None);
    }

    #[test]
    fn a_reaction_tells_who_has_reacted() {
        let tip = |count: usize, enabled: bool, reactors: &[&str]| {
            let value = json!({"label": "Agree", "count": count, "active": false,
                "enabled": enabled, "reactors": reactors});
            serde_json::from_value::<Reaction>(value).unwrap().tip()
        };
        assert_eq!(tip(0, true, &[]), "Toggle reaction, Agree reaction");
        assert_eq!(tip(1, true, &[]), "Toggle reaction, 1 reaction with Agree");
        assert_eq!(tip(4, false, &[]), "4 reactions with Agree");
        assert_eq!(
            tip(2, false, &["Ada", "Lin"]),
            "Ada, Lin reacted with Agree"
        );
        assert_eq!(
            tip(5, false, &["Ada", "Lin"]),
            "Ada, Lin and 3 more reacted with Agree"
        );
    }
}
