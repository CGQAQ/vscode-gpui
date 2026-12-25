//! The saved encoding belongs to the original disk snapshot. Keep it
//! independent of the requested output until an atomic save succeeds.
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEncoding {
    pub encoding: Encoding,
    pub bom: bool,
}

// Use the same identifiers for settings, session recovery, the picker and
// extension snapshots. ISO-8859-1 is distinct from the web's Windows-1252.
macro_rules! codecs {
    ($($variant:ident, $id:literal, $label:literal, $codec:ident;)*) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum Encoding {
            #[default]
            Utf8, Utf16Le, Utf16Be, Iso88591,
            $(#[serde(rename = $id)] $variant,)*
        }

        impl Encoding {
            fn legacy(self) -> Option<&'static encoding_rs::Encoding> {
                match self {
                    $(Self::$variant => Some(encoding_rs::$codec),)*
                    _ => None,
                }
            }

            pub fn id(self, bom: bool) -> &'static str {
                match self {
                    Self::Utf8 if bom => "utf8bom",
                    Self::Utf8 => "utf8",
                    Self::Utf16Le => "utf16le",
                    Self::Utf16Be => "utf16be",
                    Self::Iso88591 => "iso88591",
                    $(Self::$variant => $id,)*
                }
            }

            pub fn label(self, bom: bool) -> &'static str {
                match self {
                    Self::Utf8 if bom => "UTF-8 with BOM",
                    Self::Utf8 => "UTF-8",
                    Self::Utf16Le => "UTF-16 LE",
                    Self::Utf16Be => "UTF-16 BE",
                    Self::Iso88591 => "Western (ISO 8859-1)",
                    $(Self::$variant => $label,)*
                }
            }
        }

        impl TextEncoding {
            pub const ALL: &'static [Self] = &[
                Self::new(Encoding::Utf8, false), Self::new(Encoding::Utf8, true),
                Self::new(Encoding::Utf16Le, true), Self::new(Encoding::Utf16Be, true),
                Self::new(Encoding::Iso88591, false),
                $(Self::new(Encoding::$variant, false),)*
            ];
            pub const IDS: &'static [&'static str] = &[
                "utf8", "utf8bom", "utf16le", "utf16be", "iso88591", $($id,)*
            ];
        }
    }
}

codecs! {
    Windows1252, "windows1252", "Western (Windows 1252)", WINDOWS_1252;
    Iso88593, "iso88593", "Western (ISO 8859-3)", ISO_8859_3;
    Iso885915, "iso885915", "Western (ISO 8859-15)", ISO_8859_15;
    MacRoman, "macroman", "Western (Mac Roman)", MACINTOSH;
    Windows1256, "windows1256", "Arabic (Windows 1256)", WINDOWS_1256;
    Iso88596, "iso88596", "Arabic (ISO 8859-6)", ISO_8859_6;
    Windows1257, "windows1257", "Baltic (Windows 1257)", WINDOWS_1257;
    Iso88594, "iso88594", "Baltic (ISO 8859-4)", ISO_8859_4;
    Iso885914, "iso885914", "Celtic (ISO 8859-14)", ISO_8859_14;
    Windows1250, "windows1250", "Central European (Windows 1250)", WINDOWS_1250;
    Iso88592, "iso88592", "Central European (ISO 8859-2)", ISO_8859_2;
    Windows1251, "windows1251", "Cyrillic (Windows 1251)", WINDOWS_1251;
    Cp866, "cp866", "Cyrillic (CP 866)", IBM866;
    Iso88595, "iso88595", "Cyrillic (ISO 8859-5)", ISO_8859_5;
    Koi8R, "koi8r", "Cyrillic (KOI8-R)", KOI8_R;
    Koi8U, "koi8u", "Cyrillic (KOI8-U)", KOI8_U;
    Iso885913, "iso885913", "Estonian (ISO 8859-13)", ISO_8859_13;
    Windows1253, "windows1253", "Greek (Windows 1253)", WINDOWS_1253;
    Iso88597, "iso88597", "Greek (ISO 8859-7)", ISO_8859_7;
    Windows1255, "windows1255", "Hebrew (Windows 1255)", WINDOWS_1255;
    Iso88598, "iso88598", "Hebrew (ISO 8859-8)", ISO_8859_8;
    Iso885910, "iso885910", "Nordic (ISO 8859-10)", ISO_8859_10;
    Iso885916, "iso885916", "Romanian (ISO 8859-16)", ISO_8859_16;
    Windows1254, "windows1254", "Turkish (Windows 1254)", WINDOWS_1254;
    Windows1258, "windows1258", "Vietnamese (Windows 1258)", WINDOWS_1258;
    Gbk, "gbk", "Simplified Chinese (GBK)", GBK;
    Gb18030, "gb18030", "Simplified Chinese (GB18030)", GB18030;
    Big5Hkscs, "big5hkscs", "Traditional Chinese (Big5-HKSCS)", BIG5;
    ShiftJis, "shiftjis", "Japanese (Shift JIS)", SHIFT_JIS;
    EucJp, "eucjp", "Japanese (EUC-JP)", EUC_JP;
    EucKr, "euckr", "Korean (EUC-KR)", EUC_KR;
    Windows874, "windows874", "Thai (Windows 874)", WINDOWS_874;
}

impl TextEncoding {
    pub const fn new(encoding: Encoding, bom: bool) -> Self {
        Self { encoding, bom }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|e| e.id() == id)
    }

    pub fn id(self) -> &'static str {
        self.encoding.id(self.bom)
    }

    pub fn label(self) -> &'static str {
        self.encoding.label(self.bom)
    }

    // Explicit choices without a signature must survive reloads and restarts.
    pub fn fallback(self) -> Encoding {
        if self.bom {
            Encoding::Utf8
        } else {
            self.encoding
        }
    }
}

impl Encoding {
    /// Reads a text of any length. Letters that it can't read get a sign.
    pub(crate) fn codec(self) -> &'static encoding_rs::Encoding {
        match self {
            Self::Utf16Le => encoding_rs::UTF_16LE,
            Self::Utf16Be => encoding_rs::UTF_16BE,
            // They only differ in letters that nobody can see.
            Self::Iso88591 => encoding_rs::WINDOWS_1252,
            _ => self.legacy().unwrap_or(encoding_rs::UTF_8),
        }
    }

    pub fn unicode(self) -> bool {
        matches!(self, Self::Utf8 | Self::Utf16Le | Self::Utf16Be)
    }

    pub fn encode(self, raw: &str) -> Result<Cow<'_, [u8]>> {
        let loss = || {
            format!(
                "{} cannot represent this text exactly. Save with UTF-8 instead.",
                self.label(false)
            )
        };
        Ok(match self {
            Self::Utf8 => Cow::Borrowed(raw.as_bytes()),
            Self::Utf16Le => Cow::Owned(raw.encode_utf16().flat_map(u16::to_le_bytes).collect()),
            Self::Utf16Be => Cow::Owned(raw.encode_utf16().flat_map(u16::to_be_bytes).collect()),
            Self::Iso88591 => Cow::Owned(
                raw.chars()
                    .map(|c| u8::try_from(c as u32))
                    .collect::<Result<Vec<_>, _>>()
                    .with_context(loss)?,
            ),
            _ => {
                let codec = self.legacy().unwrap();
                let (bytes, _, errors) = codec.encode(raw);
                // Some legacy encoders accept compatibility characters that
                // decode to different text, e.g. the Shift JIS yen/backslash.
                ensure!(
                    !errors
                        && codec
                            .decode_without_bom_handling_and_without_replacement(&bytes)
                            .as_deref()
                            == Some(raw),
                    loss()
                );
                bytes
            }
        })
    }
}

/// The first bytes of a file can tell its encoding.
fn marked(bytes: &[u8], fallback: Encoding) -> Encoding {
    match bytes {
        [0xff, 0xfe, ..] => Encoding::Utf16Le,
        [0xfe, 0xff, ..] => Encoding::Utf16Be,
        [0xef, 0xbb, 0xbf, ..] => Encoding::Utf8,
        _ => fallback,
    }
}

/// Read what may not be text. A sign stands for each part that is no letter.
pub(super) fn decode_any(
    bytes: &[u8],
    forced: Option<Encoding>,
    fallback: Encoding,
) -> (String, Encoding) {
    let encoding = forced.unwrap_or_else(|| marked(bytes, fallback));
    let text = match encoding {
        Encoding::Iso88591 => bytes.iter().map(|&byte| char::from(byte)).collect(),
        _ => {
            let (text, _) = encoding.codec().decode_without_bom_handling(bytes);
            text.into_owned()
        }
    };
    (text, encoding)
}

/// Keep the original line endings and any BOM for conflict checking.
pub(crate) fn decode_as(
    bytes: Vec<u8>,
    forced: Option<Encoding>,
    fallback: Encoding,
) -> Result<(String, Encoding)> {
    let encoding = forced.unwrap_or_else(|| marked(&bytes, fallback));
    let raw = match encoding {
        Encoding::Utf8 => {
            String::from_utf8(bytes).context("Invalid UTF-8. Try File: Open File with Encoding…")?
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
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
        }
        Encoding::Iso88591 => bytes.into_iter().map(char::from).collect(),
        _ => {
            let raw = encoding
                .legacy()
                .unwrap()
                .decode_without_bom_handling_and_without_replacement(&bytes)
                .with_context(|| format!("Invalid {} text", encoding.label(false)))?;
            ensure!(
                encoding.encode(&raw)?.as_ref() == bytes,
                "These bytes cannot be round-tripped as {}",
                encoding.label(false)
            );
            raw.into_owned()
        }
    };
    ensure!(!raw.contains('\0'), "Binary files aren't supported");
    ensure!(
        raw.len() <= super::MOST,
        "Decoded text exceeds the 50 MiB editor limit"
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
            fs::write(&file, encoding.encode(raw)?)?;
            let before = read(&file)?;
            assert_eq!(before.encoding, encoding);
            assert!(before.bom && before.crlf);
            assert_eq!(before.text.as_ref(), "猫 🌍\n");
            let copy = dir.path().join(encoding.id(true));
            save(&copy, &before.text, &before, true)?;
            assert_eq!(fs::read(&copy)?.as_slice(), encoding.encode(raw)?.as_ref());
            let after = save(&file, "hi 😀\n", &before, false)?;
            assert_eq!(after.encoding, encoding);
            assert_eq!(
                fs::read(&file)?.as_slice(),
                encoding.encode("\u{feff}hi 😀\r\n")?.as_ref()
            );
            fs::write(&file, "\u{feff}hi 😀\r\n")?;
            assert!(!read(&file)?.same_bytes(&after));
            assert!(save(&file, "changed", &after, false).is_err());
        }
        Ok(())
    }

    #[test]
    fn picker_entries_and_ids_match_and_ascii_round_trips() -> Result<()> {
        assert_eq!(TextEncoding::ALL.len(), 37);
        let mut seen = std::collections::HashSet::new();
        for (i, &e) in TextEncoding::ALL.iter().enumerate() {
            assert!(seen.insert(e.id()));
            assert_eq!(TextEncoding::IDS[i], e.id());
            assert_eq!(TextEncoding::parse(e.id()), Some(e));
            let raw = if e.bom { "\u{feff}ASCII" } else { "ASCII" };
            let bytes = e.encoding.encode(raw)?;
            let (text, codec) = decode_as(bytes.to_vec(), None, e.fallback())?;
            assert_eq!((text.as_str(), codec), (raw, e.encoding));
            let restored: TextEncoding = serde_json::from_value(serde_json::to_value(e)?)?;
            assert_eq!(restored, e);
        }
        assert_eq!(TextEncoding::parse("unknown"), None);
        Ok(())
    }

    #[test]
    fn legacy_formats_and_bomless_utf16_are_explicit_and_lossless() -> Result<()> {
        use Encoding::*;
        for (codec, text) in [
            (ShiftJis, "東京"),
            (EucKr, "서울"),
            (Gbk, "中文"),
            (Gb18030, "🌍"),
            (Windows1251, "привет"),
            (Iso88591, "olé"),
            (Utf16Le, "hi🌍"),
            (Utf16Be, "hi🌍"),
        ] {
            let bytes = codec.encode(text)?.into_owned();
            assert_eq!(decode_as(bytes, Some(codec), Utf8)?.0, text);
        }
        assert_eq!(decode_as(vec![0x80], Some(Windows1252), Utf8)?.0, "€");
        assert_eq!(decode_as(vec![0x80], Some(Iso88591), Utf8)?.0, "\u{80}");
        assert_eq!(
            decode_as(b"\xef\xbb\xbfhi".to_vec(), None, Windows1252)?.1,
            Utf8
        );
        assert_eq!(
            decode_as(b"\xef\xbb\xbfhi".to_vec(), Some(Windows1252), Utf8)?.0,
            "ï»¿hi"
        );
        assert!(decode_as(vec![0x82], Some(ShiftJis), Utf8).is_err());
        assert!(ShiftJis.encode("¥").is_err());
        Ok(())
    }

    #[test]
    fn conversion_preserves_mixed_endings_and_checks_source_bytes_and_output() -> Result<()> {
        use crate::document::{Existing, read_as, save_with_format};
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("notes");
        let bytes = b"\x80\r\n\x93hi\x94\n";
        fs::write(&file, bytes)?;
        let before = read_as(&file, Some(Encoding::Windows1252), Encoding::Utf8)?;
        assert_eq!(before.text.as_ref(), "€\n“hi”\n");
        assert!(save(&file, "unrepresentable 😄", &before, false).is_err());
        assert_eq!(fs::read(&file)?, bytes);
        let target = TextEncoding::parse("utf8bom").unwrap();
        let converted = save_with_format(
            &file,
            &before.text,
            &before,
            Existing::Unchanged,
            false,
            target,
        )?;
        assert_eq!(fs::read_to_string(&file)?, "\u{feff}€\r\n“hi”\n");
        assert!(converted.bom);
        let plain = save_with_format(
            &file,
            &converted.text,
            &converted,
            Existing::Unchanged,
            false,
            TextEncoding::default(),
        )?;
        assert_eq!(fs::read_to_string(&file)?, "€\r\n“hi”\n");
        fs::write(&file, bytes)?;
        assert!(
            save_with_format(
                &file,
                &plain.text,
                &plain,
                Existing::Unchanged,
                false,
                target
            )
            .is_err()
        );
        assert_eq!(fs::read(&file)?, bytes);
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
            assert!(decode_as(bad, None, Encoding::Utf8).is_err());
        }
    }
}
