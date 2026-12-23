//! The codecs in a sound or video file. A browser leaves out sound that it
//! can't play and says nothing, so the page asks about each codec.
use std::{
    collections::HashMap,
    io::{self, Read, Seek, SeekFrom},
};

const CHUNK: u64 = 64 * 1024;
/// So much of a file is read at most.
const MAX_CHUNKS: usize = 32;
/// So many parts are looked at on each level of a file.
const MAX_PARTS: u32 = 64;

#[derive(Debug, PartialEq)]
pub struct Track {
    pub video: bool,
    /// As in the type of a file, for example `mp4a.40.2`.
    pub codec: String,
    pub name: Option<&'static str>,
}

fn sound(codec: impl Into<String>, name: Option<&'static str>) -> Track {
    Track {
        video: false,
        codec: codec.into(),
        name,
    }
}

#[derive(Debug, PartialEq)]
pub struct Info {
    pub container: &'static str,
    /// The pictures of an MP4 file are not among them.
    pub tracks: Vec<Track>,
}

/// Nothing if the file is of another kind, broken, or has its tracks too deep
/// inside.
pub fn read(source: impl Read + Seek) -> Option<Info> {
    let mut file = File::new(source).ok()?;
    let head = file.read(0, 12).ok().filter(|head| head.len() == 12)?;
    let (container, tracks) = match &head[..4] {
        _ if matches!(
            &head[4..8],
            b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide"
        ) =>
        {
            ("mp4", mp4(&mut file))
        }
        [0x1a, 0x45, 0xdf, 0xa3] => ("webm", webm(&mut file)),
        b"OggS" => ("ogg", ogg(&mut file)),
        b"RIFF" if &head[8..] == b"WAVE" => ("wav", wav(&mut file)),
        _ => return None,
    };
    let tracks = tracks.ok()?;
    Some(Info { container, tracks })
}

/// Reads whole chunks and keeps them, since most parts are small.
struct File<R> {
    source: R,
    size: u64,
    chunks: HashMap<u64, Vec<u8>>,
}

impl<R: Read + Seek> File<R> {
    fn new(mut source: R) -> io::Result<Self> {
        Ok(Self {
            size: source.seek(SeekFrom::End(0))?,
            source,
            chunks: HashMap::new(),
        })
    }

    /// Fewer bytes at the end of the file.
    fn read(&mut self, at: u64, length: u64) -> io::Result<Vec<u8>> {
        let end = at.saturating_add(length).min(self.size);
        let mut found = vec![];
        let mut at = at;
        while at < end {
            let (index, inside) = (at / CHUNK, (at % CHUNK) as usize);
            let chunk = self.chunk(index)?;
            let part = chunk.get(inside..).unwrap_or_default();
            let part = &part[..part.len().min((end - at) as usize)];
            if part.is_empty() {
                break;
            }
            found.extend_from_slice(part);
            at += part.len() as u64;
        }
        Ok(found)
    }

    fn chunk(&mut self, index: u64) -> io::Result<&[u8]> {
        if !self.chunks.contains_key(&index) {
            if self.chunks.len() >= MAX_CHUNKS {
                return Err(io::Error::other("The codecs are too deep in the file"));
            }
            self.source.seek(SeekFrom::Start(index * CHUNK))?;
            let mut chunk = vec![];
            (&mut self.source).take(CHUNK).read_to_end(&mut chunk)?;
            self.chunks.insert(index, chunk);
        }
        Ok(&self.chunks[&index])
    }
}

fn number(bytes: &[u8]) -> u64 {
    (bytes.iter()).fold(0, |all, byte| all << 8 | u64::from(*byte))
}

/// A part of a file with a name, and where its contents are.
struct Part {
    name: u64,
    start: u64,
    end: u64,
}

/// Goes from one part to the next.
struct Parts {
    at: u64,
    end: u64,
    left: u32,
}

impl Parts {
    fn new(start: u64, end: u64) -> Self {
        Self {
            at: start,
            end,
            left: MAX_PARTS,
        }
    }

    fn inside(part: &Part) -> Self {
        Self::new(part.start, part.end)
    }

    fn step(&mut self) -> bool {
        let more = self.left > 0;
        self.left = self.left.saturating_sub(1);
        more
    }

    /// The next box of an MP4 file.
    fn mp4<R: Read + Seek>(&mut self, file: &mut File<R>) -> io::Result<Option<Part>> {
        if !self.step() || self.at.saturating_add(8) > self.end {
            return Ok(None);
        }
        let head = file.read(self.at, 16)?;
        if head.len() < 8 {
            return Ok(None);
        }
        let (mut size, mut before) = (number(&head[..4]), 8);
        match size {
            1 if head.len() < 16 => return Ok(None),
            1 => (size, before) = (number(&head[8..]), 16),
            // It goes on to the end of the file.
            0 => size = self.end - self.at,
            _ => {}
        }
        if size < before {
            return Ok(None);
        }
        let start = self.at + before;
        let next = self.at.saturating_add(size);
        self.at = next;
        Ok(Some(Part {
            name: number(&head[4..8]),
            start,
            // The part around it can end before that.
            end: next.min(self.end).max(start),
        }))
    }

    /// The next element of a WebM file.
    fn webm<R: Read + Seek>(&mut self, file: &mut File<R>) -> io::Result<Option<Part>> {
        if !self.step() || self.at >= self.end {
            return Ok(None);
        }
        let head = file.read(self.at, 12)?;
        let Some((name, used)) = varying(&head, true) else {
            return Ok(None);
        };
        let Some((size, more)) = varying(&head[used..], false) else {
            return Ok(None);
        };
        let start = self.at + (used + more) as u64;
        self.at = start.saturating_add(size).min(self.end).max(start);
        Ok(Some(Part {
            name,
            start,
            end: self.at,
        }))
    }
}

/// A number whose first byte tells how long it is. A name keeps the mark for
/// that. A size of only ones is unknown.
fn varying(bytes: &[u8], name: bool) -> Option<(u64, usize)> {
    let first = *bytes.first()?;
    let length = first.leading_zeros() as usize + 1;
    let all = bytes.get(..length).filter(|_| length <= 8)?;
    let ones = u64::MAX >> (64 - 7 * length);
    let value = number(all);
    match value & ones {
        _ if name => Some((value, length)),
        size if size == ones => Some((u64::MAX, length)),
        size => Some((size, length)),
    }
}

const fn tag(name: &[u8; 4]) -> u64 {
    u32::from_be_bytes(*name) as u64
}

fn find<R: Read + Seek>(
    file: &mut File<R>,
    mut parts: Parts,
    path: &[&[u8; 4]],
) -> io::Result<Option<Part>> {
    let mut found = None;
    for name in path {
        loop {
            match parts.mp4(file)? {
                None => return Ok(None),
                Some(part) if part.name == tag(name) => {
                    parts = Parts::inside(&part);
                    found = Some(part);
                    break;
                }
                Some(_) => {}
            }
        }
    }
    Ok(found)
}

fn mp4<R: Read + Seek>(file: &mut File<R>) -> io::Result<Vec<Track>> {
    let mut tracks = vec![];
    let Some(moov) = find(file, Parts::new(0, u64::MAX), &[b"moov"])? else {
        return Ok(tracks);
    };
    let mut all = Parts::inside(&moov);
    while let Some(part) = all.mp4(file)? {
        if part.name != tag(b"trak") {
            continue;
        }
        let Some(media) = find(file, Parts::inside(&part), &[b"mdia"])? else {
            continue;
        };
        let Some(kind) = find(file, Parts::inside(&media), &[b"hdlr"])? else {
            continue;
        };
        if file.read(kind.start + 8, 4)? != b"soun" {
            continue;
        }
        let samples: [&[u8; 4]; 3] = [b"minf", b"stbl", b"stsd"];
        let Some(samples) = find(file, Parts::inside(&media), &samples)? else {
            continue;
        };
        let mut entries = Parts::new(samples.start + 8, samples.end);
        if let Some(entry) = entries.mp4(file)? {
            tracks.extend(mp4_sound(file, &entry)?);
        }
    }
    Ok(tracks)
}

fn mp4_sound<R: Read + Seek>(file: &mut File<R>, entry: &Part) -> io::Result<Option<Track>> {
    let name = (entry.name as u32).to_be_bytes();
    let title = match &name {
        b"mp4a" => None,
        b"Opus" => return Ok(Some(sound("opus", Some("Opus")))),
        b"fLaC" => return Ok(Some(sound("flac", Some("FLAC")))),
        b"ac-3" => Some("AC-3"),
        b"ec-3" => Some("E-AC-3"),
        b"ac-4" => Some("AC-4"),
        b"alac" => Some("ALAC"),
        b"samr" => Some("AMR"),
        b"sawb" => Some("AMR-WB"),
        b"dtsc" | b"dtse" | b"dtsh" | b"dtsl" | b"dtsx" => Some("DTS"),
        b"mha1" | b"mhm1" => Some("MPEG-H 3D Audio"),
        _ => return Ok(None),
    };
    if title.is_some() {
        return Ok(Some(sound(String::from_utf8_lossy(&name), title)));
    }
    let fields = file.read(entry.start, 28)?;
    if fields.len() < 28 {
        return Ok(None);
    }
    // QuickTime has more fields before the boxes inside.
    let more = match number(&fields[8..10]) {
        1 => 16,
        2 => 36,
        _ => 0,
    };
    let mut found = None;
    for start in [entry.start + 28 + more, entry.start + 28] {
        for path in [&[b"esds"][..], &[b"wave", b"esds"]] {
            if found.is_none() {
                found = find(file, Parts::new(start, entry.end), path)?;
            }
        }
    }
    let Some(found) = found else {
        return Ok(None);
    };
    let bytes = file.read(found.start, (found.end - found.start).min(256))?;
    Ok(described(&bytes).and_then(|(kind, detail)| {
        let name = match kind {
            0x40 => {
                let codec = detail.map_or("mp4a.40".into(), |detail| format!("mp4a.40.{detail}"));
                return Some(sound(codec, detail.and_then(mpeg4)));
            }
            0x66..=0x68 => "AAC",
            0x69 | 0x6b => "MP3",
            0xa5 => "AC-3",
            0xa6 => "E-AC-3",
            0xa9..=0xac => "DTS",
            _ => return None,
        };
        Some(sound(format!("mp4a.{kind:X}"), Some(name)))
    }))
}

fn mpeg4(detail: u8) -> Option<&'static str> {
    match detail {
        1..=6 | 17 | 19 | 20 | 23 | 29 | 39 => Some("AAC"),
        32 | 33 => Some("MPEG Audio"),
        34 => Some("MP3"),
        _ => None,
    }
}

/// The kind of sound in an MP4 file, and for MPEG-4 also which one.
fn described(bytes: &[u8]) -> Option<(u8, Option<u8>)> {
    // After the version and flags.
    let mut at = 4;
    let enter = |at: &mut usize, name: u8| {
        if bytes.get(*at) != Some(&name) {
            return None;
        }
        *at += 1;
        for _ in 0..4 {
            let last = bytes.get(*at)? & 0x80 == 0;
            *at += 1;
            if last {
                break;
            }
        }
        Some(())
    };
    enter(&mut at, 3)?;
    let flags = *bytes.get(at + 2)?;
    at += 3;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + usize::from(*bytes.get(at)?);
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    enter(&mut at, 4)?;
    let kind = *bytes.get(at)?;
    at += 13;
    if kind != 0x40 || enter(&mut at, 5).is_none() {
        return Some((kind, None));
    }
    let detail = bytes.get(at).map(|first| match first >> 3 {
        31 => (bytes.get(at + 1)).map_or(31, |next| 32 + ((first & 7) << 3 | next >> 5)),
        detail => detail,
    });
    Some((kind, detail))
}

fn webm<R: Read + Seek>(file: &mut File<R>) -> io::Result<Vec<Track>> {
    const SEGMENT: u64 = 0x18538067;
    const TRACKS: u64 = 0x1654ae6b;
    const CLUSTER: u64 = 0x1f43b675;
    let mut tracks = vec![];
    let mut parts = Parts::new(0, u64::MAX);
    while let Some(part) = parts.webm(file)? {
        match part.name {
            SEGMENT => parts = Parts::inside(&part),
            TRACKS => {
                let mut entries = Parts::inside(&part);
                while let Some(entry) = entries.webm(file)? {
                    if entry.name == 0xae {
                        tracks.extend(webm_track(file, &entry)?);
                    }
                }
                break;
            }
            // The tracks come before the first pictures.
            CLUSTER => break,
            _ => {}
        }
    }
    Ok(tracks)
}

fn webm_track<R: Read + Seek>(file: &mut File<R>, entry: &Part) -> io::Result<Option<Track>> {
    let (mut kind, mut id) = (0, String::new());
    let mut parts = Parts::inside(entry);
    while let Some(part) = parts.webm(file)? {
        let length = part.end - part.start;
        match part.name {
            0x83 => kind = number(&file.read(part.start, length.min(8))?),
            0x86 => {
                let bytes = file.read(part.start, length.min(64))?;
                id = String::from_utf8_lossy(&bytes)
                    .trim_end_matches('\0')
                    .into();
            }
            _ => {}
        }
    }
    let (video, codec, name) = match id.as_str() {
        "V_VP8" => (true, "vp8", "VP8"),
        "V_VP9" => (true, "vp9", "VP9"),
        // The usual profile, as the file does not tell it here.
        "V_AV1" => (true, "av01.0.08M.08", "AV1"),
        "A_OPUS" => (false, "opus", "Opus"),
        "A_VORBIS" => (false, "vorbis", "Vorbis"),
        "A_FLAC" => (false, "flac", "FLAC"),
        id if id == "A_AAC" || id.starts_with("A_AAC/") => (false, "mp4a.40.2", "AAC"),
        "A_MPEG/L3" => (false, "mp3", "MP3"),
        "A_AC3" => (false, "ac-3", "AC-3"),
        "A_EAC3" => (false, "ec-3", "E-AC-3"),
        "A_DTS" => (false, "dtsc", "DTS"),
        "A_TRUEHD" => (false, "mlpa", "Dolby TrueHD"),
        "A_ALAC" => (false, "alac", "ALAC"),
        _ => return Ok(None),
    };
    let same = kind == if video { 1 } else { 2 };
    Ok(same.then(|| Track {
        video,
        codec: codec.into(),
        name: Some(name),
    }))
}

fn ogg<R: Read + Seek>(file: &mut File<R>) -> io::Result<Vec<Track>> {
    let (mut tracks, mut at) = (vec![], 0);
    for _ in 0..MAX_PARTS {
        let head = file.read(at, 27)?;
        // The first page of each stream has a mark and names the codec.
        if head.len() < 27 || !head.starts_with(b"OggS") || head[5] & 2 == 0 {
            break;
        }
        let count = u64::from(head[26]);
        let sizes = file.read(at + 27, count)?;
        let start = at + 27 + count;
        let packet = file.read(start, 8)?;
        for (mark, codec, name) in [
            (&b"OpusHead"[..], "opus", "Opus"),
            (b"\x01vorbis", "vorbis", "Vorbis"),
            (b"\x7fFLAC", "flac", "FLAC"),
            (b"Speex   ", "speex", "Speex"),
        ] {
            if packet.starts_with(mark) {
                tracks.push(sound(codec, Some(name)));
            }
        }
        at = start + sizes.iter().map(|size| u64::from(*size)).sum::<u64>();
    }
    Ok(tracks)
}

/// Only sound that no browser plays.
fn wav<R: Read + Seek>(file: &mut File<R>) -> io::Result<Vec<Track>> {
    let little = |bytes: &[u8]| (bytes.iter().rev()).fold(0u64, |all, b| all << 8 | u64::from(*b));
    let mut at = 12;
    for _ in 0..MAX_PARTS {
        let head = file.read(at, 8)?;
        if head.len() < 8 {
            break;
        }
        let size = little(&head[4..]);
        if &head[..4] != b"fmt " {
            at += 8 + size + size % 2;
            continue;
        }
        let format = file.read(at + 8, size.min(26))?;
        if format.len() < 2 {
            break;
        }
        let mut kind = little(&format[..2]);
        if kind == 0xfffe && format.len() >= 26 {
            kind = little(&format[24..]);
        }
        let name = match kind {
            // PCM, floating point, A-law, µ-law and MP3.
            1 | 3 | 6 | 7 | 0x55 => return Ok(vec![]),
            0x2 => Some("Microsoft ADPCM"),
            0x11 => Some("IMA ADPCM"),
            0x31 => Some("GSM 6.10"),
            0x50 => Some("MPEG Audio"),
            0xff | 0x1610 => Some("AAC"),
            0x160..=0x163 => Some("Windows Media Audio"),
            0x2000 => Some("AC-3"),
            0x2001 => Some("DTS"),
            _ => None,
        };
        return Ok(vec![sound(kind.to_string(), name)]);
    }
    Ok(vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn boxed(name: &[u8; 4], contents: &[&[u8]]) -> Vec<u8> {
        let contents = contents.concat();
        let size = contents.len() as u32 + 8;
        [&size.to_be_bytes()[..], name, &contents].concat()
    }

    fn track(kind: &[u8; 4], entry: &[u8]) -> Vec<u8> {
        let head = boxed(b"hdlr", &[&[0; 8], kind, &[0; 12]]);
        let samples = boxed(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1], entry]);
        let table = boxed(b"minf", &[&boxed(b"stbl", &[&samples])]);
        boxed(b"trak", &[&boxed(b"mdia", &[&head, &table])])
    }

    fn esds(config: &[u8]) -> Vec<u8> {
        let size = config.len() as u8;
        let bytes = [
            &[0, 0, 0, 0, 3, 0x80, 0x80, 0x80, 25, 0, 1, 0, 4, 0x80, 17][..],
            &[0x40],
        ];
        boxed(b"esds", &[&bytes.concat(), &[0; 12], &[5, size], config])
    }

    fn element(id: &[u8], contents: &[u8]) -> Vec<u8> {
        let size = 0x4000 | contents.len() as u16;
        [id, &size.to_be_bytes(), contents].concat()
    }

    fn wav(format: &[u8]) -> Vec<u8> {
        let size = (format.len() as u32).to_le_bytes();
        [&b"RIFF\0\0\0\0WAVEfmt "[..], &size, format, b"data"].concat()
    }

    fn tracks(bytes: &[u8]) -> Vec<(String, Option<&'static str>)> {
        let info = read(Cursor::new(bytes)).unwrap();
        (info.tracks.into_iter())
            .map(|track| (track.codec, track.name))
            .collect()
    }

    fn one(codec: &str, name: &'static str) -> Vec<(String, Option<&'static str>)> {
        vec![(codec.into(), Some(name))]
    }

    #[test]
    fn mp4_files_name_their_sound() {
        let start = boxed(b"ftyp", &[b"isom", &[0; 4]]);
        let picture = track(b"vide", &boxed(b"avc1", &[&[0; 78]]));
        let whole = |sound: &[u8]| {
            let long = boxed(b"mdat", &[&vec![0; 100_000]]);
            let moov = boxed(b"moov", &[&boxed(b"mvhd", &[&[0; 100]]), &picture, sound]);
            [start.clone(), long, moov].concat()
        };
        let mp4a = |fields: &[u8], esds: &[u8]| track(b"soun", &boxed(b"mp4a", &[fields, esds]));
        let aac = whole(&mp4a(&[0; 28], &esds(&[0x12, 0x10])));
        assert_eq!(tracks(&aac), one("mp4a.40.2", "AAC"));
        assert_eq!(read(Cursor::new(&aac)).unwrap().container, "mp4");
        // Lossless sound that has no common name.
        let als = whole(&mp4a(&[0; 28], &esds(&[0xf8, 0x80])));
        assert_eq!(tracks(&als), [("mp4a.40.36".into(), None)]);
        // QuickTime has more fields and one more level.
        let mut fields = [0; 44];
        fields[9] = 1;
        let nested = boxed(b"wave", &[&esds(&[0x12, 0x10])]);
        assert_eq!(
            tracks(&whole(&mp4a(&fields, &nested))),
            one("mp4a.40.2", "AAC")
        );
        let other = whole(&track(b"soun", &boxed(b"ac-3", &[&[0; 28]])));
        assert_eq!(tracks(&other), one("ac-3", "AC-3"));
        assert_eq!(tracks(&whole(&[])), []);
        for length in 12..aac.len().min(200) {
            assert!(read(Cursor::new(&aac[..length])).is_some());
        }
        for length in 100_100..aac.len() {
            read(Cursor::new(&aac[..length]));
        }
    }

    #[test]
    fn webm_files_name_sound_and_pictures() {
        let entry = |kind: u8, id: &str| {
            let contents = [element(&[0x83], &[kind]), element(&[0x86], id.as_bytes())];
            element(&[0xae], &contents.concat())
        };
        let entries = [
            entry(1, "V_VP9"),
            entry(2, "A_OPUS"),
            entry(2, "A_AAC/MPEG4/LC"),
            entry(17, "V_VP8"),
        ];
        let inside = [
            element(&[0xec], &[0; 300]),
            element(&[0x16, 0x54, 0xae, 0x6b], &entries.concat()),
        ];
        // The size of the segment is unknown.
        let segment = [&[0x18, 0x53, 0x80, 0x67, 0xff][..], &inside.concat()].concat();
        let file = [element(&[0x1a, 0x45, 0xdf, 0xa3], &[0; 20]), segment].concat();
        let info = read(Cursor::new(&file)).unwrap();
        assert_eq!(info.container, "webm");
        let videos: Vec<_> = info.tracks.iter().map(|track| track.video).collect();
        assert_eq!(videos, [true, false, false]);
        let codecs: Vec<_> = info.tracks.iter().map(|track| &*track.codec).collect();
        assert_eq!(codecs, ["vp9", "opus", "mp4a.40.2"]);
        for length in 0..file.len() {
            read(Cursor::new(&file[..length]));
        }
    }

    #[test]
    fn ogg_and_wav_files_name_their_sound() {
        let page = |packet: &[u8]| {
            let head = [&b"OggS\0\x02"[..], &[0; 20], &[1, packet.len() as u8]];
            [&head.concat(), packet].concat()
        };
        let speex = [&page(b"Speex   and more")[..], b"OggS", &[0; 23]].concat();
        assert_eq!(tracks(&speex), one("speex", "Speex"));
        let both = [page(b"\x01vorbis."), page(b"OpusHead")].concat();
        assert_eq!(tracks(&both).len(), 2);

        assert_eq!(tracks(&wav(&[0x11, 0, 1, 0])), one("17", "IMA ADPCM"));
        assert_eq!(tracks(&wav(&[0x99, 0x99])), [("39321".into(), None)]);
        assert_eq!(tracks(&wav(&[1, 0, 1, 0])), []);
        // Another kind is named further on.
        let mut long = [0; 40];
        (long[0], long[1], long[24]) = (0xfe, 0xff, 3);
        assert_eq!(tracks(&wav(&long)), []);
        assert!(read(Cursor::new(b"This is a text.")).is_none());
        assert!(read(Cursor::new(b"RIFF")).is_none());
    }

    #[test]
    fn only_a_part_of_a_file_is_read() {
        // Many boxes that are far from each other.
        let mut file = boxed(b"ftyp", &[b"isom"]);
        for _ in 0..40 {
            file.extend(boxed(b"free", &[&vec![0; CHUNK as usize]]));
        }
        file.extend(boxed(b"moov", &[]));
        assert!(read(Cursor::new(&file)).is_none());
        // A part that is longer than the one around it.
        let inside = [&[0, 0, 0, 1][..], b"mdia", &[0, 0, 0, 0, 0, 0, 0, 9]].concat();
        for length in 8..inside.len() {
            let track = boxed(b"trak", &[&inside[..length]]);
            let file = [
                boxed(b"ftyp", &[&[0; 8]]),
                boxed(b"moov", &[&track]),
                vec![0; 40],
            ];
            assert_eq!(tracks(&file.concat()), []);
        }
        // Sizes that lead nowhere.
        let file = [&[0xff; 4][..], b"moov", &[0xff; 40]].concat();
        assert_eq!(tracks(&file), []);
    }
}
