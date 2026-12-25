//! Group policies on Windows. Those for the computer come before those for the
//! user.
use super::Entry;
use serde_json::Value;
#[cfg(not(test))]
use windows::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    System::{
        GroupPolicy::RegisterGPNotification,
        Threading::{CreateEventW, WaitForSingleObject},
    },
};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA},
        System::Registry as reg,
    },
    core::HSTRING,
};

const KEY: &str = r"Software\Policies\CodeGPUI";
const ROOTS: [(reg::HKEY, &str); 2] = [
    (reg::HKEY_LOCAL_MACHINE, "HKEY_LOCAL_MACHINE"),
    (reg::HKEY_CURRENT_USER, "HKEY_CURRENT_USER"),
];

pub fn read() -> Vec<Entry> {
    let places = ROOTS.iter();
    places
        .flat_map(|(root, title)| {
            super::RULES.iter().filter_map(move |rule| {
                Some(Entry {
                    rule: Some(rule),
                    place: format!(r"{title}\{KEY}"),
                    value: value(*root, KEY, &rule.name)?,
                })
            })
        })
        .collect()
}

/// A text, several lines or a number.
fn value(root: reg::HKEY, key: &str, name: &str) -> Option<Result<Value, String>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut kind = reg::REG_VALUE_TYPE::default();
    let mut data = vec![0_u8; 256];
    let size = loop {
        let mut size = data.len() as u32;
        // SAFETY: The size is the one of the buffer.
        let read = unsafe {
            reg::RegGetValueW(
                root,
                &key,
                &name,
                reg::RRF_RT_ANY | reg::RRF_NOEXPAND,
                Some(&raw mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        match read {
            // It can grow between two calls.
            ERROR_MORE_DATA => data.resize(size as usize + 64, 0),
            ERROR_FILE_NOT_FOUND => return None,
            _ => {
                if let Err(error) = read.ok() {
                    return Some(Err(error.message()));
                }
                break size as usize;
            }
        }
    };
    let data = &data[..size];
    let text = || {
        let (units, _) = data.as_chunks();
        let units: Vec<_> = units.iter().map(|two| u16::from_le_bytes(*two)).collect();
        String::from_utf16_lossy(&units)
    };
    Some(Ok(match kind {
        reg::REG_SZ => text().split('\0').next().unwrap_or_default().into(),
        reg::REG_MULTI_SZ => {
            let text = text();
            let lines: Vec<_> = text.split('\0').filter(|line| !line.is_empty()).collect();
            lines.join("\n").into()
        }
        reg::REG_DWORD if size == 4 => {
            u32::from_le_bytes(data.try_into().unwrap_or_default()).into()
        }
        reg::REG_QWORD if size == 8 => {
            u64::from_le_bytes(data.try_into().unwrap_or_default()).into()
        }
        _ => return Some(Err("The value has a type that no policy uses.".into())),
    }))
}

/// Windows tells when it has applied the policies again.
#[cfg(not(test))]
pub struct Watch(Vec<HANDLE>);

// SAFETY: Any thread can use an event.
#[cfg(not(test))]
unsafe impl Send for Watch {}

#[cfg(not(test))]
impl Watch {
    pub fn new() -> Self {
        let event = |computer| {
            // SAFETY: The event is there until the app ends.
            unsafe {
                let event = CreateEventW(None, false, false, None).ok()?;
                RegisterGPNotification(event, computer).ok()?;
                Some(event)
            }
        };
        Self([true, false].into_iter().filter_map(event).collect())
    }

    pub fn changed(&mut self) -> bool {
        let events = self.0.iter();
        // A look at the event resets it, so all of them have their turn.
        let told =
            events.filter(|event| unsafe { WaitForSingleObject(**event, 0) } == WAIT_OBJECT_0);
        told.count() > 0
    }
}

/// Only values that Windows always has. Nothing is written.
#[test]
fn values_of_all_types_come_from_the_registry() {
    let local = reg::HKEY_LOCAL_MACHINE;
    let system = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let get = |key, name| value(local, key, name);
    let text = get(system, "CurrentBuild").unwrap().unwrap();
    assert!(text.as_str().unwrap().parse::<u32>().is_ok(), "{text}");
    assert!(get(system, "InstallDate").unwrap().unwrap().is_u64());
    let manager = r"SYSTEM\CurrentControlSet\Control\Session Manager";
    let lines = get(manager, "BootExecute").unwrap().unwrap();
    assert!(lines.is_string(), "{lines}");
    let bytes = get(system, "DigitalProductId").unwrap();
    assert!(bytes.unwrap_err().contains("type"));
    assert!(get(system, "code-gpui").is_none());
    assert!(get(r"SOFTWARE\code-gpui\nothing", "UpdateMode").is_none());
    assert!(read().iter().all(|entry| entry.place.ends_with(KEY)));
}
