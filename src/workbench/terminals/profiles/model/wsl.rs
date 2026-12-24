//! The systems of the Windows Subsystem for Linux, each with a shell of its
//! own.

/// Their names. The list in the registry can be read without starting
/// anything, other than the answer of `wsl.exe`.
#[cfg(windows)]
pub(super) fn systems() -> Vec<String> {
    use ::windows::{
        Win32::{Foundation::ERROR_SUCCESS, System::Registry as reg},
        core::{HSTRING, PWSTR, w},
    };
    const PLACE: ::windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Lxss");
    let mut names = vec![];
    let mut key = reg::HKEY::default();
    let user = reg::HKEY_CURRENT_USER;
    if unsafe { reg::RegOpenKeyExW(user, PLACE, None, reg::KEY_READ, &raw mut key) }.is_err() {
        return names;
    }
    for index in 0..256 {
        let (mut id, mut len) = ([0_u16; 256], 256);
        let next = unsafe {
            let id = Some(PWSTR(id.as_mut_ptr()));
            reg::RegEnumKeyExW(key, index, id, &raw mut len, None, None, None, None)
        };
        if next != ERROR_SUCCESS {
            break;
        }
        let id = HSTRING::from_wide(&id[..len as usize]);
        let (mut name, mut size) = ([0_u16; 256], 512);
        let found = unsafe {
            reg::RegGetValueW(
                key,
                &id,
                w!("DistributionName"),
                reg::RRF_RT_REG_SZ,
                None,
                Some(name.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        if found.is_ok() {
            let len = name.iter().position(|unit| *unit == 0);
            names.extend(String::from_utf16(&name[..len.unwrap_or(0)]));
        }
    }
    let _ = unsafe { reg::RegCloseKey(key) };
    names.retain(|name| usable(name));
    names
}

#[cfg(not(windows))]
pub(super) fn systems() -> Vec<String> {
    vec![]
}

/// Docker keeps systems of its own that nobody is meant to work in.
#[cfg(any(windows, test))]
fn usable(name: &str) -> bool {
    !name.is_empty() && !name.starts_with("docker-desktop") && !name.chars().any(char::is_control)
}

pub(super) fn icon(name: &str) -> &'static str {
    if name.contains("Ubuntu") {
        "terminal-ubuntu"
    } else if name.contains("Debian") {
        "terminal-debian"
    } else {
        "terminal-linux"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systems_of_docker_are_not_for_people() {
        assert!(usable("Ubuntu-24.04"));
        assert!(!usable("docker-desktop-data"));
        assert!(!usable(""));
        assert_eq!(icon("Ubuntu-24.04"), "terminal-ubuntu");
        assert_eq!(icon("Debian"), "terminal-debian");
        assert_eq!(icon("Arch"), "terminal-linux");
    }

    // It must work on every computer, with and without such systems.
    #[test]
    fn the_registry_can_be_read() {
        assert!(systems().iter().all(|name| usable(name)));
    }
}
