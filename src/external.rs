//! Web pages that open outside of this app, in the default browser or in the
//! one that a setting names.
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};

pub const SETTING: &str = "workbench.externalBrowser";

static BROWSER: Mutex<String> = Mutex::new(String::new());

/// One of three names, or the whole path of a program. Nothing is the default
/// browser.
pub fn set_browser(name: &str) {
    if let Ok(mut browser) = BROWSER.lock() {
        name.trim().clone_into(&mut browser);
    }
}

pub fn open(url: &str, cx: &gpui::App) {
    let browser = BROWSER.lock().map(|name| name.clone()).unwrap_or_default();
    let started = is_page(url)
        && command(&browser).is_some_and(|mut command| match command.arg(url).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                true
            }
            Err(_) => false,
        });
    if !started {
        cx.open_url(url);
    }
}

fn is_page(url: &str) -> bool {
    let scheme = url.split_once("://").map(|(scheme, _)| scheme);
    scheme.is_some_and(|name| {
        ["http", "https"]
            .iter()
            .any(|s| name.eq_ignore_ascii_case(s))
    })
}

/// What runs the browser, up to the address.
fn command(browser: &str) -> Option<Command> {
    if browser.is_empty() {
        return None;
    }
    let path = Path::new(browser);
    let known = match path.is_absolute() {
        true => path.exists().then(|| path.to_owned())?,
        false => installed(&browser.to_lowercase())?,
    };
    Some(starter(known))
}

#[cfg(target_os = "macos")]
fn starter(app: PathBuf) -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.arg("-a").arg(app);
    command
}

#[cfg(not(target_os = "macos"))]
fn starter(program: PathBuf) -> Command {
    Command::new(program)
}

#[cfg(target_os = "macos")]
fn installed(name: &str) -> Option<PathBuf> {
    let app = match name {
        "edge" => "Microsoft Edge",
        "chrome" => "Google Chrome",
        "firefox" => "Firefox",
        _ => return None,
    };
    Some(app.into())
}

#[cfg(windows)]
fn installed(name: &str) -> Option<PathBuf> {
    let program = match name {
        "edge" => "msedge.exe",
        "chrome" => "chrome.exe",
        "firefox" => "firefox.exe",
        _ => return None,
    };
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{program}");
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|root| registered(root, &key))
        .find(|path| path.is_absolute() && path.is_file())
}

/// The default value of a key.
#[cfg(windows)]
fn registered(root: windows::Win32::System::Registry::HKEY, key: &str) -> Option<PathBuf> {
    use windows::{Win32::System::Registry as registry, core::HSTRING};
    let mut text = [0_u16; 1024];
    let mut size = size_of_val(&text) as u32;
    let read = unsafe {
        registry::RegGetValueW(
            root,
            &HSTRING::from(key),
            None,
            registry::RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    read.ok().ok()?;
    let length = text.iter().position(|unit| *unit == 0)?;
    let path = String::from_utf16(&text[..length]).ok()?;
    Some(PathBuf::from(path.trim_matches('"')))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn installed(name: &str) -> Option<PathBuf> {
    let programs: &[&str] = match name {
        "edge" => &["microsoft-edge", "microsoft-edge-stable"],
        "chrome" => &["google-chrome", "google-chrome-stable", "chromium"],
        "firefox" => &["firefox"],
        _ => return None,
    };
    let folders: Vec<_> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    let mut files =
        (programs.iter()).flat_map(|name| folders.iter().map(move |dir| dir.join(name)));
    files.find(|file| file.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pages_of_the_web_go_to_a_browser_that_exists() {
        for url in ["https://example.com/?a=1&b=2", "HTTP://localhost:80"] {
            assert!(is_page(url));
        }
        for url in [
            "mailto:a@example.com",
            "file:///c:/a.exe",
            "--flag",
            "vscode://x",
        ] {
            assert!(!is_page(url));
        }
        for browser in ["", "calculator", "firefox --private", "browsers/firefox"] {
            assert!(command(browser).is_none(), "{browser}");
        }
        let program = std::env::current_exe().unwrap();
        assert!(command(program.to_str().unwrap()).is_some());
        assert!(command(program.with_extension("none").to_str().unwrap()).is_none());
    }
}
