//! Text with its looks on the clipboard. Other programs get the plain text if
//! they can't show more.
use super::*;

/// What Windows wants around a page: where it begins and ends, in bytes.
#[cfg(any(windows, test))]
fn frame(page: &str) -> String {
    const HEAD: usize = 105;
    let before = "<html><body><!--StartFragment-->";
    let after = "<!--EndFragment--></body></html>";
    let start = HEAD + before.len();
    let end = start + page.len();
    let head = format!(
        "Version:0.9\r\nStartHTML:{HEAD:010}\r\nEndHTML:{:010}\r\nStartFragment:{start:010}\r\nEndFragment:{end:010}\r\n",
        end + after.len()
    );
    debug_assert_eq!(head.len(), HEAD);
    [&head, before, page, after].concat()
}

/// On Linux, the source of the page is all there can be.
pub(crate) fn put_html(page: &str, text: &str, cx: &mut App) -> anyhow::Result<()> {
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        put(ClipboardItem::new_string(page.to_owned()), cx);
        return Ok(());
    }
    #[cfg(windows)]
    {
        let _ = cx;
        system::put(
            &frame(page),
            &text.replace("\r\n", "\n").replace('\n', "\r\n"),
        )
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        mac::put(page, text)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = text;
        put(ClipboardItem::new_string(page.to_owned()), cx);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::NSString;

    /// The names that macOS has for the two kinds of text.
    pub fn put(page: &str, text: &str) -> anyhow::Result<()> {
        // A program that gets bytes only would guess their encoding.
        let page = format!("<meta charset=\"utf-8\">{page}");
        let kinds = [("public.html", &*page), ("public.utf8-plain-text", text)];
        // SAFETY: These are the types of the methods, and commands run on the
        // main thread.
        let done = unsafe {
            let board: Retained<AnyObject> = msg_send![class!(NSPasteboard), generalPasteboard];
            let _: isize = msg_send![&board, clearContents];
            kinds.iter().all(|(kind, text)| {
                let (kind, text) = (NSString::from_str(kind), NSString::from_str(text));
                msg_send![&board, setString: &*text, forType: &*kind]
            })
        };
        anyhow::ensure!(done, "macOS did not take the text.");
        Ok(())
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use ::windows::{
        Win32::{
            Foundation::{GlobalFree, HANDLE},
            System::{DataExchange as data, Memory as memory},
        },
        core::w,
    };
    use anyhow::Result;

    /// The number of plain text.
    const TEXT: u32 = 13;

    struct Open;

    impl Open {
        /// Another program can have it open for a moment.
        fn new() -> Result<Self> {
            for _ in 0..10 {
                if unsafe { data::OpenClipboard(None) }.is_ok() {
                    return Ok(Self);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            anyhow::bail!("Another program uses the clipboard.")
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            let _ = unsafe { data::CloseClipboard() };
        }
    }

    fn add(format: u32, bytes: &[u8]) -> Result<()> {
        // SAFETY: the memory is as large as what is copied to it. The system
        // owns it as soon as it took it.
        unsafe {
            let memory = memory::GlobalAlloc(memory::GMEM_MOVEABLE, bytes.len())?;
            let place = memory::GlobalLock(memory).cast::<u8>();
            if place.is_null() {
                let _ = GlobalFree(Some(memory));
                anyhow::bail!("No memory for the clipboard.");
            }
            place.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = memory::GlobalUnlock(memory);
            if let Err(error) = data::SetClipboardData(format, Some(HANDLE(memory.0))) {
                let _ = GlobalFree(Some(memory));
                return Err(error.into());
            }
        }
        Ok(())
    }

    pub fn put(page: &str, text: &str) -> Result<()> {
        let html = unsafe { data::RegisterClipboardFormatW(w!("HTML Format")) };
        let text: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        let open = Open::new()?;
        unsafe { data::EmptyClipboard() }?;
        add(TEXT, &text)?;
        add(html, &[page.as_bytes(), &[0]].concat())?;
        drop(open);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_point_to_the_page() {
        let page = "<pre>\u{20ac}</pre>";
        let whole = frame(page);
        let number = |name: &str| {
            let rest = &whole[whole.find(name).unwrap() + name.len() + 1..];
            rest[..10].parse::<usize>().unwrap()
        };
        assert_eq!(&whole[number("StartFragment")..number("EndFragment")], page);
        assert!(whole[number("StartHTML")..].starts_with("<html><body>"));
        assert_eq!(number("EndHTML"), whole.len());
    }
}
