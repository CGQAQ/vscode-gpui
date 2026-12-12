//! Preserve the byte order and BOM separately from the editor's UTF-8 buffer.
//! Strict decoding makes re-encoding the original a lossless conflict check.
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Encoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    pub fn label(self, bom: bool) -> &'static str {
        match self {
            Self::Utf8 if bom => "UTF-8 with BOM",
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        }
    }

    pub fn id(self, bom: bool) -> &'static str {
        match self {
            Self::Utf8 if bom => "utf8bom",
            Self::Utf8 => "utf8",
            Self::Utf16Le => "utf16le",
            Self::Utf16Be => "utf16be",
        }
    }

    pub fn encode(self, raw: &str) -> Cow<'_, [u8]> {
        let order = match self {
            Self::Utf8 => return Cow::Borrowed(raw.as_bytes()),
            Self::Utf16Le => u16::to_le_bytes,
            Self::Utf16Be => u16::to_be_bytes,
        };
        Cow::Owned(raw.encode_utf16().flat_map(order).collect())
    }
}

/// The returned string retains any BOM and original line endings.
pub fn decode(bytes: Vec<u8>) -> Result<(String, Encoding)> {
    let encoding = match bytes.as_slice() {
        [0xff, 0xfe, ..] => Encoding::Utf16Le,
        [0xfe, 0xff, ..] => Encoding::Utf16Be,
        _ => Encoding::Utf8,
    };
    let raw = if encoding == Encoding::Utf8 {
        String::from_utf8(bytes).context("Expected UTF-8 or UTF-16 with a byte order mark")?
    } else {
        let (pairs, rest) = bytes.as_chunks::<2>();
        ensure!(rest.is_empty(), "Truncated UTF-16 text");
        let units = pairs.iter().map(|&pair| {
            if encoding == Encoding::Utf16Le {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            }
        });
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .context("Invalid UTF-16 text")?
    };
    ensure!(!raw.contains('\0'), "Binary files aren't supported");
    ensure!(
        raw.len() <= 16 * 1024 * 1024,
        "Decoded text exceeds the 16 MiB editor limit"
    );
    Ok((raw, encoding))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{read, save};
    use std::fs;

    #[test]
    fn both_byte_orders_preserve_astral_characters_crlf_and_save_as() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("notes");
        for encoding in [Encoding::Utf16Le, Encoding::Utf16Be] {
            let raw = "\u{feff}猫 🌍\r\n";
            fs::write(&file, encoding.encode(raw))?;
            let before = read(&file)?;
            assert_eq!(before.encoding, encoding);
            assert!(before.bom && before.crlf);
            assert_eq!(before.text.as_ref(), "猫 🌍\n");
            let copy = dir.path().join(encoding.id(true));
            save(&copy, &before.text, &before, true)?;
            assert_eq!(fs::read(&copy)?.as_slice(), encoding.encode(raw).as_ref());
            let after = save(&file, "hi 😀\n", &before, false)?;
            assert_eq!(after.encoding, encoding);
            assert_eq!(
                fs::read(&file)?.as_slice(),
                encoding.encode("\u{feff}hi 😀\r\n").as_ref()
            );
            fs::write(&file, "\u{feff}hi 😀\r\n")?;
            assert!(!read(&file)?.same_bytes(&after));
            assert!(save(&file, "changed", &after, false).is_err());
        }
        Ok(())
    }

    #[test]
    fn rejects_malformed_and_binary_inputs() {
        for bad in [
            vec![0xff, 0xfe, 1],
            vec![0xfe, 0xff, 0xd8, 0],
            vec![0xff, 0xfe, 0, 0],
            vec![0x80],
            vec![0, 65],
        ] {
            assert!(decode(bad).is_err());
        }
    }
}
