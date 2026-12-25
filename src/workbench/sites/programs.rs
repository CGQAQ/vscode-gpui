//! Addresses of extensions that start another program. The question says which
//! one, or what kind of address it is.
use url::Url;

pub(super) const ANSWERS: [&str; 3] = ["Open", "Copy", "Cancel"];

/// The question, and the address as the system gets it.
pub(super) fn question(url: &Url) -> [String; 2] {
    if url.scheme() == "file" {
        let path = url.to_file_path().ok();
        let path = path.map(|path| path.display().to_string());
        let question = "Do you want the system to open this file, folder or program?";
        return [
            question.to_owned(),
            path.unwrap_or_else(|| url.as_str().to_owned()),
        ];
    }
    [asks(url.scheme(), program(url.scheme())), shown(url)]
}

fn asks(scheme: &str, program: Option<String>) -> String {
    match program {
        Some(name) => format!("An extension wants to open “{name}”. Do you allow this?"),
        None => {
            format!(
                "An extension wants to open a “{scheme}” link in another program. Do you allow this?"
            )
        }
    }
}

/// A long address without its middle.
fn shown(url: &Url) -> String {
    const MOST: usize = 600;
    let text = url.as_str();
    // All other letters are escaped here.
    if text.len() <= MOST || !text.is_ascii() {
        return text.chars().take(MOST).collect();
    }
    let (start, end) = (&text[..MOST * 2 / 3], &text[text.len() - MOST / 3..]);
    format!("{start}…{end}")
}

/// What the system starts for such an address.
#[cfg(windows)]
fn program(scheme: &str) -> Option<String> {
    use windows::{
        Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW},
        core::{HSTRING, PCWSTR, PWSTR},
    };
    let mut name = [0u16; 260];
    let mut length = name.len() as u32;
    let found = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_FRIENDLYAPPNAME,
            &HSTRING::from(scheme),
            PCWSTR::null(),
            Some(PWSTR(name.as_mut_ptr())),
            &mut length,
        )
    };
    found.ok().ok()?;
    let end = name.iter().position(|&letter| letter == 0)?;
    let name = String::from_utf16_lossy(&name[..end]);
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(not(windows))]
fn program(_: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_says_what_starts() {
        let url = |text| Url::parse(text).unwrap();
        let [title, address] = question(&url("meeting-nobody-has://join/a b?\u{202e}x=1"));
        assert!(title.contains("“meeting-nobody-has” link"), "{title}");
        assert_eq!(address, "meeting-nobody-has://join/a%20b?%E2%80%AEx=1");
        assert!(asks("mail", Some("Letters".into())).contains("“Letters”"));
        let file = if cfg!(windows) {
            ("file:///C:/My%20work/run.exe", r"C:\My work\run.exe")
        } else {
            ("file:///My%20work/run", "/My work/run")
        };
        let [title, path] = question(&url(file.0));
        assert!(title.contains("program") && path == file.1, "{path}");
        let long = url(&format!("app:{}end", "a".repeat(5000)));
        let text = shown(&long);
        assert!(text.starts_with("app:aaa") && text.ends_with("aend") && text.len() < 700);
    }

    #[cfg(windows)]
    #[test]
    fn the_system_knows_its_programs() {
        assert_eq!(program("meeting-nobody-has"), None);
    }
}
