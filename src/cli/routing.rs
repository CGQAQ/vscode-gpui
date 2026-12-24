//! Explicit, same-user local text opens. Each listening window owns a fresh
//! IPC endpoint. There is no command-line forwarding, file marker, shell or HTTP API.
//! Once a request is transmitted the sender must never retry or launch another
//! workbench, including after timeout or a lost acknowledgement.
use super::{Launch, StartupEditor};
use crate::{
    document::Pos,
    workspace::{self, Project},
};
use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as transport;
#[cfg(windows)]
mod win;
pub(super) use transport::Stream;
pub(super) use transport::door;
pub(crate) use transport::{Registration, forward};
#[cfg(windows)]
use win as transport;
#[cfg(windows)]
pub(crate) use win::{open_local, resolve_local};

#[cfg(test)]
mod tests;

const MAX_FRAME: usize = 64 * 1024;
const DEADLINE: Duration = Duration::from_secs(5);
const ACK: u8 = b'A';
const DONE: u8 = b'D';
const VERSION: u8 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u8,
    disabled: bool,
    wait: bool,
    scope: String,
    files: Vec<Target>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    pub path: PathBuf,
    pub position: Option<Pos>,
    stamp: Identity,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Identity {
    device: u64,
    inode: u64,
    length: u64,
    modified: (i64, i64),
}

impl Identity {
    fn read(path: &Path) -> Result<Self> {
        // On Windows reject network, device and alternate-stream paths
        // before canonicalization can touch them.
        #[cfg(windows)]
        let file = open_local(path)?;
        #[cfg(unix)]
        ensure!(
            path.is_absolute()
                && path
                    .to_str()
                    .is_some_and(|s| !s.chars().any(char::is_control))
                && workspace::canonicalize(path)? == path,
            "Expected a canonical local file path"
        );
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(unix)]
        let meta = path.symlink_metadata()?;
        #[cfg(windows)]
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= crate::document::MOST as u64,
            "Reuse requires regular text files no larger than 50 MiB"
        );
        #[cfg(windows)]
        return win::identity(&file, meta.len());
        #[cfg(unix)]
        Ok(Self {
            device: meta.dev(),
            inode: meta.ino(),
            length: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        })
    }
}

impl Target {
    pub(crate) fn current(&self) -> Result<()> {
        ensure!(
            Identity::read(&self.path)? == self.stamp,
            "File changed while routing"
        );
        Ok(())
    }
}

impl Request {
    fn new(launch: &Launch, wait: bool, scope: String) -> Result<Self> {
        ensure!(
            launch.extensions.is_empty(),
            "Cannot forward extension selections"
        );
        ensure!(
            (1..=16).contains(&launch.files.len()),
            "Expected 1 to 16 files"
        );
        let mut files = Vec::new();
        for editor in &launch.files {
            let StartupEditor::File(path, position) = editor else {
                bail!("Expected text files")
            };
            files.push(Target {
                path: path.clone(),
                position: *position,
                stamp: Identity::read(path)?,
            });
        }
        let request = Self {
            version: VERSION,
            disabled: launch.disable_extensions,
            wait,
            scope,
            files,
        };
        request.validate()?;
        Ok(request)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == VERSION && (1..=16).contains(&self.files.len()),
            "Expected 1 to 16 files"
        );
        let mut size = 0u64;
        for target in &self.files {
            size = size
                .checked_add(target.stamp.length)
                .context("Invalid file size")?;
            ensure!(
                size <= 2 * crate::document::MOST as u64,
                "Reuse accepts up to 100 MiB per invocation"
            );
            if let Some(p) = target.position {
                ensure!(
                    p.line < u32::MAX as usize && p.character < u32::MAX as usize,
                    "Invalid file position"
                );
            }
        }
        Ok(())
    }
}

// Names disclose neither folder names nor file contents. The server compares
// the live workspace identity again after queueing (including replaced roots).
fn scope(project: &Project) -> String {
    let mut id = Sha256::new();
    if let Some(file) = &project.file {
        id.update(file.as_os_str().as_encoded_bytes());
    }
    for folder in &project.folders {
        id.update([0]);
        id.update(folder.path.as_os_str().as_encoded_bytes());
        id.update([0]);
        id.update(folder.name.as_bytes());
    }
    format!("{:x}", id.finalize())[..24].to_owned()
}

fn candidates(launch: &Launch, explicit: bool) -> Result<Vec<String>> {
    if explicit {
        ensure!(
            launch
                .files
                .iter()
                .all(|f| launch.project.folder(f.path()).is_some()),
            "All files must belong to the requested workspace"
        );
        return Ok(vec![scope(&launch.project)]);
    }
    let first = launch.files.first().context("Missing file")?;
    Ok(first
        .path()
        .ancestors()
        .skip(1)
        .filter(|root| launch.files.iter().all(|f| f.path().starts_with(root)))
        .map(|path| scope(&Project::single(path.to_owned())))
        .collect())
}

fn profile_key(project: &Project) -> Result<String> {
    let profile = project.profile()?;
    let data = profile
        .parent()
        .and_then(Path::parent)
        .context("Missing data profile")?;
    let data = workspace::canonicalize(data)
        .or_else(|_| std::path::absolute(data).map(workspace::normalize))?;
    let digest = format!("{:x}", Sha256::digest(data.as_os_str().as_encoded_bytes()));
    Ok(digest)
}

fn endpoint(project: &Project, disabled: bool) -> Result<String> {
    let nonce = ring::rand::generate::<[u8; 8]>(&ring::rand::SystemRandom::new())
        .map_err(|_| anyhow::anyhow!("Could not create window endpoint"))?
        .expose();
    let mode = if disabled { "off" } else { "on" };
    let nonce = format!("{:016x}", u64::from_be_bytes(nonce));
    #[cfg(unix)]
    let id = scope(project);
    #[cfg(windows)]
    let id = address_tag(&scope(project), &nonce);
    Ok(format!("{id}.{mode}.{nonce}"))
}

// The Windows pipe namespace is enumerable. Salt the workspace tag per
// listener so reopening a workspace does not advertise a stable identifier.
#[cfg(any(windows, test))]
fn address_tag(scope: &str, nonce: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{scope}.{nonce}")))[..24].to_owned()
}

// Only accept the exact address format produced by our listener. Do not
// construct an OS path from an arbitrary entry in the named pipe namespace.
#[cfg(any(windows, test))]
fn parse_endpoint(
    entry: &str,
    prefix: &str,
    scopes: &[String],
    disabled: bool,
) -> Option<(usize, bool, std::cmp::Reverse<u128>, String)> {
    let name = entry.strip_suffix(".visible")?;
    let [id, mode, nonce, stamp]: [&str; 4] = name
        .strip_prefix(prefix)?
        .split('.')
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    let off = match mode {
        "on" => false,
        "off" => true,
        _ => return None,
    };
    if nonce.len() != 16
        || stamp.len() != 32
        || !nonce
            .bytes()
            .chain(stamp.bytes())
            .all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let rank = scopes
        .iter()
        .position(|scope| address_tag(scope, nonce) == id)?;
    Some((
        rank,
        disabled != off,
        std::cmp::Reverse(u128::from_str_radix(stamp, 16).ok()?),
        name.to_owned(),
    ))
}

pub(crate) enum Forward {
    Handled,
    Start(File),
}

fn transmit(mut stream: Stream, request: &Request) -> Result<Forward> {
    transport::prepare_client(&stream)?;
    let bytes = serde_json::to_vec(request)?;
    ensure!(bytes.len() <= MAX_FRAME, "File request too large");
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(&bytes)?;
    let answer = transport::read_reply(&mut stream, false)
        .context("The recipient did not acknowledge the file request")?;
    ensure!(
        answer == ACK,
        "The recipient declined the file request. Check workspace, files, and extension options."
    );
    let answer = transport::read_reply(&mut stream, request.wait)
        .context("The recipient closed before completing the file request")?;
    ensure!(answer == DONE, "The file request was cancelled");
    Ok(Forward::Handled)
}

fn read_request(mut read: impl FnMut(&mut [u8]) -> Result<()>) -> Result<Request> {
    let mut size = [0; 4];
    read(&mut size)?;
    let size = u32::from_be_bytes(size) as usize;
    ensure!(size <= MAX_FRAME, "Invalid request size");
    let mut bytes = vec![0; size];
    read(&mut bytes)?;
    let request: Request = serde_json::from_slice(&bytes)?;
    request.validate()?;

    Ok(request)
}

pub(crate) struct Call {
    request: Request,
    reply: Reply,
    expires: Instant,
}

impl Call {
    fn receive(mut stream: Stream) -> Result<Self> {
        let expires = Instant::now() + DEADLINE;
        let request = transport::receive(&mut stream, expires)?;
        Ok(Self {
            request,
            reply: Reply(Some(stream)),
            expires,
        })
    }

    pub(crate) fn targets(&self, project: &Project, disabled: bool) -> Result<&[Target]> {
        ensure!(
            self.request.scope == scope(project) && disabled == self.request.disabled,
            "Workspace or extension options changed"
        );
        for file in &self.request.files {
            ensure!(
                project.folder(&file.path).is_some(),
                "File is outside the workspace"
            );
            file.current()?;
        }
        Ok(&self.request.files)
    }

    pub(crate) fn claim(mut self) -> Result<(Reply, bool)> {
        ensure!(
            Instant::now() < self.expires && !self.reply.cancelled(),
            "Request cancelled or expired"
        );
        self.reply.0.as_mut().unwrap().write_all(&[ACK])?;
        Ok((self.reply, self.request.wait))
    }
}

pub(crate) struct Reply(Option<Stream>);

impl Reply {
    pub(crate) fn cancelled(&self) -> bool {
        // The entire request has been read. A zero-length read means a
        // cancelled client; extra payload is never another command.
        transport::cancelled(self.0.as_ref().unwrap())
    }

    pub(crate) fn complete(mut self) {
        if let Some(mut stream) = self.0.take() {
            let _ = stream.write_all(&[DONE]);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(stream) = &mut self.0 {
            let _ = stream.write_all(b"X");
        }
    }
}
