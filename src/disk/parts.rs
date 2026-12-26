//! Parts of files. Players of sound and video only need what they show, and a
//! large file of another computer can cross the connection bit by bit.
use super::*;
use std::io::{Read, Seek, SeekFrom};

/// So much of a file elsewhere comes at once, unless somebody wants more.
const PART: u64 = 256 * 1024;

pub trait Bytes: Read + Seek + Send {}
impl<T: Read + Seek + Send> Bytes for T {}

/// At most `count` bytes of a file elsewhere, and what all of it is like now. A
/// place below zero counts from the end. Only a thread that may wait can ask.
pub fn part(path: &Path, at: i64, count: u64) -> io::Result<(Meta, Vec<u8>)> {
    may_wait()?;
    let answer = wait(ask(path, "part", json!({"at": at, "count": count}), None))?;
    let meta = Meta::there(&answer.value).ok_or_else(unreadable)?;
    Ok((meta, answer.bytes))
}

/// A file that is read where somebody looks, on this computer or elsewhere.
pub fn open(path: &Path) -> io::Result<(Meta, Box<dyn Bytes>)> {
    if !remote::is(path) {
        let file = fs::File::open(path)?;
        return Ok((Meta::new(&file.metadata()?), Box::new(file)));
    }
    let (meta, bytes) = part(path, 0, PART)?;
    let file = Far {
        path: path.to_owned(),
        meta: meta.clone(),
        at: 0,
        start: 0,
        bytes,
    };
    Ok((meta, Box::new(file)))
}

struct Far {
    path: PathBuf,
    meta: Meta,
    at: u64,
    /// The part that is here begins at this place.
    start: u64,
    bytes: Vec<u8>,
}

impl Far {
    /// Not every extension has times that mean something.
    fn is_same(&self, now: &Meta) -> bool {
        self.meta.len == now.len
            && (remote::authority(&self.path).is_none() || self.meta.modified == now.modified)
    }
}

impl Read for Far {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.meta.len || into.is_empty() {
            return Ok(0);
        }
        let here = self.start..self.start + self.bytes.len() as u64;
        if !here.contains(&self.at) {
            let count = PART.max(into.len() as u64);
            let (now, bytes) = part(&self.path, self.at as i64, count)?;
            if !self.is_same(&now) {
                return Err(io::Error::other("The file changed while it was read"));
            }
            (self.start, self.bytes) = (self.at, bytes);
        }
        let found = &self.bytes[(self.at - self.start) as usize..];
        let count = found.len().min(into.len());
        into[..count].copy_from_slice(&found[..count]);
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for Far {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (from, by) = match to {
            SeekFrom::Start(at) => (at, 0),
            SeekFrom::End(by) => (self.meta.len, by),
            SeekFrom::Current(by) => (self.at, by),
        };
        self.at = (from.checked_add_signed(by)).ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{fake::Fake, provided};

    #[test]
    fn a_file_elsewhere_comes_bit_by_bit() {
        let long: String = ('a'..='z').cycle().take(PART as usize + 100).collect();
        let fake = Fake::new("parts", &[("/", ""), ("/a.txt", &long), ("/no", "")]);
        let path = provided::folder("parts:/a.txt").unwrap();
        assert_eq!(
            part(&path, -3, 2).unwrap().1,
            &long.as_bytes()[long.len() - 3..][..2]
        );
        assert_eq!(part(&path, 5, 1).unwrap().1, b"f");
        assert!(part(&path, PART as i64 * 2, 5).unwrap().1.is_empty());
        let (meta, mut file) = open(&path).unwrap();
        assert_eq!(meta.len, long.len() as u64);
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, long);
        let asked = fake.asked.lock().unwrap().len();
        assert_eq!(file.seek(SeekFrom::End(-10)).unwrap(), PART + 90);
        let mut end = [0; 20];
        assert_eq!(file.read(&mut end).unwrap(), 10);
        assert_eq!(file.read(&mut end).unwrap(), 0);
        assert_eq!(&end[..10], &long.as_bytes()[long.len() - 10..]);
        // That was here already.
        assert_eq!(fake.asked.lock().unwrap().len(), asked);
        assert!(file.seek(SeekFrom::Current(-(PART as i64) * 3)).is_err());
        assert!(open(&provided::folder("parts:/none").unwrap()).is_err());
        assert!(open(&provided::folder("parts:/").unwrap()).is_err());

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.txt");
        fs::write(&path, "abc").unwrap();
        let (meta, mut file) = open(&path).unwrap();
        text.clear();
        file.read_to_string(&mut text).unwrap();
        assert_eq!((meta.len, &*text), (3, "abc"));
    }
}
