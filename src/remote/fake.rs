//! An extension or another computer for tests, with its files in memory.
use super::link::{Ear, Link};
use crate::host;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::{Arc, Mutex},
    thread,
};

/// The address of each file with its bytes. Folders have none.
type Files = BTreeMap<String, Option<Vec<u8>>>;

pub struct Fake {
    pub files: Arc<Mutex<Files>>,
    /// Each question with the address that it is about.
    pub asked: Arc<Mutex<Vec<String>>>,
    _link: Arc<Link>,
}

struct Answers {
    line: Vec<u8>,
    files: Arc<Mutex<Files>>,
    asked: Arc<Mutex<Vec<String>>>,
    ear: Ear,
}

impl Fake {
    /// Every name that ends with a slash is a folder.
    pub fn new(scheme: &str, files: &[(&str, &str)]) -> Self {
        let (sender, input) = host::queue::channel(|| {});
        let (link, ear, _) = Link::provide(scheme, sender);
        Self::with(&format!("{scheme}:"), files, link, ear, input)
    }

    /// The same as another computer.
    pub fn computer(authority: &str, files: &[(&str, &str)]) -> Self {
        let (sender, input) = host::queue::channel(|| {});
        let (link, ear, _) = Link::pretend(authority, sender);
        Self::with("", files, link, ear, input)
    }

    fn with(
        start: &str,
        files: &[(&str, &str)],
        _link: Arc<Link>,
        ear: Ear,
        input: host::queue::Input,
    ) -> Self {
        let entry = |(path, text): &(&str, &str)| match path.strip_suffix('/') {
            Some(folder) => (format!("{start}{folder}"), None),
            None => (format!("{start}{path}"), Some(text.as_bytes().to_vec())),
        };
        let files = Arc::new(Mutex::new(files.iter().map(entry).collect()));
        let asked = Arc::default();
        let mut answers = Answers {
            line: vec![],
            files: Arc::clone(&files),
            asked: Arc::clone(&asked),
            ear,
        };
        thread::spawn(move || input.write_to(&mut answers));
        Self {
            files,
            asked,
            _link,
        }
    }

    /// The addresses without the scheme, with the texts.
    pub fn all(&self) -> Vec<(String, Option<String>)> {
        let files = self.files.lock().unwrap();
        let text = |bytes: &Vec<u8>| String::from_utf8(bytes.clone()).unwrap();
        let entry = |(uri, bytes): (&String, &Option<Vec<u8>>)| {
            let path = uri.split_once(':').map_or(&**uri, |(_, path)| path);
            (path.to_owned(), bytes.as_ref().map(text))
        };
        files.iter().map(entry).collect()
    }
}

fn below(name: &str, folder: &str) -> bool {
    name == folder || name.starts_with(&format!("{}/", folder.trim_end_matches('/')))
}

impl Answers {
    fn answer(&self, ask: &Value, content: Vec<u8>) -> Result<(Value, Vec<u8>), &'static str> {
        let path = ask["path"].as_str().unwrap().to_owned();
        let what = ask["type"].as_str().unwrap();
        self.asked.lock().unwrap().push(format!("{what} {path}"));
        let mut files = self.files.lock().unwrap();
        let found = files.get(&path).cloned();
        let stat = |bytes: &Option<Vec<u8>>| {
            let kind = if bytes.is_some() { 1 } else { 2 };
            json!({"type": kind, "mtime": 1, "size": bytes.as_ref().map_or(0, Vec::len)})
        };
        let made = match what {
            "write" => Some(content),
            _ => None,
        };
        Ok(match what {
            "stat" => (stat(&found.ok_or("EntryNotFound")?), vec![]),
            "read" => {
                let found = found.ok_or("EntryNotFound")?;
                let bytes = found.clone().unwrap_or_default();
                let fits = bytes.len() as u64 <= ask["limit"].as_u64().unwrap();
                (stat(&found), if fits { bytes } else { vec![] })
            }
            "part" => {
                let found = found.ok_or("EntryNotFound")?;
                let bytes = found.as_ref().ok_or("EntryIsADirectory")?;
                let (at, count) = (ask["at"].as_i64().unwrap(), ask["count"].as_u64().unwrap());
                let start = match at {
                    ..0 => bytes.len().saturating_sub(at.unsigned_abs() as usize),
                    _ => bytes.len().min(at as usize),
                };
                let part = bytes[start..].iter().take(count as usize);
                (stat(&found), part.copied().collect())
            }
            "list" => {
                let inside = files.iter().filter_map(|(name, bytes)| {
                    let name = name.strip_prefix(&*path)?.trim_start_matches('/');
                    let kind = if bytes.is_some() { 1 } else { 2 };
                    (!name.is_empty() && !name.contains('/')).then(|| json!([name, kind]))
                });
                (inside.collect(), vec![])
            }
            "write" | "mkdir" => {
                if found.is_some() && (what == "mkdir" || ask["fresh"] == true) {
                    return Err("EntryExists");
                }
                let answer = stat(&made);
                files.insert(path, made);
                (answer, vec![])
            }
            "delete" => {
                files.retain(|name, _| !below(name, &path));
                (json!({}), vec![])
            }
            "rename" | "copy" => {
                let to = ask["to"].as_str().unwrap().to_owned();
                if files.contains_key(&to) && ask["overwrite"] != true {
                    return Err("EntryExists");
                }
                files.retain(|name, _| !below(name, &to));
                let old: Vec<_> = (files.iter().filter(|(name, _)| below(name, &path)))
                    .map(|(name, bytes)| (name.clone(), bytes.clone()))
                    .collect();
                for (name, bytes) in old {
                    files.insert(name.replacen(&path, &to, 1), bytes);
                    if what == "rename" {
                        files.remove(&name);
                    }
                }
                (json!({}), vec![])
            }
            _ => return Err("Unknown"),
        })
    }
}

impl Write for Answers {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        use base64::prelude::*;
        self.line.extend(bytes);
        while let Some(end) = self.line.iter().position(|&byte| byte == b'\n') {
            let line: Vec<_> = self.line.drain(..=end).collect();
            let message: Value = serde_json::from_slice(&line)?;
            let content = message["content"].as_str().unwrap_or_default();
            let content = BASE64_STANDARD.decode(content).unwrap();
            let id = &message["ask"]["id"];
            match self.answer(&message["ask"], content) {
                Ok((value, bytes)) => {
                    let line =
                        json!({"type": "answer", "id": id, "value": value, "bytes": bytes.len()});
                    self.ear.hear(&line, &bytes);
                }
                Err(code) => {
                    let error = json!({"code": code, "text": code});
                    let line = json!({"type": "answer", "id": id, "error": error});
                    self.ear.hear(&line, &[]);
                }
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
