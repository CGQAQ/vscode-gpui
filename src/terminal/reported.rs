//! Some variables of a shell, such as its PATH. A shell with integration tells
//! them at every prompt if a setting asks for it. Only what comes with the
//! secret word of its script counts, since any program can write the same.
use super::marks::unescape;
use serde_json::Value;
use std::collections::BTreeMap;

/// What the scripts report, as in Code - OSS.
pub(super) const NAMES: &str = "PATH,VIRTUAL_ENV,HOME,SHELL,PWD";

#[derive(Debug, Default)]
pub(super) struct Reported {
    /// Nothing is expected without one.
    pub secret: Option<String>,
    vars: BTreeMap<String, String>,
    /// These are not complete yet.
    next: Option<BTreeMap<String, String>>,
}

impl Reported {
    /// Nothing before the first report.
    pub fn vars(&self) -> Option<&BTreeMap<String, String>> {
        (!self.vars.is_empty()).then_some(&self.vars)
    }

    pub fn osc(&mut self, params: &[&[u8]]) {
        let [b"633", kind, rest @ ..] = params else {
            return;
        };
        let secret = self.secret.as_deref().map(str::as_bytes);
        let knows = |at: usize| secret.is_some() && rest.get(at).copied() == secret;
        match (*kind, rest) {
            (b"EnvJson", [text, ..]) if knows(1) => {
                if let Ok(Value::Object(vars)) = serde_json::from_str(&unescape(text)) {
                    let vars = vars.into_iter().filter_map(|(name, value)| match value {
                        Value::String(value) => Some((name, value)),
                        _ => None,
                    });
                    self.vars = vars.collect();
                }
            }
            (b"EnvSingleStart", [clear, ..]) => {
                let old = || match *clear {
                    b"1" => BTreeMap::new(),
                    _ => self.vars.clone(),
                };
                self.next = knows(1).then(old);
            }
            (b"EnvSingleEntry" | b"EnvSingleDelete", [name, value, ..]) if knows(2) => {
                let name = String::from_utf8_lossy(name).into_owned();
                if let Some(next) = &mut self.next {
                    match *kind {
                        b"EnvSingleEntry" => next.insert(name, unescape(value)),
                        _ => next.remove(&name),
                    };
                }
            }
            (b"EnvSingleEnd", _) if knows(0) => {
                if let Some(next) = self.next.take() {
                    self.vars = next;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(reported: &mut Reported, text: &str) {
        let params: Vec<_> = text.split(';').map(str::as_bytes).collect();
        reported.osc(&[&[&b"633"[..]], &params[..]].concat());
    }

    #[test]
    fn only_the_script_of_the_shell_can_report() {
        let mut shell = Reported::default();
        send(&mut shell, r#"EnvJson;{"PATH":"/a"};"#);
        assert_eq!(shell.vars(), None);
        shell.secret = Some("word".into());
        send(&mut shell, r#"EnvJson;{"PATH":"/evil"};other"#);
        send(&mut shell, r#"EnvJson;{"PATH":"/evil"}"#);
        assert_eq!(shell.vars(), None);
        send(&mut shell, r#"EnvJson;{"PATH":"/a\x3b/b","N":1};word"#);
        assert_eq!(shell.vars().unwrap()["PATH"], "/a;/b");
        assert_eq!(shell.vars().unwrap().len(), 1);
    }

    #[test]
    fn variables_can_come_one_by_one() {
        let mut shell = Reported {
            secret: Some("word".into()),
            ..Default::default()
        };
        for text in [
            "EnvSingleStart;0;word",
            "EnvSingleEntry;PATH;/a\\x20b;word",
            "EnvSingleEntry;HOME;/home;word",
            "EnvSingleEntry;PATH;/evil;other",
        ] {
            send(&mut shell, text);
            assert_eq!(shell.vars(), None);
        }
        send(&mut shell, "EnvSingleEnd;word;");
        assert_eq!(shell.vars().unwrap()["PATH"], "/a b");
        for text in [
            "EnvSingleStart;0;word",
            "EnvSingleDelete;HOME;/home;word",
            "EnvSingleEnd;word",
        ] {
            send(&mut shell, text);
        }
        assert_eq!(shell.vars().unwrap().len(), 1);
        for text in ["EnvSingleStart;1;other", "EnvSingleEnd;word"] {
            send(&mut shell, text);
        }
        assert_eq!(shell.vars().unwrap().len(), 1);
    }
}
