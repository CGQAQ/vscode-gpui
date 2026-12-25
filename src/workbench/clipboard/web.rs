//! What VS Code notes beside a text that it copies: whether it is a line or
//! columns, and what each cursor had. VS Code is a web page, and its browser
//! has one format for all that pages put on the clipboard besides text.
use super::*;

const KIND: &str = "vscode-editor-data";

#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Note {
    version: u32,
    is_from_empty_selection: Option<bool>,
    is_block: Option<bool>,
    multicursor_text: Option<Vec<String>>,
    mode: Option<String>,
}

impl Note {
    /// None if the text alone says enough.
    pub fn new(text: &str, origin: &Origin) -> Option<Self> {
        if !origin.line && origin.parts.is_empty() {
            return None;
        }
        let each = split(text, &origin.parts);
        Some(Self {
            version: 1,
            is_from_empty_selection: Some(origin.line),
            is_block: Some(origin.block),
            multicursor_text: (!each.is_empty()).then_some(each),
            mode: None,
        })
    }

    /// What it says about a text.
    pub fn tell(self, new: &mut Text) {
        if self.version != 1 {
            return;
        }
        let each = self.multicursor_text.unwrap_or_default();
        let each: Vec<_> = (each.iter())
            .map(|part| part.replace("\r\n", "\n"))
            .collect();
        if !each.is_empty() && each.join("\n") == new.text {
            new.each = each;
        }
        new.block = self.is_block == Some(true);
        new.line = self.is_from_empty_selection == Some(true) && new.text.ends_with('\n');
    }
}

/// Pairs of a kind and a text. Each number has four bytes, and each text begins
/// with its length and fills up the last four of its bytes.
fn pack(pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut data = Vec::from((pairs.len() as u32).to_le_bytes());
    for part in pairs.iter().flat_map(|(kind, text)| [kind, text]) {
        let units: Vec<u16> = part.encode_utf16().collect();
        data.extend((units.len() as u32).to_le_bytes());
        data.extend(units.into_iter().flat_map(u16::to_le_bytes));
        data.resize(data.len().next_multiple_of(4), 0);
    }
    let mut all = Vec::from((data.len() as u32).to_le_bytes());
    all.extend(data);
    all
}

fn unpack(data: &[u8]) -> Option<Vec<(String, String)>> {
    fn number(data: &mut &[u8]) -> Option<usize> {
        let (first, rest) = data.split_first_chunk::<4>()?;
        *data = rest;
        usize::try_from(u32::from_le_bytes(*first)).ok()
    }
    fn text(data: &mut &[u8]) -> Option<String> {
        let length = number(data)?.checked_mul(2)?;
        let units: Vec<_> = (data.get(..length)?.as_chunks::<2>().0.iter())
            .map(|unit| u16::from_le_bytes(*unit))
            .collect();
        *data = data.get(length.next_multiple_of(4)..).unwrap_or_default();
        String::from_utf16(&units).ok()
    }
    let mut data = data;
    let size = number(&mut data)?;
    let mut data = data.get(..size)?;
    let count = number(&mut data)?;
    (0..count)
        .map(|_| Some((text(&mut data)?, text(&mut data)?)))
        .collect()
}

/// Put a note beside the text that was just copied.
pub(super) fn add(note: &Note, cx: &mut App) {
    let Ok(note) = serde_json::to_string(note) else {
        return;
    };
    let data = pack(&[(KIND, &note)]);
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        cx.default_global::<Fake>().data = Some(data);
        return;
    }
    let _ = cx;
    html::add_data(&data);
}

/// The note beside the text that is there now.
pub(super) fn read(cx: &App) -> Option<Note> {
    let data = {
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            cx.try_global::<Fake>()?.data.clone()
        } else {
            html::data()
        }
        #[cfg(not(feature = "smoke"))]
        {
            let _ = cx;
            html::data()
        }
    };
    let mut pairs = unpack(&data?)?.into_iter();
    let (_, note) = pairs.find(|(kind, _)| kind == KIND)?;
    serde_json::from_str(&note).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_of_a_page_is_as_the_browser_writes_it() {
        let data = pack(&[("a", "bcd")]);
        let expected: &[&[u8]] = &[
            &[24, 0, 0, 0],
            &[1, 0, 0, 0],
            &[1, 0, 0, 0, b'a', 0, 0, 0],
            &[3, 0, 0, 0, b'b', 0, b'c', 0, b'd', 0, 0, 0],
        ];
        assert_eq!(data, expected.concat());
        let pairs = [("text/x", "\u{1f408} é"), ("", "\r\n")];
        let own = |(kind, text): (&str, &str)| (kind.to_owned(), text.to_owned());
        let packed = pack(&pairs);
        assert_eq!(unpack(&packed), Some(pairs.map(own).to_vec()));
        for end in 0..packed.len() {
            assert_eq!(unpack(&packed[..end]), None);
        }
        // Nobody promises that there is as much as the first number says.
        assert_eq!(unpack(&[4, 0, 0, 0, 255, 255, 255, 255]), None);
        assert_eq!(
            unpack(&[12, 0, 0, 0, 1, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0]),
            None
        );
    }

    #[test]
    fn a_note_tells_about_columns_lines_and_cursors() {
        let text = |text: &str| Text {
            text: text.into(),
            ..Default::default()
        };
        let read = |note: &str, copied: &str| {
            let mut new = text(copied);
            serde_json::from_str::<Note>(note).unwrap().tell(&mut new);
            new
        };
        let columns = Text {
            each: vec!["ab".into(), "c".into()],
            block: true,
            ..text("ab\nc")
        };
        let note = r#"{"version":1,"id":"x","isFromEmptySelection":false,"isBlock":true,"multicursorText":["ab","c"],"mode":"rust"}"#;
        assert_eq!(read(note, "ab\nc"), columns);
        // The note is about another text.
        let other = read(note, "ab\nd");
        assert!(other.each.is_empty());
        let line =
            r#"{"version":1,"isFromEmptySelection":true,"multicursorText":null,"mode":null}"#;
        assert!(read(line, "ab\n").line && !read(line, "ab").line);
        assert_eq!(read(r#"{"version":2,"isBlock":true}"#, "a"), text("a"));

        // The own notes say the same again.
        let origin = Origin {
            parts: vec![2, 1],
            block: true,
            ..Default::default()
        };
        let mut new = text("ab\nc");
        Note::new("ab\nc", &origin).unwrap().tell(&mut new);
        assert_eq!(new, columns);
        assert_eq!(Note::new("ab", &Origin::default()), None);
    }
}
