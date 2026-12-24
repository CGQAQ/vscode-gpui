//! JSON files of the app. A file without a buffer is read and written letter
//! by letter, and each letter is a call of the system.
use serde::{Serialize, de::DeserializeOwned};
use std::io::{self, BufReader, BufWriter, Read, Write};

pub fn read<T: DeserializeOwned>(file: impl Read) -> serde_json::Result<T> {
    serde_json::from_reader(BufReader::new(file))
}

pub fn write(file: impl Write, value: &(impl Serialize + ?Sized)) -> io::Result<()> {
    let mut out = BufWriter::new(file);
    serde_json::to_writer(&mut out, value)?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts how often something is read or written.
    #[derive(Default)]
    struct Counted(Vec<u8>, usize);

    impl Write for Counted {
        fn write(&mut self, part: &[u8]) -> io::Result<usize> {
            self.1 += 1;
            self.0.write(part)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Read for Counted {
        fn read(&mut self, part: &mut [u8]) -> io::Result<usize> {
            self.1 += 1;
            let size = part.len().min(self.0.len());
            part[..size].copy_from_slice(&self.0[..size]);
            self.0.drain(..size);
            Ok(size)
        }
    }

    #[test]
    fn many_entries_need_few_calls() {
        let entries: Vec<String> = (0..100).map(|n| format!("C:\\files\\{n}.ts")).collect();
        let mut file = Counted::default();
        write(&mut file, &entries).unwrap();
        assert_eq!(file.1, 1);
        file.1 = 0;
        assert_eq!(read::<Vec<String>>(&mut file).unwrap(), entries);
        assert!(file.1 <= 2, "{}", file.1);
    }

    #[test]
    fn a_full_disk_is_an_error() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let error = write(Full, &[1, 2]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    }
}
