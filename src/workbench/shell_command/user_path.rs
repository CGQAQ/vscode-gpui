//! The PATH of the user's account. The one of the computer stays as it is.
use ::windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ,
            REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW,
            RegQueryValueExW, RegSetValueExW,
        },
        UI::WindowsAndMessaging::{
            HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
        },
    },
    core::{HSTRING, w},
};
use anyhow::{Result, ensure};

/// Below the settings of the account.
pub(super) const KEY: &str = "Environment";
/// The most that Windows gives to a program.
const MOST: usize = 32_000;

/// Replaces `%NAME%` by the variable. Unknown ones stay.
fn expand(text: &str, get: impl Fn(&str) -> Option<String>) -> String {
    let mut found = String::new();
    let mut parts = text.split('%');
    found.push_str(parts.next().unwrap_or_default());
    let mut parts = parts.peekable();
    while let Some(name) = parts.next() {
        match get(name).filter(|_| parts.peek().is_some()) {
            Some(value) => {
                found.push_str(&value);
                found.push_str(parts.next().unwrap_or_default());
            }
            None => {
                found.push('%');
                found.push_str(name);
            }
        }
    }
    found
}

fn same(entry: &str, folder: &str) -> bool {
    let entry = expand(entry.trim().trim_matches('"'), |name| {
        std::env::var(name).ok()
    });
    let plain = |path: &str| path.trim_end_matches(['\\', '/']).to_lowercase();
    plain(&entry) == plain(folder)
}

/// PATH with one more folder, unless it is there.
pub(super) fn added(path: &str, folder: &str) -> Option<String> {
    if path.split(';').any(|entry| same(entry, folder)) {
        return None;
    }
    let gap = if path.is_empty() || path.ends_with(';') {
        ""
    } else {
        ";"
    };
    Some(format!("{path}{gap}{folder}"))
}

pub(super) fn removed(path: &str, folder: &str) -> Option<String> {
    let left: Vec<_> = path.split(';').filter(|e| !same(e, folder)).collect();
    let left = left.join(";");
    (left != path).then_some(left)
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: nothing else uses the key.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    fn open(name: &str) -> Result<Self> {
        let mut key = HKEY::default();
        // SAFETY: the texts and the key outlive the call.
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(name),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
        }
        .ok()?;
        Ok(Self(key))
    }

    fn read(&self) -> Result<(REG_VALUE_TYPE, String)> {
        let mut kind = REG_VALUE_TYPE::default();
        let mut units = vec![0_u16; MOST + 1];
        let mut size = units.len() as u32 * 2;
        // SAFETY: the buffer has the size that the call gets.
        let result = unsafe {
            RegQueryValueExW(
                self.0,
                w!("Path"),
                None,
                Some(&mut kind),
                Some(units.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok((REG_EXPAND_SZ, String::new()));
        }
        result.ok()?;
        ensure!(
            matches!(kind, REG_SZ | REG_EXPAND_SZ),
            "The PATH of your account is not a text. Nothing was changed."
        );
        units.truncate(size as usize / 2);
        while units.last() == Some(&0) {
            units.pop();
        }
        // Whatever this text cannot hold would get lost on the way back.
        let text = String::from_utf16(&units)?;
        ensure!(
            !text.contains('\0'),
            "The PATH of your account has a hidden end. Nothing was changed."
        );
        Ok((kind, text))
    }

    fn write(&self, kind: REG_VALUE_TYPE, text: &str) -> Result<()> {
        ensure!(
            text.encode_utf16().count() < MOST,
            "The PATH of your account is too long for another folder."
        );
        let units = text.encode_utf16().chain([0]);
        let bytes: Vec<_> = units.flat_map(u16::to_le_bytes).collect();
        // SAFETY: the bytes outlive the call.
        unsafe { RegSetValueExW(self.0, w!("Path"), None, kind, Some(&bytes)) }.ok()?;
        Ok(())
    }
}

/// Whether `edit` had something to change. Its result keeps the variables
/// that the text has.
pub(super) fn change(name: &str, edit: impl FnOnce(&str) -> Option<String>) -> Result<bool> {
    let key = Key::open(name)?;
    let (kind, text) = key.read()?;
    let Some(text) = edit(&text) else {
        return Ok(false);
    };
    key.write(kind, &text)?;
    if name == KEY {
        announce();
    }
    Ok(true)
}

/// Programs that start from now on get the new PATH.
fn announce() {
    // SAFETY: the text is a constant.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Environment").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::System::Registry::RegDeleteKeyW;

    const FOLDER: &str = r"C:\Users\me\.code-gpui\bin";

    #[test]
    fn variables_become_folders() {
        let get = |name: &str| (name == "HOME").then(|| r"C:\me".to_owned());
        assert_eq!(expand(r"%HOME%\bin", get), r"C:\me\bin");
        assert_eq!(expand(r"%OTHER%\%HOME%", get), r"%OTHER%\C:\me");
        assert_eq!(expand("100%", get), "100%");
        assert_eq!(expand("%HOME", get), "%HOME");
    }

    #[test]
    fn other_folders_stay_as_they_are() {
        let old = r"%APPDATA%\npm;;C:\Tools\";
        let new = added(old, FOLDER).unwrap();
        assert_eq!(new, format!("{old};{FOLDER}"));
        assert!(added(&new, FOLDER).is_none());
        assert_eq!(removed(&new, FOLDER).as_deref(), Some(old));
        assert!(removed(old, FOLDER).is_none());
        assert_eq!(added("", FOLDER).as_deref(), Some(FOLDER));
        assert_eq!(added("a;", FOLDER).unwrap(), format!("a;{FOLDER}"));
        let typed = format!("a;\"{}\\\";b", FOLDER.to_uppercase());
        assert!(added(&typed, FOLDER).is_none());
        assert_eq!(removed(&typed, FOLDER).as_deref(), Some("a;b"));
    }

    #[test]
    fn a_value_keeps_its_kind() -> Result<()> {
        // Not the real one, and gone at the end.
        let name = format!(r"Software\Code GPUI test {}", std::process::id());
        struct Gone(String);
        impl Drop for Gone {
            fn drop(&mut self) {
                // SAFETY: the text outlives the call.
                let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
            }
        }
        let _gone = Gone(name.clone());
        assert!(change(&name, |path| added(path, FOLDER))?);
        assert!(!change(&name, |path| added(path, FOLDER))?);
        let key = Key::open(&name)?;
        assert_eq!(key.read()?, (REG_EXPAND_SZ, FOLDER.to_owned()));
        key.write(REG_SZ, "ü;%A%")?;
        assert!(change(&name, |path| added(path, FOLDER))?);
        assert_eq!(key.read()?, (REG_SZ, format!("ü;%A%;{FOLDER}")));
        assert!(change(&name, |path| removed(path, FOLDER))?);
        assert_eq!(key.read()?, (REG_SZ, "ü;%A%".to_owned()));
        assert!(key.write(REG_SZ, &"x".repeat(MOST)).is_err());
        Ok(())
    }
}
