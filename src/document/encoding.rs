//! The saved encoding belongs to the original disk snapshot. Keep it
//! independent of the requested output until an atomic save succeeds.
use anyhow::{Context as _, Result, ensure};
use encoding_rs as rs;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

mod pages;
pub(crate) use pages::Page;

/// Where the letters of an encoding without Unicode are.
#[derive(Clone, Copy)]
enum Codec {
    Known(&'static rs::Encoding),
    Listed(Page),
}
use Codec::{Known, Listed};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEncoding {
    pub encoding: Encoding,
    pub bom: bool,
}

// Use the same identifiers for settings, session recovery, the picker and
// extension snapshots. ISO-8859-1 is distinct from the web's Windows-1252.
macro_rules! codecs {
    ($($variant:ident, $id:literal, $label:literal, $codec:expr;)*) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum Encoding {
            #[default]
            Utf8, Utf16Le, Utf16Be,
            $(#[serde(rename = $id)] $variant,)*
        }

        impl Encoding {
            fn legacy(self) -> Option<Codec> {
                match self {
                    $(Self::$variant => Some($codec),)*
                    _ => None,
                }
            }

            pub fn id(self, bom: bool) -> &'static str {
                match self {
                    Self::Utf8 if bom => "utf8bom",
                    Self::Utf8 => "utf8",
                    Self::Utf16Le => "utf16le",
                    Self::Utf16Be => "utf16be",
                    $(Self::$variant => $id,)*
                }
            }

            pub fn label(self, bom: bool) -> &'static str {
                match self {
                    Self::Utf8 if bom => "UTF-8 with BOM",
                    Self::Utf8 => "UTF-8",
                    Self::Utf16Le => "UTF-16 LE",
                    Self::Utf16Be => "UTF-16 BE",
                    $(Self::$variant => $label,)*
                }
            }
        }

        impl TextEncoding {
            pub const ALL: &'static [Self] = &[
                Self::new(Encoding::Utf8, false), Self::new(Encoding::Utf8, true),
                Self::new(Encoding::Utf16Le, true), Self::new(Encoding::Utf16Be, true),
                $(Self::new(Encoding::$variant, false),)*
            ];
            pub const IDS: &'static [&'static str] = &[
                "utf8", "utf8bom", "utf16le", "utf16be", $($id,)*
            ];
        }
    }
}

// The order of VS Code's list. Its GB 2312 and Big5 have fewer letters than the
// ones here, which other programs read, too.
codecs! {
    Windows1252, "windows1252", "Western (Windows 1252)", Known(rs::WINDOWS_1252);
    Iso88591, "iso88591", "Western (ISO 8859-1)", Listed(pages::LATIN_1);
    Iso88593, "iso88593", "Western (ISO 8859-3)", Known(rs::ISO_8859_3);
    Iso885915, "iso885915", "Western (ISO 8859-15)", Known(rs::ISO_8859_15);
    MacRoman, "macroman", "Western (Mac Roman)", Known(rs::MACINTOSH);
    Cp437, "cp437", "DOS (CP 437)", Listed(pages::CP437);
    Windows1256, "windows1256", "Arabic (Windows 1256)", Known(rs::WINDOWS_1256);
    Iso88596, "iso88596", "Arabic (ISO 8859-6)", Known(rs::ISO_8859_6);
    Windows1257, "windows1257", "Baltic (Windows 1257)", Known(rs::WINDOWS_1257);
    Iso88594, "iso88594", "Baltic (ISO 8859-4)", Known(rs::ISO_8859_4);
    Iso885914, "iso885914", "Celtic (ISO 8859-14)", Known(rs::ISO_8859_14);
    Windows1250, "windows1250", "Central European (Windows 1250)", Known(rs::WINDOWS_1250);
    Iso88592, "iso88592", "Central European (ISO 8859-2)", Known(rs::ISO_8859_2);
    Cp852, "cp852", "Central European (CP 852)", Listed(pages::CP852);
    Windows1251, "windows1251", "Cyrillic (Windows 1251)", Known(rs::WINDOWS_1251);
    Cp866, "cp866", "Cyrillic (CP 866)", Known(rs::IBM866);
    Cp1125, "cp1125", "Cyrillic (CP 1125)", Listed(pages::CP1125);
    Iso88595, "iso88595", "Cyrillic (ISO 8859-5)", Known(rs::ISO_8859_5);
    Koi8R, "koi8r", "Cyrillic (KOI8-R)", Known(rs::KOI8_R);
    Koi8U, "koi8u", "Cyrillic (KOI8-U)", Known(rs::KOI8_U);
    Iso885913, "iso885913", "Estonian (ISO 8859-13)", Known(rs::ISO_8859_13);
    Windows1253, "windows1253", "Greek (Windows 1253)", Known(rs::WINDOWS_1253);
    Iso88597, "iso88597", "Greek (ISO 8859-7)", Known(rs::ISO_8859_7);
    Windows1255, "windows1255", "Hebrew (Windows 1255)", Known(rs::WINDOWS_1255);
    Iso88598, "iso88598", "Hebrew (ISO 8859-8)", Known(rs::ISO_8859_8);
    Iso885910, "iso885910", "Nordic (ISO 8859-10)", Known(rs::ISO_8859_10);
    Iso885916, "iso885916", "Romanian (ISO 8859-16)", Known(rs::ISO_8859_16);
    Windows1254, "windows1254", "Turkish (Windows 1254)", Known(rs::WINDOWS_1254);
    Iso88599, "iso88599", "Turkish (ISO 8859-9)", Listed(pages::ISO_8859_9);
    Cp857, "cp857", "Turkish (CP 857)", Listed(pages::CP857);
    Windows1258, "windows1258", "Vietnamese (Windows 1258)", Known(rs::WINDOWS_1258);
    Gbk, "gbk", "Simplified Chinese (GBK)", Known(rs::GBK);
    Gb18030, "gb18030", "Simplified Chinese (GB18030)", Known(rs::GB18030);
    Cp950, "cp950", "Traditional Chinese (Big5)", Known(rs::BIG5);
    Big5Hkscs, "big5hkscs", "Traditional Chinese (Big5-HKSCS)", Known(rs::BIG5);
    ShiftJis, "shiftjis", "Japanese (Shift JIS)", Known(rs::SHIFT_JIS);
    EucJp, "eucjp", "Japanese (EUC-JP)", Known(rs::EUC_JP);
    EucKr, "euckr", "Korean (EUC-KR)", Known(rs::EUC_KR);
    Windows874, "windows874", "Thai (Windows 874)", Known(rs::WINDOWS_874);
    Iso885911, "iso885911", "Latin/Thai (ISO 8859-11)", Listed(pages::ISO_8859_11);
    Koi8Ru, "koi8ru", "Cyrillic (KOI8-RU)", Listed(pages::KOI8_RU);
    Koi8T, "koi8t", "Tajik (KOI8-T)", Listed(pages::KOI8_T);
    Gb2312, "gb2312", "Simplified Chinese (GB 2312)", Known(rs::GBK);
    Cp865, "cp865", "Nordic DOS (CP 865)", Listed(pages::CP865);
    Cp850, "cp850", "Western European DOS (CP 850)", Listed(pages::CP850);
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

    /// The name in the status bar, without the languages.
    pub fn short(self) -> &'static str {
        let label = self.label();
        match label.split_once('(') {
            Some((_, name)) => name.trim_end_matches(')'),
            None => label,
        }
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
    /// The text that a `page` makes of the bytes is UTF-8.
    pub(crate) fn codec(self) -> &'static rs::Encoding {
        match (self, self.legacy()) {
            (Self::Utf16Le, _) => rs::UTF_16LE,
            (Self::Utf16Be, _) => rs::UTF_16BE,
            (_, Some(Known(codec))) => codec,
            _ => rs::UTF_8,
        }
    }

    pub(crate) fn page(self) -> Option<Page> {
        match self.legacy() {
            Some(Listed(page)) => Some(page),
            _ => None,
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
        Ok(match (self, self.legacy()) {
            (Self::Utf16Le, _) => {
                Cow::Owned(raw.encode_utf16().flat_map(u16::to_le_bytes).collect())
            }
            (Self::Utf16Be, _) => {
                Cow::Owned(raw.encode_utf16().flat_map(u16::to_be_bytes).collect())
            }
            (_, None) => Cow::Borrowed(raw.as_bytes()),
            (_, Some(Listed(page))) => Cow::Owned(page.bytes(raw).with_context(loss)?),
            (_, Some(Known(codec))) => {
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
        _ => unsigned(bytes).unwrap_or(fallback),
    }
}

/// Read what may not be text. A sign stands for each part that is no letter.
pub(super) fn decode_any(
    bytes: &[u8],
    forced: Option<Encoding>,
    fallback: Encoding,
) -> (String, Encoding) {
    let encoding = forced.unwrap_or_else(|| marked(bytes, fallback));
    let text = match encoding.page() {
        Some(page) => page.text(bytes),
        None => {
            let (text, _) = encoding.codec().decode_without_bom_handling(bytes);
            text.into_owned()
        }
    };
    (text, encoding)
}

/// UTF-16 without a signature, as VS Code recognizes it: every other byte at
/// the start is zero.
fn unsigned(bytes: &[u8]) -> Option<Encoding> {
    let start = &bytes[..bytes.len().min(512)];
    let zeros = |odd: usize| {
        let mut bytes = start.iter().enumerate();
        bytes.all(|(ix, byte)| (*byte == 0) == (ix % 2 == odd))
    };
    if !start.contains(&0) || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let found = [(1, Encoding::Utf16Le), (0, Encoding::Utf16Be)];
    found
        .into_iter()
        .find_map(|(odd, codec)| zeros(odd).then_some(codec))
}

/// Why contents can't be shown as text.
#[derive(Debug)]
pub struct NotText(anyhow::Error);

impl std::fmt::Display for NotText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for NotText {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.source()
    }
}

/// Keep the original line endings and any BOM for conflict checking.
pub(crate) fn decode_as(
    bytes: Vec<u8>,
    forced: Option<Encoding>,
    fallback: Encoding,
) -> Result<(String, Encoding)> {
    let (raw, encoding) = decode(bytes, forced, fallback).map_err(NotText)?;
    ensure!(
        raw.len() <= super::MOST,
        "Decoded text exceeds the 50 MiB editor limit"
    );
    Ok((raw, encoding))
}

fn decode(
    bytes: Vec<u8>,
    forced: Option<Encoding>,
    fallback: Encoding,
) -> Result<(String, Encoding)> {
    let encoding = forced.unwrap_or_else(|| marked(&bytes, fallback));
    let invalid = || format!("Invalid {} text", encoding.label(false));
    let raw = match (encoding, encoding.legacy()) {
        (Encoding::Utf16Le | Encoding::Utf16Be, _) => {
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
        (_, None) => {
            String::from_utf8(bytes).context("Invalid UTF-8. Try File: Open File with Encoding…")?
        }
        (_, Some(Listed(page))) => page.read(&bytes).with_context(invalid)?,
        (_, Some(Known(codec))) => {
            let raw = codec
                .decode_without_bom_handling_and_without_replacement(&bytes)
                .with_context(invalid)?;
            ensure!(
                encoding.encode(&raw)?.as_ref() == bytes,
                "These bytes cannot be round-tripped as {}",
                encoding.label(false)
            );
            raw.into_owned()
        }
    };
    ensure!(!raw.contains('\0'), "Binary files aren't supported");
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
        assert_eq!(TextEncoding::ALL.len(), 49);
        let mut seen = std::collections::HashSet::new();
        for (i, &e) in TextEncoding::ALL.iter().enumerate() {
            assert!(seen.insert(e.id()));
            assert_eq!(TextEncoding::IDS[i], e.id());
            assert_eq!(TextEncoding::parse(e.id()), Some(e));
            assert!(!e.short().contains(['(', ')']), "{}", e.short());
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
            (Cp437, "été ß"),
            (Iso88599, "Işık"),
            (Cp950, "中文"),
        ] {
            let bytes = codec.encode(text)?.into_owned();
            assert_eq!(decode_as(bytes, Some(codec), Utf8)?.0, text);
        }
        assert!(Cp437.encode("猫").is_err());
        assert!(decode_as(vec![0xd5], Some(Cp857), Utf8).is_err());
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
    fn the_zeros_of_utf16_tell_it_from_other_files() -> Result<()> {
        use Encoding::*;
        for codec in [Utf16Le, Utf16Be] {
            // Letters outside of the first part of Unicode may follow.
            let long = "body { }\n".repeat(60) + "猫";
            for text in ["ASCII", &long] {
                let bytes = codec.encode(text)?.into_owned();
                let read = decode_as(bytes, None, Windows1252)?;
                assert_eq!(read, (text.to_owned(), codec));
            }
        }
        // VS Code can't tell these apart either.
        assert!(decode_as(Utf16Le.encode("a猫")?.into_owned(), None, Utf8).is_err());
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
            vec![0, 65, 0],
            vec![65, 0, 0, 65],
        ] {
            assert!(decode_as(bad, None, Encoding::Utf8).is_err());
        }
    }
}
