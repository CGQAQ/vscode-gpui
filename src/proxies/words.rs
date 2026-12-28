//! macOS and the desktops of Linux say their proxies through a small program.
//! Nothing there can run a script for the app, so scripts are left out.
#[cfg(not(any(test, windows)))]
use super::System;
use super::{Rules, named};
#[cfg(not(any(test, windows)))]
use std::{
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};

/// How long the words of the system count.
#[cfg(not(any(test, windows)))]
const RECENT: Duration = Duration::from_secs(20);

#[cfg(not(any(test, windows)))]
fn output(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program).args(arguments).output().ok()?;
    (output.status.success()).then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(not(any(test, windows)))]
pub(super) fn system() -> System {
    static KNOWN: Mutex<Option<(Instant, System)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((at, system)) = &*known
        && at.elapsed() < RECENT
    {
        return system.clone();
    }
    let rules = if cfg!(target_os = "macos") {
        output("/usr/sbin/scutil", &["--proxy"]).map(|words| of_mac(&words))
    } else {
        let schema = "org.gnome.system.proxy";
        output("gsettings", &["list-recursively", schema]).map(|words| of_gnome(&words))
    };
    let system = System {
        rules: rules.unwrap_or_default(),
        ..Default::default()
    };
    *known = Some((Instant::now(), system.clone()));
    system
}

/// The lines of `scutil --proxy`, such as `HTTPPort : 8080`.
fn of_mac(words: &str) -> Rules {
    let lines = || {
        words
            .lines()
            .filter_map(|line| line.trim().split_once(" : "))
    };
    let value = |key: &str| {
        let line = lines().find(|(name, _)| *name == key);
        line.map(|(_, value)| value.trim())
    };
    let proxy = |key: &str, kind: &str| {
        let is_on = value(&format!("{key}Enable")) == Some("1");
        let host = value(&format!("{key}Proxy")).filter(|host| is_on && !host.is_empty())?;
        let port = value(&format!("{key}Port")).map(|port| format!(":{port}"));
        named(kind, &format!("{host}{}", port.unwrap_or_default()))
    };
    // The entries of the list have numbers for names.
    let list = lines().filter(|(name, _)| name.bytes().all(|letter| letter.is_ascii_digit()));
    let mut without: Vec<_> = list.map(|(_, rule)| rule.to_ascii_lowercase()).collect();
    if value("ExcludeSimpleHostnames") == Some("1") {
        without.push("<local>".into());
    }
    Rules {
        http: proxy("HTTP", "").into_iter().collect(),
        https: proxy("HTTPS", "").into_iter().collect(),
        others: proxy("SOCKS", "socks5").into_iter().collect(),
        without,
    }
}

/// The lines of `gsettings`, such as `org.gnome.system.proxy.http port 8080`.
fn of_gnome(words: &str) -> Rules {
    let value = |group: &str, key: &str| {
        let line = words.lines().find_map(|line| {
            let line = line.strip_prefix("org.gnome.system.proxy")?;
            let line = line.strip_prefix(group)?.strip_prefix(' ')?;
            line.strip_prefix(key)?.strip_prefix(' ')
        });
        line.map(|value| value.trim().trim_matches('\''))
            .unwrap_or_default()
    };
    if value("", "mode") != "manual" {
        return Rules::default();
    }
    let proxy = |group: &str, kind: &str| {
        let host = Some(value(group, "host")).filter(|host| !host.is_empty())?;
        let port = Some(value(group, "port")).filter(|port| *port != "0");
        let port = port.map(|port| format!(":{port}")).unwrap_or_default();
        named(kind, &format!("{host}{port}"))
    };
    let list = value("", "ignore-hosts").trim_matches(['[', ']']);
    let list = list.split(',').map(|rule| rule.trim().trim_matches('\''));
    Rules {
        http: proxy(".http", "").into_iter().collect(),
        https: proxy(".https", "").into_iter().collect(),
        others: proxy(".socks", "socks5").into_iter().collect(),
        without: list
            .filter(|rule| !rule.is_empty())
            .map(str::to_ascii_lowercase)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn find(rules: &Rules, address: &str) -> String {
        rules.find(&Url::parse(address).unwrap())
    }

    #[test]
    fn a_mac_tells_its_proxies() {
        let words = "<dictionary> {
  ExceptionsList : <array> {
    0 : *.local
    1 : 10.0/16
  }
  ExcludeSimpleHostnames : 1
  FTPPassive : 1
  HTTPEnable : 1
  HTTPPort : 8080
  HTTPProxy : proxy.example
  HTTPSEnable : 0
  HTTPSPort : 3128
  HTTPSProxy : old.example
  ProxyAutoConfigEnable : 0
  SOCKSEnable : 1
  SOCKSPort : 1081
  SOCKSProxy : socks.example
}
";
        let rules = of_mac(words);
        assert_eq!(find(&rules, "http://a.example"), "PROXY proxy.example:8080");
        assert_eq!(
            find(&rules, "https://a.example"),
            "SOCKS5 socks.example:1081"
        );
        for near in [
            "http://printer.local",
            "http://10.0.3.4",
            "https://intranet",
        ] {
            assert_eq!(find(&rules, near), "DIRECT", "{near}");
        }
        let none = of_mac("<dictionary> {\n  HTTPEnable : 0\n}\n");
        assert_eq!(none, Rules::default());
    }

    #[test]
    fn gnome_tells_its_proxies() {
        let words = "org.gnome.system.proxy autoconfig-url ''
org.gnome.system.proxy ignore-hosts ['localhost', '10.0.0.0/8', '*.Corp.example']
org.gnome.system.proxy mode 'manual'
org.gnome.system.proxy use-same-proxy true
org.gnome.system.proxy.ftp host ''
org.gnome.system.proxy.http host 'proxy.example'
org.gnome.system.proxy.http port 8080
org.gnome.system.proxy.https host 'secure.example'
org.gnome.system.proxy.https port 0
org.gnome.system.proxy.socks host ''
org.gnome.system.proxy.socks port 0
";
        let rules = of_gnome(words);
        assert_eq!(find(&rules, "http://a.example"), "PROXY proxy.example:8080");
        assert_eq!(find(&rules, "https://a.example"), "PROXY secure.example:80");
        for near in ["http://10.0.3.4", "https://a.corp.example"] {
            assert_eq!(find(&rules, near), "DIRECT", "{near}");
        }
        assert_eq!(of_gnome(&words.replace("manual", "none")), Rules::default());
        assert_eq!(of_gnome(""), Rules::default());
    }
}
