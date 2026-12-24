//! `-` opens in an editor what comes in on standard input. It goes through a
//! file, so that the editor can show the text while more of it comes.
use crate::workspace;
use anyhow::{Context as _, Result};
use std::{
    env,
    fs::File,
    io::{self, IsTerminal, Read, Write},
    path::PathBuf,
    thread::{self, JoinHandle},
};

/// Tells the window of `--wait` which file its client fills.
const FILE: &str = "CODE_GPUI_STDIN_FILE";

/// The text on its way into the file.
pub(crate) struct Input {
    pub path: PathBuf,
    copy: Option<JoinHandle<()>>,
}

/// Begin to read. Nothing if somebody would have to type the text.
pub(super) fn read() -> Result<Option<Input>> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Ok(None);
    }
    // Only the user can read this file.
    let file = tempfile::Builder::new()
        .prefix("code-stdin-")
        .rand_bytes(6)
        .tempfile()
        .context("Failed to create file to read via stdin")?;
    let (file, path) = file.keep()?;
    let path = workspace::canonicalize(&path)?;
    println!("Reading from stdin via: {}", path.display());
    let copy = thread::spawn(move || copy(stdin.lock(), file));
    Ok(Some(Input {
        path,
        copy: Some(copy),
    }))
}

impl Input {
    /// Wait until there is no more.
    pub fn finish(&mut self) {
        if let Some(copy) = self.copy.take() {
            let _ = copy.join();
        }
    }
}

/// For the window that the client of `--wait` starts.
pub(super) fn announce(path: Option<&PathBuf>, command: &mut std::process::Command) {
    match path {
        Some(path) => command.env(FILE, path),
        None => command.env_remove(FILE),
    };
}

/// What the client has announced.
pub(super) fn announced() -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os(FILE)?);
    // SAFETY: Only `main` calls this, before it starts any thread. Programs
    // that this process starts don't need the variable.
    unsafe { env::remove_var(FILE) };
    path.is_file().then_some(path)
}

fn copy(mut from: impl Read, mut to: File) {
    let mut buffer = [0; 16 * 1024];
    let mut start = 0;
    loop {
        let count = match from.read(&mut buffer[start..]) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => 0,
        };
        let end = start + count;
        let (text, rest) = decode(&buffer[..end], count == 0);
        if to.write_all(&text).and_then(|()| to.flush()).is_err() || count == 0 {
            return;
        }
        buffer.copy_within(end - rest..end, 0);
        start = rest;
    }
}

/// The text in UTF-8, and how many bytes at the end are the start of a
/// character. Programs for the Windows console often write in its code page.
fn decode(bytes: &[u8], last: bool) -> (std::borrow::Cow<'_, [u8]>, usize) {
    match std::str::from_utf8(bytes) {
        Ok(_) => (bytes.into(), 0),
        Err(error) if error.error_len().is_none() && !last => {
            let whole = error.valid_up_to();
            (bytes[..whole].into(), bytes.len() - whole)
        }
        #[cfg(windows)]
        Err(_) => page::decode(bytes, last),
        // An editor can open it with another encoding.
        #[cfg(not(windows))]
        Err(_) => (bytes.into(), 0),
    }
}

#[cfg(windows)]
mod page {
    use std::borrow::Cow;
    use windows::Win32::{
        Globalization::{IsDBCSLeadByteEx, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar},
        System::Console::GetConsoleOutputCP,
    };

    const UTF_8: u32 = 65001;

    pub fn decode(bytes: &[u8], last: bool) -> (Cow<'_, [u8]>, usize) {
        // SAFETY: It takes nothing and returns a number, which is 0 without a
        // console.
        match unsafe { GetConsoleOutputCP() } {
            0 | UTF_8 => (bytes.into(), 0),
            page => decode_page(page, bytes, last),
        }
    }

    pub(super) fn decode_page(page: u32, bytes: &[u8], last: bool) -> (Cow<'_, [u8]>, usize) {
        let mut rest = 0;
        let mut at = 0;
        while at < bytes.len() {
            // SAFETY: It only looks at the two numbers.
            let double = unsafe { IsDBCSLeadByteEx(page, bytes[at]) }.is_ok();
            at += if double { 2 } else { 1 };
        }
        if at > bytes.len() && !last {
            rest = 1;
        }
        let whole = &bytes[..bytes.len() - rest];
        // A character of a code page never takes more places than it has bytes.
        let mut wide = vec![0; whole.len()];
        // SAFETY: Both buffers are slices with their own lengths.
        let count = unsafe {
            MultiByteToWideChar(
                page,
                MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
                whole,
                Some(&mut wide),
            )
        };
        if count <= 0 {
            return (whole.into(), rest);
        }
        let text = String::from_utf16_lossy(&wide[..count as usize]);
        (text.into_bytes().into(), rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives a few bytes at a time.
    struct Slow<'a>(&'a [u8], usize);

    impl Read for Slow<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let count = self.1.min(self.0.len()).min(buffer.len());
            buffer[..count].copy_from_slice(&self.0[..count]);
            self.0 = &self.0[count..];
            Ok(count)
        }
    }

    #[test]
    fn characters_stay_whole_between_two_reads() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("text");
        let text = "aλ😀\r\nend ✓";
        for step in 1..6 {
            copy(Slow(text.as_bytes(), step), File::create(&path)?);
            assert_eq!(std::fs::read_to_string(&path)?, text);
        }
        // A program that stops in the middle loses nothing before it.
        copy(Slow(&"ok ✓".as_bytes()[..4], 2), File::create(&path)?);
        assert!(std::fs::read(&path)?.starts_with(b"ok "));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn a_code_page_becomes_text() {
        let decode = |page, bytes: &[u8]| {
            let (text, rest) = page::decode_page(page, bytes, false);
            (String::from_utf8(text.into_owned()).unwrap(), rest)
        };
        assert_eq!(decode(437, b"Gr\x81\xe1e"), ("Grüße".into(), 0));
        // The second byte of the last one is not there yet.
        assert_eq!(decode(932, b"\x82\xa0\x82"), ("あ".into(), 1));
    }
}
