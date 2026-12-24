//! What the user approved once and for all: publishers of extensions, and
//! extensions that may open links. No project and no extension can add to it.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::workbench) const PUBLISHERS: &str =
    "workbench.extensions.action.manageTrustedPublishers";
pub(in crate::workbench) const LINKS: &str =
    "workbench.extensions.action.manageAuthorizedExtensionURIs";
pub(in crate::workbench) const CONFIRMED: &str = "extensions.confirmedUriHandlerExtensionIds";
const FILE: &str = "extension-trust.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Trust {
    /// Only packages that Open VSX signed say who their publisher is.
    publishers: BTreeSet<String>,
    links: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Publishers,
    Links,
}

impl Trust {
    fn list(&mut self, kind: Kind) -> &mut BTreeSet<String> {
        match kind {
            Kind::Publishers => &mut self.publishers,
            Kind::Links => &mut self.links,
        }
    }
}

fn load() -> anyhow::Result<Trust> {
    kept::load(&settings::profile()?, FILE)
}

/// What was approved, to take something back.
pub(in crate::workbench) struct Approvals {
    kind: Kind,
    names: Vec<String>,
}

impl Approvals {
    pub fn prompt(&self) -> &'static str {
        match self.kind {
            Kind::Publishers => "Select a publisher that you no longer trust",
            Kind::Links => "Select an extension that has to ask again before it opens a URI",
        }
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }
}

/// The long middle of an address says little.
fn short(url: &str) -> String {
    let count = url.chars().count();
    if count <= 400 {
        return url.to_owned();
    }
    let first: String = url.chars().take(300).collect();
    let last: String = url.chars().skip(count - 80).collect();
    format!("{first} … {last}")
}

/// How the review of an installation starts, and what it says about the
/// publishers. The value tells whether Open VSX signed all their packages.
pub(crate) fn review(publishers: &BTreeMap<String, bool>) -> (&'static str, String) {
    describe(publishers, &load().unwrap_or_default().publishers)
}

fn describe(
    publishers: &BTreeMap<String, bool>,
    trusted: &BTreeSet<String>,
) -> (&'static str, String) {
    let names = |wanted: &dyn Fn(&String, bool) -> bool| {
        let names = publishers
            .iter()
            .filter(|(name, signed)| wanted(name, **signed));
        names
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let new = names(&|name, signed| signed && !trusted.contains(name));
    let unsigned = names(&|_, signed| !signed);
    let mut text = String::new();
    if !new.is_empty() {
        text += &format!("You install something of these publishers for the first time: {new}\n\n");
    }
    if !unsigned.is_empty() {
        text += &format!(
            "No signature confirms that these publishers made the packages: {unsigned}\n\n"
        );
    }
    match text.is_empty() {
        true => ("Install", text),
        false => ("Trust and install", text),
    }
}

/// The user approved an installation with these publishers.
pub(crate) fn approve(publishers: BTreeMap<String, bool>) -> anyhow::Result<()> {
    let signed = publishers.into_iter().filter(|(_, signed)| *signed);
    let mut signed: Vec<_> = signed.map(|(name, _)| name).collect();
    if !signed.is_empty() {
        let known = load().unwrap_or_default().publishers;
        signed.retain(|name| !known.contains(name));
    }
    if signed.is_empty() {
        return Ok(());
    }
    let dir = settings::profile()?;
    kept::change(&dir, FILE, |all: &mut Trust| all.publishers.extend(signed))?;
    Ok(())
}

impl Workbench {
    pub(in crate::workbench) fn trust_publishers(&mut self, publishers: BTreeMap<String, bool>) {
        if let Err(error) = approve(publishers) {
            self.log(format!("Cannot save trusted publishers. {error:#}"));
        }
    }

    pub(super) fn manage_approvals(
        &mut self,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = match command {
            PUBLISHERS => Kind::Publishers,
            _ => Kind::Links,
        };
        match load() {
            Ok(mut trust) => {
                let names: Vec<_> = trust.list(kind).iter().cloned().collect();
                if !names.is_empty() {
                    let approvals = Approvals { kind, names };
                    return self.pick(Picker::Approvals(approvals), w, cx);
                }
                let text = match kind {
                    Kind::Publishers => "There are no trusted publishers.",
                    Kind::Links => "There are currently no authorized extension URIs.",
                };
                self.message("info", text, cx);
            }
            Err(error) => self.message("error", format!("{error:#}"), cx),
        }
    }

    pub(in crate::workbench) fn take_approval_back(
        &mut self,
        approvals: Approvals,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = approvals.names.get(index) else {
            return;
        };
        let saved = settings::profile().and_then(|dir| {
            kept::change(&dir, FILE, |all: &mut Trust| {
                all.list(approvals.kind).remove(name);
            })
        });
        match (saved, approvals.kind) {
            (Err(error), _) => {
                self.message("error", format!("Could not change this. {error:#}"), cx);
            }
            (Ok(_), Kind::Publishers) => {
                let text = format!(
                    "{name} is no longer a trusted publisher. Installed extensions stay installed."
                );
                self.message("info", text, cx);
            }
            (Ok(_), Kind::Links) => {
                let text = format!("{name} has to ask again before it opens a URI.");
                self.message("info", text, cx);
            }
        }
    }

    /// Ask before a link reaches the extension that it names.
    pub(in crate::workbench) fn ask_extension_uri(
        &mut self,
        request: u64,
        id: &str,
        name: &str,
        url: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = id.to_ascii_lowercase();
        let listed = self.settings.user[CONFIRMED].as_array();
        let listed = listed.into_iter().flatten().filter_map(Value::as_str);
        let allowed = { listed }.any(|own| own.eq_ignore_ascii_case(&id))
            || load().is_ok_and(|trust| trust.links.contains(&id));
        if allowed {
            return self.reply(request, true, json!(true));
        }
        let Some(sender) = self.host.as_ref().map(|host| host.sender.clone()) else {
            return;
        };
        let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
        let prompt = w.ask(
            PromptLevel::Warning,
            &format!("Allow '{name}' extension to open this URI?"),
            Some(&format!("{}\n\n{id}", short(url))),
            &["Cancel", "Open", "Open and Don't Ask Again"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = prompt.await.unwrap_or(0);
            if answer == 2 {
                let _ = this.update(cx, |app, _| {
                    let saved = settings::profile().and_then(|dir| {
                        kept::change(&dir, FILE, |all: &mut Trust| {
                            all.links.insert(id);
                        })
                    });
                    if let Err(error) = saved {
                        app.log(format!("Cannot save the answer about links. {error:#}"));
                    }
                });
            }
            let ok = answer > 0;
            let _ = sender.send(json!({"type":"result", "requestId":request, "ok":ok, "value":ok}));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_addresses_keep_their_start_and_end() {
        assert_eq!(short("code-gpui://a.b/c"), "code-gpui://a.b/c");
        let long = format!("code-gpui://a.b/{}/end", "ä".repeat(900));
        let text = short(&long);
        assert!(text.starts_with("code-gpui://a.b/ä") && text.ends_with("ä/end"));
        assert!(text.chars().count() < 400);
    }

    #[test]
    fn only_signed_packages_of_known_publishers_need_no_trust() {
        let trusted = BTreeSet::from(["known".to_owned()]);
        let ask = |all: &[(&str, bool)]| {
            let all = all
                .iter()
                .map(|(name, signed)| ((*name).to_owned(), *signed));
            describe(&all.collect(), &trusted)
        };
        assert_eq!(ask(&[("known", true)]), ("Install", String::new()));
        let (title, text) = ask(&[("known", true), ("other", true)]);
        assert_eq!(title, "Trust and install");
        assert!(
            text.contains("first time: other\n") && !text.contains("known"),
            "{text}"
        );
        let (title, text) = ask(&[("known", false)]);
        assert_eq!(title, "Trust and install");
        assert!(
            text.contains("No signature") && text.contains("known"),
            "{text}"
        );
    }

    #[test]
    fn approvals_of_both_kinds_stay_apart() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let add = |kind, name: &str| {
            kept::change(dir.path(), FILE, |all: &mut Trust| {
                all.list(kind).insert(name.to_owned());
            })
        };
        add(Kind::Publishers, "pub")?;
        let next = add(Kind::Links, "pub.one")?;
        assert!(next.publishers.contains("pub") && !next.publishers.contains("pub.one"));
        assert_eq!(kept::load::<Trust>(dir.path(), FILE)?, next);
        Ok(())
    }
}
