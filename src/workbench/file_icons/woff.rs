//! WOFF 1 has independently compressed OpenType tables. Keep those tables
//! alive for ttf-parser without rebuilding a second copy of the whole font.
use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;
use std::collections::BTreeMap;
use ttf_parser::{Face, RawFaceTables};

const HEADER: usize = 44;
const RECORD: usize = 20;

pub(super) struct Woff {
    tables: BTreeMap<[u8; 4], Vec<u8>>,
    size: usize,
}

fn word(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn checksum(tag: &[u8; 4], table: &[u8]) -> u32 {
    let mut sum = 0u32;
    for (index, chunk) in table.chunks(4).enumerate() {
        // checkSumAdjustment is zeroed for the head table's checksum.
        if tag == b"head" && index == 2 {
            continue;
        }
        let mut bytes = [0; 4];
        bytes[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(bytes));
    }
    sum
}

impl Woff {
    pub(super) fn parse(bytes: &[u8], limit: usize) -> Option<Self> {
        if bytes.get(..4)? != b"wOFF"
            || !matches!(word(bytes, 4)?, 0x00010000 | 0x4f54544f | 0x74727565)
            || word(bytes, 8)? as usize != bytes.len()
            || bytes.get(14..16)? != [0, 0]
        {
            return None;
        }
        let count = u16::from_be_bytes(bytes.get(12..14)?.try_into().ok()?) as usize;
        if !(1..=256).contains(&count) {
            return None;
        }
        let start = HEADER + count * RECORD;
        let directory = bytes.get(HEADER..start)?;
        let mut size = 0usize;
        let mut sfnt_size = 12 + count * 16;
        let mut records = Vec::with_capacity(count);
        // Validate the full budget and all offsets before inflating anything.
        for entry in directory.as_chunks::<RECORD>().0 {
            let tag: [u8; 4] = entry[..4].try_into().ok()?;
            let offset = word(entry, 4)? as usize;
            let compressed = word(entry, 8)? as usize;
            let original = word(entry, 12)? as usize;
            size = size.checked_add(original)?;
            sfnt_size = sfnt_size.checked_add(original.checked_next_multiple_of(4)?)?;
            if size > limit || compressed > original || !offset.is_multiple_of(4) {
                return None;
            }
            records.push((offset, tag, compressed, original, word(entry, 16)?));
        }
        if sfnt_size != word(bytes, 16)? as usize {
            return None;
        }
        // The directory is ordered by tag, not by physical table location.
        records.sort_unstable();
        let mut tables = BTreeMap::new();
        let mut cursor = start;
        for (offset, tag, compressed, original, expected) in records {
            if offset != cursor || tables.contains_key(&tag) {
                return None;
            }
            let end = offset.checked_add(compressed)?;
            let data = bytes.get(offset..end)?;
            cursor = end.checked_next_multiple_of(4)?;
            if bytes.get(end..cursor)?.iter().any(|&v| v != 0) {
                return None;
            }
            let table = if compressed == original {
                data.to_vec()
            } else {
                decompress_to_vec_zlib_with_limit(data, original).ok()?
            };
            if table.len() != original || checksum(&tag, &table) != expected {
                return None;
            }
            tables.insert(tag, table);
        }
        // Optional XML metadata and private data are never decompressed.
        let font = Self { tables, size };
        font.face()?;
        Some(font)
    }

    pub(super) fn face(&self) -> Option<Face<'_>> {
        let get = |tag: &[u8; 4]| self.tables.get(tag).map(Vec::as_slice);
        Face::from_raw_tables(RawFaceTables {
            head: get(b"head")?,
            hhea: get(b"hhea")?,
            maxp: get(b"maxp")?,
            cmap: get(b"cmap"),
            glyf: get(b"glyf"),
            loca: get(b"loca"),
            cff: get(b"CFF "),
            hmtx: get(b"hmtx"),
            os2: get(b"OS/2"),
            ..Default::default()
        })
        .ok()
    }

    pub(super) fn size(&self) -> usize {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec_zlib;

    fn put(data: &mut [u8], offset: usize, value: usize) {
        data[offset..offset + 4].copy_from_slice(&(value as u32).to_be_bytes());
    }

    fn fixture() -> (Vec<u8>, usize) {
        let font = include_bytes!("../../../assets/codicons/codicon.ttf");
        let count = u16::from_be_bytes([font[4], font[5]]) as usize;
        let mut bytes = vec![0; HEADER + count * RECORD];
        bytes[..4].copy_from_slice(b"wOFF");
        bytes[4..8].copy_from_slice(&font[..4]);
        bytes[12..14].copy_from_slice(&font[4..6]);
        let mut size = 0;
        let mut sfnt = 12 + count * 16;
        for i in 0..count {
            let src = 12 + i * 16;
            let dst = HEADER + i * RECORD;
            let offset = word(font, src + 8).unwrap() as usize;
            let len = word(font, src + 12).unwrap() as usize;
            let raw = &font[offset..offset + len];
            let encoded = compress_to_vec_zlib(raw, 1);
            let data = if encoded.len() < len {
                &encoded[..]
            } else {
                raw
            };
            let start = bytes.len();
            bytes[dst..dst + 4].copy_from_slice(&font[src..src + 4]);
            put(&mut bytes, dst + 4, start);
            put(&mut bytes, dst + 8, data.len());
            put(&mut bytes, dst + 12, len);
            bytes[dst + 16..dst + 20].copy_from_slice(&font[src + 4..src + 8]);
            bytes.extend_from_slice(data);
            bytes.resize(bytes.len().next_multiple_of(4), 0);
            size += len;
            sfnt += len.next_multiple_of(4);
        }
        let len = bytes.len();
        put(&mut bytes, 8, len);
        put(&mut bytes, 16, sfnt);
        (bytes, size)
    }

    #[test]
    fn compressed_and_raw_tables_share_a_budget() {
        let (bytes, size) = fixture();
        let font = Woff::parse(&bytes, size).unwrap();
        assert_eq!(font.size(), size);
        let face = font.face().unwrap();
        let glyph = face.glyph_index('\u{eba0}').unwrap();
        assert!(face.glyph_bounding_box(glyph).is_some());
        assert!(Woff::parse(&bytes, size - 1).is_none());
    }

    #[test]
    fn rejects_truncation_unaligned_offsets_corruption_and_overlong_inflation() {
        let (bytes, size) = fixture();
        for len in [0, 12, HEADER, bytes.len() - 1] {
            assert!(Woff::parse(&bytes[..len], size).is_none());
        }
        let entry = HEADER + 3 * RECORD;
        assert_eq!(&bytes[entry..entry + 4], b"glyf");
        let offset = word(&bytes, entry + 4).unwrap() as usize;
        let compressed = word(&bytes, entry + 8).unwrap() as usize;
        let original = word(&bytes, entry + 12).unwrap() as usize;
        assert!(compressed < original - 4);
        let mut bad = bytes.clone();
        put(&mut bad, entry + 4, offset + 1);
        assert!(Woff::parse(&bad, size).is_none());
        let mut bad = bytes.clone();
        bad[offset] ^= 0xff;
        assert!(Woff::parse(&bad, size).is_none());
        let mut bad = bytes.clone();
        put(&mut bad, entry + 8, compressed - 1);
        assert!(Woff::parse(&bad, size).is_none());
        let mut bad = bytes.clone();
        put(&mut bad, entry + 12, original - 4);
        put(&mut bad, 16, word(&bytes, 16).unwrap() as usize - 4);
        assert!(Woff::parse(&bad, size).is_none());
    }
}
