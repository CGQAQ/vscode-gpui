//! A single, user-approved HTTPS CONNECT on macOS. Only the workbench
//! authenticates a proxy. The extension host gets the destination stream.
use super::*;
use std::net::{Shutdown, TcpStream};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

mod gss;
mod transport;

#[derive(Clone)]
struct Route {
    proxy: String,
    host: String,
    port: u16,
    target: String,
    authority: String,
}

fn dns(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host
            .rsplit('.')
            .next()
            .is_some_and(|part| part.starts_with(|c: char| c.is_ascii_lowercase()))
        && host.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

impl Route {
    fn new(proxy: &str, target: &str) -> Option<Self> {
        if proxy.len() > 320 || target.len() > 320 {
            return None;
        }
        let (host, port) = proxy.strip_prefix("https://")?.rsplit_once(':')?;
        let port = port.parse::<u16>().ok()?;
        // Compare the exact spelling, including an explicit :443. URL
        // normalization would silently remove the user's port selection.
        if !dns(host) || port == 0 || proxy != format!("https://{host}:{port}") {
            return None;
        }
        let url = url::Url::parse(target).ok()?;
        let name = url.domain()?;
        let dest = url.port_or_known_default()?;
        if url.scheme() != "https"
            || !dns(name)
            || dest == 0
            || name == host
            || url.origin().ascii_serialization() != target
        {
            return None;
        }
        Some(Self {
            proxy: proxy.to_owned(),
            host: host.to_owned(),
            port,
            target: target.to_owned(),
            authority: format!("{name}:{dest}"),
        })
    }

    fn description(&self) -> String {
        format!(
            "Proxy  {}\nService  HTTP/{}\nDestination  {}\n\n\
             An extension requested this connection. This proxy asked for Kerberos over verified TLS. \
             Use your current macOS Kerberos identity to identify yourself to this proxy for one connection?",
            self.proxy, self.host, self.target
        )
    }

    fn allowed(&self, user: &Value) -> bool {
        user["http.proxy"].as_str() == Some(self.proxy.as_str())
            && user["http.proxyKerberosAllowedProxies"]
                .as_array()
                .is_some_and(|allowed| {
                    allowed
                        .iter()
                        .any(|raw| raw.as_str() == Some(self.proxy.as_str()))
                })
            && user.get("http.proxyStrictSSL").is_none_or(|v| v == true)
            && user
                .get("http.proxySupport")
                .is_none_or(|v| matches!(v.as_str(), Some("on" | "fallback" | "override")))
            && [
                "http.proxyAuthorization",
                "http.proxyKerberosServicePrincipal",
            ]
            .iter()
            .all(|key| user.get(*key).is_none_or(|v| v == ""))
    }
}

pub(super) struct Pending {
    pub(super) id: u64,
    ticket: Arc<Ticket>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.ticket.revoke();
    }
}

struct Ticket {
    route: Route,
    pid: u32,
    active: AtomicBool,
    started: Instant,
    bypass: Value,
    socket: Mutex<Option<TcpStream>>,
}

impl Ticket {
    fn new(route: Route, pid: u32, user: &Value) -> Self {
        Self {
            route,
            pid,
            active: AtomicBool::new(true),
            started: Instant::now(),
            bypass: user["http.noProxy"].clone(),
            socket: Mutex::new(None),
        }
    }

    // A cloned handle lets cancellation interrupt even a blocked TLS read
    // or write. No network I/O is performed under the mutex.
    fn watch(&self, stream: &TcpStream) -> anyhow::Result<()> {
        let mut socket = self
            .socket
            .lock()
            .map_err(|_| anyhow::anyhow!("Proxy unavailable"))?;
        anyhow::ensure!(self.active());
        *socket = Some(stream.try_clone()?);
        Ok(())
    }

    fn revoke(&self) {
        self.active.store(false, Ordering::Release);
        let socket = self.socket.lock().ok().and_then(|mut slot| slot.take());
        if let Some(socket) = socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    fn authorized(&self, trusted: bool, user: &Value) -> bool {
        trusted && self.route.allowed(user) && self.bypass == user["http.noProxy"]
    }

    fn active(&self) -> bool {
        self.active.load(Ordering::Acquire) && self.started.elapsed() < Duration::from_secs(75)
    }

    fn current(&self, app: &Workbench) -> bool {
        self.active()
            && self.authorized(app.trust.trusted, &app.settings.user)
            && app.host.as_ref().and_then(Host::process_id) == Some(self.pid)
    }

    // Recheck the actual user file on the worker. A settings watcher may
    // not have delivered changes made while the native prompt was open.
    fn allowed(&self) -> bool {
        self.active()
            && settings::profile()
                .and_then(|dir| settings::read(&dir.join("settings.json"), json!({})))
                .is_ok_and(|user| self.authorized(true, &user))
            && self.active()
    }
}

// Keep blocking socket I/O and the system broker off the GPUI executors.
// Only one pending operation is admitted per workbench.
async fn worker<T: Send + 'static>(
    operation: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Option<T> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .spawn(move || {
            let _ = tx.send_blocking(operation().ok());
        })
        .ok()?;
    rx.recv().await.ok()?
}

impl Workbench {
    pub(super) fn recheck_proxy_authorization(&self) {
        if let Some(pending) = &self.proxy_tunnel
            && !pending.ticket.current(self)
        {
            pending.ticket.revoke();
        }
    }

    pub(super) fn negotiate_proxy(
        &mut self,
        id: u64,
        proxy: String,
        target: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((route, pid)) =
            Route::new(&proxy, &target).zip(self.host.as_ref().and_then(Host::process_id))
        else {
            self.reply(id, false, Value::Null);
            return;
        };
        let ticket = Arc::new(Ticket::new(route, pid, &self.settings.user));
        if cfg!(any(test, feature = "smoke"))
            || self.proxy_tunnel.is_some()
            || !ticket.current(self)
        {
            self.reply(id, false, Value::Null);
            return;
        }
        self.proxy_tunnel = Some(Pending {
            id,
            ticket: ticket.clone(),
        });
        cx.spawn_in(window, async move |this, cx| {
            let mut answered = false;
            // Never forward transport, GSS or settings errors to the host.
            let _: Option<()> = async {
                let probe = ticket.clone();
                let challenge = worker(move || transport::challenge(&probe)).await?;
                let prompt = this
                    .update_in(cx, |app, w, cx| {
                        (ticket.current(app) && challenge.fresh()).then(|| {
                            w.prompt(
                                PromptLevel::Warning,
                                "Use Kerberos once for this proxy?",
                                Some(&ticket.route.description()),
                                &["Cancel", "Use Once"],
                                cx,
                            )
                        })
                    })
                    .ok()??;
                if !matches!(prompt.await, Ok(1))
                    || !this.read_with(cx, |app, _| ticket.current(app)).ok()?
                {
                    return None;
                }
                let approved = ticket.clone();
                let tunnel = worker(move || challenge.approve(&approved)).await?;
                this.update(cx, |app, _| {
                    if !ticket.current(app) {
                        return None;
                    }
                    app.reply(id, true, tunnel.lease());
                    answered = true;
                    Some(())
                })
                .ok()??;
                let serving = ticket.clone();
                worker(move || tunnel.serve(&serving)).await
            }
            .await;
            let _ = this.update(cx, |app, _| {
                // A stale completion must never answer or cancel a new host.
                if app
                    .proxy_tunnel
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(&ticket, &p.ticket))
                {
                    app.proxy_tunnel.take();
                    if !answered {
                        app.reply(id, false, Value::Null);
                    }
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_authorization_expires_on_trust_settings_or_host_revocation() {
        let proxy = "https://proxy.example:8443";
        let route = Route::new(proxy, "https://docs.example").unwrap();
        let mut user = json!({"http.proxy":proxy,"http.proxyKerberosAllowedProxies":[proxy]});
        let ticket = Arc::new(Ticket::new(route, 123, &user));
        let pending = Pending {
            id: 1,
            ticket: ticket.clone(),
        };
        assert!(ticket.active() && ticket.authorized(true, &user));
        assert!(!ticket.authorized(false, &user));
        user["http.noProxy"] = json!(["docs.example"]);
        assert!(!ticket.authorized(true, &user));
        user["http.noProxy"] = Value::Null;
        user["http.proxyKerberosAllowedProxies"] = json!([]);
        assert!(!ticket.authorized(true, &user));
        drop(pending);
        assert!(!ticket.active());
    }

    #[test]
    fn proxy_requires_an_exact_user_allowlist_and_strict_tls() {
        let proxy = "https://proxy.example:443";
        let target = "https://docs.example";
        let route = Route::new(proxy, target).unwrap();
        assert_eq!(route.authority, "docs.example:443");
        let mut user = json!({"http.proxy":proxy});
        assert!(!route.allowed(&user));
        user["http.proxyKerberosAllowedProxies"] =
            json!(["https://proxy.example", "https://proxy.example:8443"]);
        assert!(!route.allowed(&user));
        user["http.proxyKerberosAllowedProxies"] = json!([proxy]);
        assert!(route.allowed(&user));
        for (key, value) in [
            ("http.proxy", json!("https://proxy.example:8443")),
            ("http.proxyStrictSSL", json!(false)),
            ("http.proxySupport", json!("off")),
            ("http.proxyAuthorization", json!("candidate")),
            (
                "http.proxyKerberosServicePrincipal",
                json!("HTTP/unrelated.example"),
            ),
        ] {
            let mut stale = user.clone();
            stale[key] = value;
            assert!(!route.allowed(&stale));
        }
        for invalid in [
            "https://proxy.example",
            "https://proxy.example:0443",
            "http://proxy.example:443",
            "https://a@proxy.example:443",
            "https://127.0.0.1:443",
            "https://proxy.example.:443",
            "https://proxy.example:443/",
            "https://proxy.example:0",
            "https://proxy.example:65536",
        ] {
            assert!(Route::new(invalid, target).is_none());
        }
        for invalid in [
            "https://proxy.example",
            "https://127.0.0.1",
            "https://docs.example/",
            "https://user@docs.example",
            "http://docs.example",
            "https://docs.example?x",
            "https://docs.example:0",
        ] {
            assert!(Route::new(proxy, invalid).is_none());
        }
    }
}
