//! Extensions may ask for another extension. The user decides before
//! anything is sent, downloaded or changed.
use super::*;
use crate::{
    host::{ExtensionAsk, queue::Sender},
    workbench::details::Section,
};
use registry::versions;
use semver::Version;

const INSTALL: &str = "An extension wants to install another one";

/// Tells the extension that waits how it ended. Without a word before it goes
/// away, the user canceled. After an installation nobody waits, because the
/// extension host starts again.
pub(in crate::workbench) struct Answer {
    sender: Sender,
    request: u64,
    ok: bool,
    error: Option<String>,
}

impl Answer {
    fn done(mut self) {
        self.ok = true;
    }

    pub(super) fn fail(mut self, error: impl Into<String>) {
        self.error = Some(error.into());
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        let _ = self.sender.send(json!({
            "type":"result", "requestId":self.request, "ok":self.ok, "value":self.error
        }));
    }
}

/// What an extension says must not look like a part of the question.
fn quoted(reason: &str) -> String {
    let hidden = |c: char| {
        c.is_control() || matches!(c, '“' | '”' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let words = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    let text: String = words.chars().filter(|c| !hidden(*c)).take(300).collect();
    match text.as_str() {
        "" => "An extension asks for this.\n\n".to_owned(),
        text => format!("An extension asks for this. It says: “{text}”\n\n"),
    }
}

fn section(tab: &str) -> Option<Section> {
    Some(match tab {
        "readme" => Section::Details,
        "features" => Section::Features,
        "changelog" => Section::Changelog,
        "dependencies" => Section::Dependencies,
        "extensionPack" => Section::Pack,
        _ => return None,
    })
}

impl Workbench {
    pub(in crate::workbench) fn extension_request(
        &mut self,
        request: u64,
        ask: ExtensionAsk,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let answer = Answer {
            sender: host.sender.clone(),
            request,
            ok: false,
            error: None,
        };
        let changes = ask.op.ends_with("install");
        if changes && self.gallery.installing.is_some() {
            return answer.fail("An extension installation is already in progress.");
        }
        if let Some(file) = ask.file {
            let question = Question {
                reason: quoted(&ask.reason),
                answer: Some(answer),
                ..Default::default()
            };
            return self.install_files_as(vec![file], question, w, cx);
        }
        if registry::split(&ask.id).is_none() || ask.id.len() > 200 {
            return answer.fail("Expected the full ID of an extension, such as publisher.name.");
        }
        match &*ask.op {
            "install" => self.install_asked(ask, answer, w, cx),
            "uninstall" => self.uninstall_asked(&ask.id, answer, w, cx),
            _ => self.open_asked(&ask, answer, w, cx),
        }
    }

    fn install_asked(
        &mut self,
        ask: ExtensionAsk,
        answer: Answer,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = ask.id;
        let path = self.installed_package(&id).cloned();
        let current = self.local_info(&id).map(|ext| ext.version.clone());
        let known = path.is_some() || current.is_some() || self.is_bundled(&id);
        let other = match &*ask.version {
            "" => ask.previews && !self.gallery.channels.previews(&id),
            version => current.as_deref() != Some(version),
        };
        let is_far = path.is_none() && self.far_version(&id).is_some();
        if known && (!other || (path.is_none() && !is_far)) {
            if ask.enable && self.explicitly_disabled(&id) {
                return self.enablement_asked(&id, Some(answer), w, cx);
            }
            if other && !ask.version.is_empty() {
                let text = format!("{id} belongs to this window. Its version can't change.");
                return answer.fail(text);
            }
            return answer.done();
        }
        let version = match &*ask.version {
            "" => None,
            text => match Version::parse(text) {
                Ok(version) => Some(version),
                Err(_) => return answer.fail(format!("Invalid version {text}")),
            },
        };
        let what = match (&version, ask.previews) {
            (Some(version), _) => format!("version {version}"),
            (None, true) => "the newest version, which can be a pre-release,".to_owned(),
            (None, false) => "the newest stable version".to_owned(),
        };
        let detail = format!(
            "Code GPUI will send this extension ID to Open VSX and download {what} for review. \
             Nothing is installed until you approve the complete list.\n\n{id}"
        );
        let question = Question {
            ask: Some((INSTALL, detail)),
            reason: quoted(&ask.reason),
            answer: Some(answer),
            ..Default::default()
        };
        let previews = ask.previews;
        self.prepare_install(
            id.clone(),
            question,
            move |dir, installed, session| {
                let target = installed::plan::VersionTarget::capture(dir, &id, path.as_deref())?;
                let choice = match &version {
                    Some(version) => versions::exact(&id, version)?,
                    None => versions::latest(&id, previews)?,
                };
                let choice = choice.with_context(|| match &version {
                    Some(version) => format!("Open VSX has no {id} {version} for this editor"),
                    None => format!("Open VSX has no version of {id} for this editor"),
                })?;
                let (package, source) = choice.fetch(&id, dir)?;
                let selection = Some((target, choice.version.to_string()));
                let mut plan = Plan::new(dir, installed, session, package, source, selection)?;
                plan.wish = match (&version, previews) {
                    (Some(_), _) => Wish::Exactly(choice.is_preview()),
                    (None, true) => Wish::PreReleases,
                    (None, false) => Wish::Next,
                };
                Ok(Some(plan))
            },
            w,
            cx,
        );
    }

    fn uninstall_asked(
        &mut self,
        id: &str,
        answer: Answer,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.installed_package(id).cloned() {
            Some(path) => self.uninstall_as(path, Some(answer), w, cx),
            None if self.far_version(id).is_some() => {
                self.uninstall_there(id, Some(answer), w, cx);
            }
            None if self.is_bundled(id) => answer.fail(format!(
                "Extension '{id}' is a Built-in extension and cannot be uninstalled"
            )),
            None => answer.fail(format!(
                "Extension '{id}' is not installed. Make sure you use the full extension ID, \
                 including the publisher, e.g.: ms-dotnettools.csharp."
            )),
        }
    }

    fn open_asked(
        &mut self,
        ask: &ExtensionAsk,
        answer: Answer,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = &ask.id;
        let known = self.is_known(id);
        if !known && ask.op == "manage" {
            return answer.fail(format!("Extension '{id}' not found."));
        }
        self.show_extension(id, w, cx);
        if known && let Some(section) = section(&ask.tab) {
            self.want_feature(&ask.feature);
            self.extension_section(section, w, cx);
        }
        answer.done();
    }

    fn is_known(&self, id: &str) -> bool {
        self.installed_package(id).is_some() || self.local_info(id).is_some()
    }

    /// Show the page of an extension, or find it in the registry.
    pub(in crate::workbench) fn show_extension(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_known(id) {
            self.preview_local(id, w, cx);
        } else {
            self.lookup_extension(id, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn a_reason_is_one_short_quote() {
        assert_eq!(quoted(" \n"), "An extension asks for this.\n\n");
        assert_eq!(
            quoted("It\n\nneeds” \u{202e}this"),
            "An extension asks for this. It says: “It needs this”\n\n"
        );
        assert!(quoted(&"a".repeat(9000)).len() < 400);
    }
}
