//! The way to another computer, as the resolver of an extension names it.
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Resolved {
    pub attempt: u64,
    #[serde(default)]
    host: String,
    #[serde(default)]
    port: u16,
    /// Leads to a connection that the extension carries itself.
    pipe: Option<String>,
    token: Option<String>,
    /// A code and a text, if there is no way.
    error: Option<Value>,
}

/// The token is a password, so it never gets into a log.
impl std::fmt::Debug for Resolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let error = &self.error;
        write!(
            f,
            "Resolved({}, {}:{}, {error:?})",
            self.attempt, self.host, self.port
        )
    }
}

impl From<Resolved> for Value {
    fn from(it: Resolved) -> Self {
        match it.error {
            Some(error) => json!({"attempt": it.attempt, "error": error}),
            None if it.pipe.is_some() => {
                json!({"attempt": it.attempt, "pipe": it.pipe, "token": it.token})
            }
            None => json!({"attempt": it.attempt, "host": it.host, "port": it.port,
                "token": it.token}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_passed_on_but_never_shown() {
        let sent = json!({"attempt": 1, "host": "::1", "port": 80, "token": "secret"});
        let resolved: Resolved = serde_json::from_value(sent.clone()).unwrap();
        assert!(!format!("{resolved:?}").contains("secret"));
        assert_eq!(Value::from(resolved), sent);
        let sent = json!({"attempt": 3, "pipe": "/tmp/link", "token": "secret"});
        let resolved: Resolved = serde_json::from_value(sent.clone()).unwrap();
        assert_eq!(Value::from(resolved), sent);
        let sent = json!({"attempt": 2, "error": {"code": "NotAvailable", "text": "Off"}});
        let resolved: Resolved = serde_json::from_value(sent.clone()).unwrap();
        assert_eq!(Value::from(resolved), sent);
    }
}
