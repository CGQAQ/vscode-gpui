//! A small server on this computer that stands in for GitHub in checks.
use super::{SUMS, package_name};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead as _, BufReader, Result, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

/// What the server has.
pub struct Shelf {
    /// Nothing for a repository without public releases.
    pub version: Option<String>,
    pub notes: String,
    pub package: Vec<u8>,
    /// Another answer than the usual one, for every address.
    pub status: Option<u16>,
    /// What `SHA256SUMS.txt` says about the package instead of the truth.
    pub sum: Option<String>,
    /// The connection breaks after so many bytes.
    pub breaks: Option<usize>,
    /// The download stops in the middle for as long as this is set.
    pub waits: bool,
    /// Where the package is, if it isn't on this server.
    pub elsewhere: Option<String>,
    /// The addresses that somebody asked for.
    pub asked: Vec<String>,
}

pub struct Fake {
    pub port: u16,
    shelf: Arc<Mutex<Shelf>>,
}

impl Fake {
    pub fn start(version: Option<&str>) -> Result<Self> {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = server.local_addr()?.port();
        let shelf = Arc::new(Mutex::new(Shelf {
            version: version.map(Into::into),
            notes: "### Changed\r\n\r\n- A **new** version.\r\n".into(),
            package: (0..300_000u32).map(|ix| (ix % 251) as u8).collect(),
            status: None,
            sum: None,
            breaks: None,
            waits: false,
            elsewhere: None,
            asked: vec![],
        }));
        let shared = shelf.clone();
        std::thread::spawn(move || {
            for stream in server.incoming().flatten() {
                let shelf = shared.clone();
                std::thread::spawn(move || {
                    let _ = answer(stream, port, &shelf);
                });
            }
        });
        Ok(Self { port, shelf })
    }

    pub fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().unwrap()
    }
}

fn head(status: u16, length: usize, more: &str) -> String {
    format!("HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n{more}\r\n")
}

fn answer(mut stream: TcpStream, port: u16, shelf: &Mutex<Shelf>) -> Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let first = lines.next().transpose()?.unwrap_or_default();
    let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
    // A request is over with an empty line.
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    let (status, body, more, breaks) = {
        let mut shelf = shelf.lock().unwrap();
        shelf.asked.push(path.clone());
        let base = format!("http://127.0.0.1:{port}");
        let version = shelf.version.clone();
        match (shelf.status, version, path.as_str()) {
            (Some(status), ..) => (status, vec![], String::new(), None),
            (_, Some(version), "/latest") => {
                let name = package_name(&version.parse().unwrap());
                let package = name.map(|name| {
                    serde_json::json!({ "name": name, "size": shelf.package.len(),
                        "browser_download_url": format!("{base}/package") })
                });
                let sums = serde_json::json!({ "name": SUMS, "size": 1,
                    "browser_download_url": format!("{base}/sums") });
                let body = serde_json::json!({
                    "tag_name": format!("v{version}"),
                    "html_url": format!("{}/tag/v{version}", super::LIST),
                    "body": shelf.notes,
                    "published_at": "2026-10-09T08:07:06Z",
                    "assets": package.into_iter().chain([sums]).collect::<Vec<_>>(),
                });
                (200, body.to_string().into_bytes(), String::new(), None)
            }
            (_, Some(version), "/sums") => {
                let sum = format!("{:x}", Sha256::digest(&shelf.package));
                let sum = shelf.sum.clone().unwrap_or(sum);
                let name = package_name(&version.parse().unwrap()).unwrap_or_default();
                let list = format!("{}  README.md\n{sum}  {name}\n", "0".repeat(64));
                (200, list.into_bytes(), String::new(), None)
            }
            (_, Some(_), "/package") => {
                let to = shelf.elsewhere.clone().unwrap_or("/storage".into());
                (302, vec![], format!("Location: {to}\r\n"), None)
            }
            (_, Some(_), "/storage") => (200, shelf.package.clone(), String::new(), shelf.breaks),
            _ => (404, vec![], String::new(), None),
        }
    };
    stream.write_all(head(status, body.len(), &more).as_bytes())?;
    if path == "/storage" {
        let (start, rest) = body.split_at(body.len() / 2);
        if let Some(count) = breaks {
            return stream.write_all(&start[..count.min(start.len())]);
        }
        stream.write_all(start)?;
        stream.flush()?;
        while shelf.lock().unwrap().waits {
            std::thread::sleep(Duration::from_millis(10));
        }
        return stream.write_all(rest);
    }
    stream.write_all(&body)
}
