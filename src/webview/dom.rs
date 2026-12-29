//! Read-only DOM queries for browser tabs. The typed query is the only input
//! from an extension. It reaches a fixed script as data, never as code.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const SCRIPT: &str = include_str!("dom.js");
const MAX_SELECTOR: usize = 16 * 1024;
const MAX_REPLY: usize = 32 * 1024 * 1024;
/// How long a page waits for changes before it says that there are none.
pub const PATIENCE: std::time::Duration = match cfg!(target_os = "macos") {
    // The answer of WebKit can't wait.
    true => std::time::Duration::ZERO,
    false => std::time::Duration::from_secs(20),
};

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum DomQuery {
    /// A `session` that is not zero can ask for changes of what it was told.
    /// Its `turn` tells this request from its earlier ones.
    Document {
        depth: i32,
        whitespace: bool,
        session: u32,
        turn: u32,
    },
    Describe {
        document: String,
        node: u32,
        depth: i32,
        whitespace: bool,
        session: u32,
    },
    Children {
        document: String,
        node: u32,
        depth: i32,
        whitespace: bool,
        session: u32,
    },
    Attributes {
        document: String,
        node: u32,
    },
    Html {
        document: String,
        node: u32,
    },
    Select {
        document: String,
        node: u32,
        selector: String,
        all: bool,
        session: u32,
    },
    /// Waits for the next changes.
    Changes {
        document: String,
        session: u32,
        turn: u32,
    },
    Unwatch {
        document: String,
        session: u32,
        turn: u32,
    },
    /// The boxes of a node, or only the areas of its content.
    Measure {
        document: String,
        node: u32,
        quads: bool,
    },
}

#[cfg(all(not(target_os = "macos"), feature = "smoke"))]
thread_local! {
    /// Workflows can try the script here, too.
    pub static WITHOUT_NATIVE_BOXES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn measures_itself() -> bool {
    #[cfg(all(not(target_os = "macos"), feature = "smoke"))]
    return WITHOUT_NATIVE_BOXES.get();
    #[cfg(not(all(not(target_os = "macos"), feature = "smoke")))]
    return cfg!(target_os = "macos");
}

impl DomQuery {
    /// The page must still be on the approved origin when the script runs.
    pub fn script(&self, origin: &str) -> Result<String> {
        if let Self::Select { selector, .. } = self {
            ensure!(selector.len() <= MAX_SELECTOR, "The selector is too long");
        }
        let mut request = serde_json::to_value(self)?;
        request["origin"] = origin.into();
        if matches!(self, Self::Changes { .. }) {
            request["patience"] = (PATIENCE.as_millis() as u64).into();
        }
        // WebKit has no function for this, so the script measures the node.
        if matches!(self, Self::Measure { .. }) && measures_itself() {
            request["own"] = true.into();
        }
        Ok(format!("{}({request})", SCRIPT.trim_end()))
    }
}

/// Keep either a value or a short reason the script could not supply one.
pub fn dom_reply(text: &str) -> Result<Value> {
    ensure!(text.len() <= MAX_REPLY, "The page returned too much data");
    let mut reply: Value = serde_json::from_str(text)?;
    if let Some(reason) = reply["error"].as_str() {
        return Ok(json!({"error":reason}));
    }
    let value = reply
        .get_mut("value")
        .context("The page returned an unexpected reply")?;
    Ok(json!({"value":value.take()}))
}

/// "null" for a blank page, as in the page's own location.origin.
pub fn page_origin(url: &str) -> Option<String> {
    Some(url::Url::parse(url).ok()?.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_reach_the_fixed_script_as_data() {
        let query: DomQuery = serde_json::from_value(json!({
            "op":"select","document":"a-1","node":3,"selector":"\"})+alert(1)//\u{2028}</script>","all":true,"session":2
        }))
        .unwrap();
        let script = query.script("https://example.org").unwrap();
        let request = script.strip_prefix(SCRIPT.trim_end()).unwrap();
        let request = request
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(request).unwrap(),
            json!({
                "op":"select","document":"a-1","node":3,"all":true,"session":2,
                "origin":"https://example.org",
                "selector":"\"})+alert(1)//\u{2028}</script>"
            })
        );
        let long = DomQuery::Select {
            document: String::new(),
            node: 1,
            selector: "a".repeat(MAX_SELECTOR + 1),
            all: false,
            session: 0,
        };
        assert!(long.script("null").is_err());
        for unknown in [
            json!({"op":"evaluate","expression":"1"}),
            json!({"op":"html","document":"a","node":-1}),
        ] {
            assert!(serde_json::from_value::<DomQuery>(unknown).is_err());
        }
    }

    #[test]
    fn only_a_page_that_can_wait_does() {
        let query = DomQuery::Changes {
            document: "a".into(),
            session: 1,
            turn: 1,
        };
        let script = query.script("null").unwrap();
        let patience = if cfg!(target_os = "macos") { 0 } else { 20_000 };
        assert!(script.contains(&format!(r#""patience":{patience}"#)));
        let query = DomQuery::Unwatch {
            document: "a".into(),
            session: 1,
            turn: 1,
        };
        assert!(!query.script("null").unwrap().contains(r#""patience""#));
    }

    #[test]
    fn replies_hold_one_value_or_reason() {
        assert_eq!(
            dom_reply(r#"{"value":null,"extra":1}"#).unwrap(),
            json!({"value":null})
        );
        assert_eq!(
            dom_reply(r#"{"error":"stale","value":1}"#).unwrap(),
            json!({"error":"stale"})
        );
        for text in ["", "[]", "{}", r#""text""#] {
            assert!(dom_reply(text).is_err(), "{text}");
        }
    }

    #[test]
    fn blank_and_network_origins_match_the_page() {
        for (url, origin) in [
            ("about:blank", "null"),
            ("http://127.0.0.1:8080/a?b#c", "http://127.0.0.1:8080"),
            ("https://example.org:443/", "https://example.org"),
        ] {
            assert_eq!(page_origin(url).as_deref(), Some(origin));
        }
    }
}
