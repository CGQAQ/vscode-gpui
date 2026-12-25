//! Managed preferences on macOS: what a configuration profile forces for the
//! app.
use super::{Entry, RULES, file::Files};
use objc2::{Encoding, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSNumber, NSString};
use serde_json::Value;

/// The same as in `scripts/Info.plist`.
const APP: &str = "local.code-gpui.editor";
/// The system keeps them there, for the computer and for each user.
const FOLDER: &str = "/Library/Managed Preferences";

// An NSString is a CFString, too.
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFPreferencesAppSynchronize(app: *const NSString) -> u8;
    fn CFPreferencesAppValueIsForced(key: *const NSString, app: *const NSString) -> u8;
    fn CFPreferencesCopyAppValue(key: *const NSString, app: *const NSString) -> *mut AnyObject;
}

pub fn read() -> Vec<Entry> {
    let app = NSString::from_str(APP);
    // SAFETY: The name is a text. What the app knows is read again.
    unsafe { CFPreferencesAppSynchronize(&*app) };
    let forced = RULES.iter().filter_map(|rule| {
        let key = NSString::from_str(&rule.name);
        // SAFETY: The caller owns what a function with "Copy" returns.
        let value = unsafe {
            if CFPreferencesAppValueIsForced(&*key, &*app) == 0 {
                return None;
            }
            Retained::from_raw(CFPreferencesCopyAppValue(&*key, &*app))?
        };
        Some(Entry {
            rule: Some(rule),
            place: format!("Managed preferences of {APP}"),
            value: plain(value),
        })
    });
    forced.collect()
}

fn plain(value: Retained<AnyObject>) -> Result<Value, String> {
    let value = match value.downcast::<NSString>() {
        Ok(text) => return Ok(text.to_string().into()),
        Err(value) => value,
    };
    let number = value
        .downcast::<NSNumber>()
        .map_err(|_| "The value has a type that no policy uses.".to_owned())?;
    Ok(match number.encoding() {
        Encoding::Char | Encoding::Bool => number.as_bool().into(),
        Encoding::Float | Encoding::Double => number.as_f64().into(),
        _ => number.as_i64().into(),
    })
}

pub struct Watch(Files);

impl Watch {
    pub fn new() -> Self {
        let user = std::env::var("USER").unwrap_or_default();
        let paths = [
            format!("{FOLDER}/{APP}.plist"),
            format!("{FOLDER}/{user}/{APP}.plist"),
        ];
        Self(Files::new(paths.map(Into::into).into()))
    }

    pub fn changed(&mut self) -> bool {
        self.0.changed()
    }
}
