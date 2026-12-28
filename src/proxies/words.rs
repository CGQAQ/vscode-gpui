//! macOS and the desktops of Linux say their proxies through a small program.
use super::{Rules, System, named};
#[cfg(any(target_os = "linux", not(any(test, windows))))]
use std::process::Command;
#[cfg(not(any(test, windows)))]
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// How long the words of the system count.
#[cfg(not(any(test, windows)))]
const RECENT: Duration = Duration::from_secs(20);

#[cfg(any(target_os = "linux", not(any(test, windows))))]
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
    let system = if cfg!(target_os = "macos") {
        output("/usr/sbin/scutil", &["--proxy"]).map(|words| of_mac(&words))
    } else {
        let schema = "org.gnome.system.proxy";
        output("gsettings", &["list-recursively", schema]).map(|words| of_gnome(&words))
    };
    let system = system.unwrap_or_default();
    *known = Some((Instant::now(), system.clone()));
    system
}

/// The lines of `scutil --proxy`, such as `HTTPPort : 8080`.
fn of_mac(words: &str) -> System {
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
    let script = value("ProxyAutoConfigURLString");
    let has_script = value("ProxyAutoConfigEnable") == Some("1");
    System {
        detects: value("ProxyAutoDiscoveryEnable") == Some("1"),
        script: script.filter(|_| has_script).map(str::to_owned),
        rules: Rules {
            http: proxy("HTTP", "").into_iter().collect(),
            https: proxy("HTTPS", "").into_iter().collect(),
            others: proxy("SOCKS", "socks5").into_iter().collect(),
            without,
        },
    }
}

/// The lines of `gsettings`, such as `org.gnome.system.proxy.http port 8080`.
fn of_gnome(words: &str) -> System {
    let value = |group: &str, key: &str| {
        let line = words.lines().find_map(|line| {
            let line = line.strip_prefix("org.gnome.system.proxy")?;
            let line = line.strip_prefix(group)?.strip_prefix(' ')?;
            line.strip_prefix(key)?.strip_prefix(' ')
        });
        line.map(|value| value.trim().trim_matches('\''))
            .unwrap_or_default()
    };
    let script = value("", "autoconfig-url");
    match value("", "mode") {
        "manual" => {}
        "auto" => {
            return System {
                detects: script.is_empty(),
                script: Some(script.to_owned()).filter(|script| !script.is_empty()),
                ..Default::default()
            };
        }
        _ => return System::default(),
    }
    let proxy = |group: &str, kind: &str| {
        let host = Some(value(group, "host")).filter(|host| !host.is_empty())?;
        let port = Some(value(group, "port")).filter(|port| *port != "0");
        let port = port.map(|port| format!(":{port}")).unwrap_or_default();
        named(kind, &format!("{host}{port}"))
    };
    let list = value("", "ignore-hosts").trim_matches(['[', ']']);
    let list = list.split(',').map(|rule| rule.trim().trim_matches('\''));
    let rules = Rules {
        http: proxy(".http", "").into_iter().collect(),
        https: proxy(".https", "").into_iter().collect(),
        others: proxy(".socks", "socks5").into_iter().collect(),
        without: list
            .filter(|rule| !rule.is_empty())
            .map(str::to_ascii_lowercase)
            .collect(),
    };
    System {
        rules,
        ..Default::default()
    }
}

/// GNOME has a helper that runs scripts. Without the address of one, it looks
/// for a script in the network.
#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn ask(system: &System, origin: &str) -> Option<String> {
    let script = system.script.as_deref().unwrap_or_default();
    let place = "/org/gtk/GLib/PACRunner";
    let method = "org.gtk.GLib.PACRunner.Lookup";
    let call = ["call", "--session", "--timeout", "20", "--dest"];
    let call = [&call[..], &["org.gtk.GLib.PACRunner", "--object-path"]].concat();
    let target = quoted(&format!("{origin}/"));
    let script = quoted(script);
    let call = [&call[..], &[place, "--method", method, &script, &target]].concat();
    of_helper(&output("gdbus", &call)?)
}

/// An address as a text of `gdbus`.
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
fn quoted(address: &str) -> String {
    let address = address.replace('\\', "%5C").replace('\'', "%27");
    format!("'{address}'")
}

/// The words of the helper, such as `(['http://a.example:80', 'direct://'],)`.
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
fn of_helper(words: &str) -> Option<String> {
    let places = words.split('\'').skip(1).step_by(2);
    let places = places.filter_map(|place| match place {
        "direct://" => Some(super::DIRECT.to_owned()),
        place => named("", place),
    });
    let places: Vec<_> = places.collect();
    Some(places.join("; ")).filter(|places| !places.is_empty())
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
        let System {
            detects,
            script,
            rules,
        } = of_mac(words);
        assert_eq!((detects, script), (false, None));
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
        assert_eq!(none, System::default());
        let scripts = of_mac(
            "<dictionary> {
  ProxyAutoConfigEnable : 1
  ProxyAutoConfigURLString : http://proxy.example/a%20b.pac
  ProxyAutoDiscoveryEnable : 1
}
",
        );
        let script = Some("http://proxy.example/a%20b.pac");
        assert_eq!((scripts.detects, scripts.script.as_deref()), (true, script));
    }

    #[test]
    fn the_helper_of_gnome_says_what_a_script_says() {
        for (words, answer) in [
            (
                "(['http://a.example:8080', 'direct://'],)\n",
                Some("PROXY a.example:8080; DIRECT"),
            ),
            (
                "(['socks5://[::1]:1080', 'https://b.example'],)",
                Some("SOCKS5 [::1]:1080; HTTPS b.example:443"),
            ),
            ("(['direct://'],)", Some("DIRECT")),
            ("(@as [],)", None),
            ("", None),
        ] {
            assert_eq!(of_helper(words).as_deref(), answer, "{words}");
        }
        assert_eq!(quoted("file:///a'b\\c"), "'file:///a%27b%5Cc'");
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
        let System { rules, script, .. } = of_gnome(words);
        assert_eq!(script, None);
        assert_eq!(find(&rules, "http://a.example"), "PROXY proxy.example:8080");
        assert_eq!(find(&rules, "https://a.example"), "PROXY secure.example:80");
        for near in ["http://10.0.3.4", "https://a.corp.example"] {
            assert_eq!(find(&rules, near), "DIRECT", "{near}");
        }
        let none = System::default();
        assert_eq!(of_gnome(&words.replace("manual", "none")), none);
        assert_eq!(of_gnome(""), none);
        let words = words.replace("manual", "auto");
        assert!(of_gnome(&words).detects);
        let words = words.replace(
            "autoconfig-url ''",
            "autoconfig-url 'http://a.example/x.pac'",
        );
        let script = Some("http://a.example/x.pac".to_owned());
        assert_eq!(of_gnome(&words), System { script, ..none });
    }
}
