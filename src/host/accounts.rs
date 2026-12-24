//! What extensions report about accounts. Tokens stay with their provider.
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Accounts {
    pub providers: Vec<Provider>,
    pub requests: Vec<Request>,
    /// Extensions that used an account.
    pub clients: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Provider {
    pub id: String,
    pub label: String,
    pub accounts: Vec<String>,
    /// Whether it could not say who is signed in.
    pub failed: bool,
}

/// An extension waits for a session.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Request {
    pub id: u64,
    pub title: String,
    /// Somebody is signed in, and the extension may not use it yet.
    pub access: bool,
}

/// An extension wants to sign in, or to use somebody's account.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Consent {
    pub request_id: u64,
    pub extension: String,
    #[serde(default)]
    pub name: Option<String>,
    pub provider: String,
    #[serde(default)]
    pub account: Option<String>,
    pub scopes: Vec<String>,
    /// Somebody is signed in already.
    #[serde(default)]
    pub again: bool,
    /// Why the extension asks.
    #[serde(default)]
    pub detail: Option<String>,
}

impl Consent {
    /// The question and what is below it.
    pub fn text(&self) -> [String; 2] {
        let name = self.name.as_deref().unwrap_or(&self.extension);
        let provider = &self.provider;
        let question = match &self.account {
            _ if self.again => {
                format!("The extension '{name}' wants you to sign in again using {provider}.")
            }
            Some(account) => {
                format!(
                    "The extension '{name}' wants to access the {provider} account '{account}'."
                )
            }
            None => format!("The extension '{name}' wants to sign in using {provider}."),
        };
        let mut lines: Vec<_> = self
            .detail
            .iter()
            .filter(|text| !text.is_empty())
            .cloned()
            .collect();
        lines.push(format!("Extension: {}", self.extension));
        if !self.scopes.is_empty() {
            lines.push(format!("Requested scopes: {}", self.scopes.join(", ")));
        }
        lines.push("The extension keeps this access until you take it back with Manage Trusted Extensions or sign out.".into());
        [question, lines.join("\n")]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_question_names_the_extension_the_account_and_the_reason() {
        let ask = |more: serde_json::Value| {
            let mut value = json!({"requestId": 1, "extension": "local.notes", "name": "Notes",
                "provider": "Local", "scopes": ["email", "files"]});
            value
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            serde_json::from_value::<Consent>(value).unwrap().text()
        };
        let [question, detail] = ask(json!({"detail": "To share your notes."}));
        assert_eq!(
            question,
            "The extension 'Notes' wants to sign in using Local."
        );
        let start =
            "To share your notes.\nExtension: local.notes\nRequested scopes: email, files\n";
        assert!(detail.starts_with(start), "{detail}");
        let [question, _] = ask(json!({"account": "Alice"}));
        assert_eq!(
            question,
            "The extension 'Notes' wants to access the Local account 'Alice'."
        );
        let [question, detail] = ask(json!({"again": true, "name": null, "scopes": []}));
        let again = "The extension 'local.notes' wants you to sign in again using Local.";
        assert_eq!(question, again);
        assert!(
            detail.starts_with("Extension: local.notes\nThe extension keeps"),
            "{detail}"
        );
    }
}
