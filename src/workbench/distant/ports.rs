//! Links to a port over there, and what the status bar says about them. An
//! address such as localhost:3000 means the computer whose program has
//! printed it.
use super::*;
use url::Url;

fn is_local(url: &Url) -> bool {
    let host = url.host_str();
    matches!(url.scheme(), "http" | "https")
        && url.port().is_some()
        && matches!(host, Some("localhost" | "127.0.0.1" | "0.0.0.0"))
}

/// Also as a part of another address, such as a sign-in that comes back.
fn leads_to_port(link: &str) -> bool {
    let part = |text: &str| Url::parse(text).is_ok_and(|url| is_local(&url));
    let Ok(url) = Url::parse(link) else {
        return false;
    };
    let is_page = matches!(url.scheme(), "http" | "https");
    is_page && (is_local(&url) || url.query_pairs().any(|(_, value)| part(&value)))
}

impl Workbench {
    /// Open a link that a terminal shows if it means a port over there. The
    /// extension host forwards the port first.
    pub(in crate::workbench) fn opens_port(
        &mut self,
        link: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let forwards = self.settings.get("remote.forwardOnOpen", "") != false;
        if self.authority().is_none() || !forwards || !leads_to_port(link) {
            return false;
        }
        if self.distant.reach() == Reach::Lost {
            self.message("info", self.unconnected(), cx);
        } else if self.require_trust_there(cx) && (self.host.is_some() || self.start_host(w, cx)) {
            self.send(json!({"type": "openForwarded", "url": link}));
        }
        true
    }

    /// How many ports the window forwards, and which.
    pub(in crate::workbench) fn ports_note(&self) -> Option<(String, String)> {
        self.authority()?;
        let ports = self.ports.all.iter();
        let ports: Vec<_> = ports.map(|port| port.port.to_string()).collect();
        let tip = match ports.is_empty() {
            true => "No Ports Forwarded".into(),
            false => format!("Forwarded Ports: {}", ports.join(", ")),
        };
        Some((ports.len().to_string(), tip))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_of_the_own_computer_leads_to_a_port() {
        for link in [
            "http://localhost:3000",
            "https://127.0.0.1:8443/a?b=c",
            "http://0.0.0.0:5000/",
            "https://sign.in/?back=http%3A%2F%2Flocalhost%3A3000%2Fdone",
        ] {
            assert!(leads_to_port(link), "{link}");
        }
        for link in [
            "http://localhost",
            "https://example.com:3000",
            "file://localhost/a",
            "ftp://localhost:21",
            "https://sign.in/?port=3000",
            "text",
        ] {
            assert!(!leads_to_port(link), "{link}");
        }
    }
}
