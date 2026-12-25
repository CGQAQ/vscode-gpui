//! Text with its looks on the clipboard. Other programs get the plain text if
//! they can't show more.
use super::*;
use gpui::AsyncApp;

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

/// A number that changes with everything that anybody copies. Linux gives
/// other programs only one kind of text, so there is none.
pub(super) fn stamp(cx: &App) -> Option<u64> {
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        return Some(cx.try_global::<Fake>().map_or(0, |fake| fake.copies));
    }
    let _ = cx;
    #[cfg(windows)]
    return Some(system::stamp());
    #[cfg(target_os = "macos")]
    return Some(mac::stamp());
    #[cfg(not(any(target_os = "macos", windows)))]
    None
}

/// Add the looks of the text that is there. If somebody copied something else
/// since then, nothing happens.
pub(super) async fn add(page: String, since: u64, cx: &mut AsyncApp) {
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        return cx.update(|cx| {
            let fake = cx.default_global::<Fake>();
            if fake.copies == since {
                fake.page = Some(page);
            }
        });
    }
    // Another program can have the clipboard open, so this may take a moment.
    #[cfg(windows)]
    let _ = cx
        .background_executor()
        .spawn(async move { system::add_page(&frame(&page), since) })
        .await;
    #[cfg(target_os = "macos")]
    cx.update(|_| mac::add_page(&page, since));
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (page, since, cx);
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

/// Give pages of the web more about the text that is there. Linux gives other
/// programs only text.
pub(super) fn add_data(data: &[u8]) {
    #[cfg(windows)]
    let _ = system::add_data(data);
    #[cfg(target_os = "macos")]
    mac::add_data(data);
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = data;
}

/// What pages of the web have put there besides text.
pub(super) fn data() -> Option<Vec<u8>> {
    #[cfg(windows)]
    return system::data();
    #[cfg(target_os = "macos")]
    return mac::data();
    #[cfg(not(any(target_os = "macos", windows)))]
    None
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::NSString;

    /// A program that gets bytes only would guess their encoding.
    fn page_with_encoding(page: &str) -> String {
        format!("<meta charset=\"utf-8\">{page}")
    }

    fn board() -> Retained<AnyObject> {
        // SAFETY: These are the types of the method, and commands run on the
        // main thread.
        unsafe { msg_send![class!(NSPasteboard), generalPasteboard] }
    }

    pub fn stamp() -> u64 {
        // SAFETY: As above.
        let count: isize = unsafe { msg_send![&board(), changeCount] };
        count as u64
    }

    pub fn add_page(page: &str, since: u64) {
        if stamp() == since {
            let page = NSString::from_str(&page_with_encoding(page));
            let kind = NSString::from_str("public.html");
            // SAFETY: As above.
            let _: bool = unsafe { msg_send![&board(), setString: &*page, forType: &*kind] };
        }
    }

    const DATA: &str = "org.chromium.web-custom-data";

    pub fn add_data(data: &[u8]) {
        let kind = NSString::from_str(DATA);
        // SAFETY: As above. The object has its own copy of the bytes.
        unsafe {
            let start = data.as_ptr().cast::<std::ffi::c_void>();
            let data: Retained<AnyObject> =
                msg_send![class!(NSData), dataWithBytes: start, length: data.len()];
            let _: bool = msg_send![&board(), setData: &*data, forType: &*kind];
        }
    }

    pub fn data() -> Option<Vec<u8>> {
        let kind = NSString::from_str(DATA);
        // SAFETY: As above. The bytes live as long as their object.
        unsafe {
            let data: Option<Retained<AnyObject>> = msg_send![&board(), dataForType: &*kind];
            let data = data?;
            let length: usize = msg_send![&data, length];
            let start: *const std::ffi::c_void = msg_send![&data, bytes];
            (!start.is_null())
                .then(|| std::slice::from_raw_parts(start.cast::<u8>(), length).to_vec())
        }
    }

    /// The names that macOS has for the two kinds of text.
    pub fn put(page: &str, text: &str) -> anyhow::Result<()> {
        let page = page_with_encoding(page);
        let kinds = [("public.html", &*page), ("public.utf8-plain-text", text)];
        // SAFETY: These are the types of the methods, and commands run on the
        // main thread.
        let done = unsafe {
            let board = board();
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
            Foundation::{GlobalFree, HANDLE, HGLOBAL},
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

    fn html() -> u32 {
        unsafe { data::RegisterClipboardFormatW(w!("HTML Format")) }
    }

    fn of_pages() -> u32 {
        unsafe { data::RegisterClipboardFormatW(w!("Chromium Web Custom MIME Data Format")) }
    }

    pub fn stamp() -> u64 {
        unsafe { data::GetClipboardSequenceNumber() }.into()
    }

    pub fn add_data(bytes: &[u8]) -> Result<()> {
        let open = Open::new()?;
        add(of_pages(), bytes)?;
        drop(open);
        Ok(())
    }

    pub fn data() -> Option<Vec<u8>> {
        let format = of_pages();
        // SAFETY: the memory belongs to the clipboard, which stays open until
        // the bytes are copied.
        unsafe {
            data::IsClipboardFormatAvailable(format).ok()?;
            let open = Open::new().ok()?;
            let memory = HGLOBAL(data::GetClipboardData(format).ok()?.0);
            let start = memory::GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(start, memory::GlobalSize(memory)).to_vec();
            let _ = memory::GlobalUnlock(memory);
            drop(open);
            Some(bytes)
        }
    }

    pub fn add_page(page: &str, since: u64) -> Result<()> {
        let open = Open::new()?;
        if stamp() == since {
            add(html(), &[page.as_bytes(), &[0]].concat())?;
        }
        drop(open);
        Ok(())
    }

    pub fn put(page: &str, text: &str) -> Result<()> {
        let text: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        let open = Open::new()?;
        unsafe { data::EmptyClipboard() }?;
        add(TEXT, &text)?;
        add(html(), &[page.as_bytes(), &[0]].concat())?;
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
