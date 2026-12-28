//! Windows keeps the proxies of a user, and can look for scripts in the
//! network and run them.
use super::{DIRECT, FRESH, Rules, System, named, split};
use ::windows::{
    Win32::{
        Foundation::{GlobalFree, HGLOBAL},
        Networking::WinHttp::{
            ERROR_WINHTTP_LOGIN_FAILURE, WINHTTP_ACCESS_TYPE_NAMED_PROXY,
            WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_AUTO_DETECT_TYPE_DHCP,
            WINHTTP_AUTO_DETECT_TYPE_DNS_A, WINHTTP_AUTOPROXY_AUTO_DETECT,
            WINHTTP_AUTOPROXY_CONFIG_URL, WINHTTP_AUTOPROXY_OPTIONS,
            WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO, WinHttpCloseHandle,
            WinHttpGetIEProxyConfigForCurrentUser, WinHttpGetProxyForUrl, WinHttpOpen,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};
use std::{ffi::c_void, sync::Mutex, time::Instant};

/// Read a text that Windows made for us, and give it back.
fn taken(text: PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: Windows made this text, which ends with a zero, and nobody else
    // has it.
    let read = unsafe {
        let read = text.to_string().ok();
        let _ = GlobalFree(Some(HGLOBAL(text.0.cast())));
        read
    };
    read.map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// What the user chose in the settings of Windows.
pub(super) fn system() -> System {
    let mut found = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: the call fills in the structure.
    if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut found) }.is_err() {
        return System::default();
    }
    let proxies = taken(found.lpszProxy).unwrap_or_default();
    let without = taken(found.lpszProxyBypass).unwrap_or_default();
    System {
        detects: found.fAutoDetect.as_bool(),
        script: taken(found.lpszAutoConfigUrl),
        rules: Rules::of_windows(&proxies, &without),
    }
}

/// A connection to the part of Windows that runs scripts.
struct Session(*mut c_void);

impl Session {
    fn open() -> Option<Self> {
        // SAFETY: the name is a text, and there is no proxy to name.
        let session = unsafe {
            WinHttpOpen(
                &HSTRING::from("Code GPUI"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        };
        (!session.is_null()).then_some(Self(session))
    }

    fn ask(&self, url: &HSTRING, options: &mut WINHTTP_AUTOPROXY_OPTIONS) -> Option<String> {
        let mut info = WINHTTP_PROXY_INFO::default();
        // SAFETY: the session is open, and all texts live until the call ends.
        let mut ask = || unsafe { WinHttpGetProxyForUrl(self.0, url, options, &mut info) };
        let mut answer = ask();
        // A script can be behind the account of the user.
        let is_closed = |error: &::windows::core::Error| {
            error.code() == ::windows::core::HRESULT::from_win32(ERROR_WINHTTP_LOGIN_FAILURE)
        };
        if answer.as_ref().is_err_and(is_closed) {
            answer = {
                options.fAutoLogonIfChallenged = true.into();
                // SAFETY: as above.
                unsafe { WinHttpGetProxyForUrl(self.0, url, options, &mut info) }
            };
        }
        answer.ok()?;
        let proxies = taken(info.lpszProxy).unwrap_or_default();
        let _ = taken(info.lpszProxyBypass);
        if info.dwAccessType != WINHTTP_ACCESS_TYPE_NAMED_PROXY {
            return Some(DIRECT.into());
        }
        let proxies = split(&proxies).filter_map(|entry| {
            let (kind, place) = entry.split_once('=').unwrap_or(("", entry));
            named(kind, place)
        });
        let proxies: Vec<_> = proxies.collect();
        Some(proxies.join("; ")).filter(|answer| !answer.is_empty())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session is open, and this is its end.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// What a script of the network or the one of the user says.
pub(super) fn ask(system: &System, origin: &str) -> Option<String> {
    let session = Session::open()?;
    let url = HSTRING::from(format!("{origin}/"));
    // A search in the network can take seconds. Once is enough for all.
    static NOBODY: Mutex<Option<Instant>> = Mutex::new(None);
    let mut nobody = NOBODY.lock().unwrap_or_else(|error| error.into_inner());
    if system.detects && nobody.is_none_or(|at| at.elapsed() > FRESH) {
        let mut options = WINHTTP_AUTOPROXY_OPTIONS {
            dwFlags: WINHTTP_AUTOPROXY_AUTO_DETECT,
            dwAutoDetectFlags: WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A,
            ..Default::default()
        };
        if let Some(answer) = session.ask(&url, &mut options) {
            return Some(answer);
        }
        *nobody = Some(Instant::now());
    }
    drop(nobody);
    let script = HSTRING::from(system.script.as_deref()?);
    let mut options = WINHTTP_AUTOPROXY_OPTIONS {
        dwFlags: WINHTTP_AUTOPROXY_CONFIG_URL,
        lpszAutoConfigUrl: PCWSTR(script.as_ptr()),
        ..Default::default()
    };
    session.ask(&url, &mut options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxies::tests::answering;

    #[test]
    fn windows_runs_a_script() {
        const SCRIPT: &str = "function FindProxyForURL(url, host) {
            if (dnsDomainIs(host, '.free.invalid')) return 'DIRECT';
            if (shExpMatch(url, 'http:*')) return 'PROXY plain.invalid:8080; PROXY second.invalid:81';
            return 'PROXY secure.invalid:3128; DIRECT';
        }";
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig";
        let length = SCRIPT.len();
        let (port, _lines) = answering(format!(
            "{head}\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{SCRIPT}"
        ));
        let system = System {
            script: Some(format!("http://127.0.0.1:{port}/proxy.pac")),
            ..Default::default()
        };
        let ask = |origin: &str| ask(&system, origin).unwrap();
        assert_eq!(ask("https://a.free.invalid"), DIRECT);
        assert_eq!(
            ask("http://page.invalid"),
            "PROXY plain.invalid:8080; PROXY second.invalid:81"
        );
        let answer = ask("https://page.invalid:8443");
        assert!(answer.starts_with("PROXY secure.invalid:3128"), "{answer}");
    }

    #[test]
    fn nobody_answers_for_a_script_that_is_gone() {
        let system = System {
            script: Some("http://127.0.0.1:9/proxy.pac".into()),
            ..Default::default()
        };
        assert_eq!(ask(&system, "https://page.invalid"), None);
    }

    #[test]
    fn the_settings_of_windows_can_be_read() {
        // Their values are nobody's business.
        let _ = super::system();
    }
}
