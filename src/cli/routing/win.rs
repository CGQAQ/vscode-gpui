//! Windows byte-mode named pipes. Discovery, the first-window guard and
//! replies all live in the kernel. No address files survive a process crash.
use super::*;
pub(in crate::cli) mod door;
use std::{
    io::{self, Read},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Component, Prefix},
    sync::{Arc, Mutex},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_NO_DATA, ERROR_NO_MORE_FILES,
            ERROR_NO_SYSTEM_RESOURCES, ERROR_NOT_ENOUGH_MEMORY, ERROR_OPERATION_ABORTED,
            ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, ERROR_PIPE_NOT_CONNECTED,
            ERROR_SEM_TIMEOUT, ERROR_TOO_MANY_OPEN_FILES, HANDLE, HLOCAL,
        },
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                SDDL_REVISION_1,
            },
            GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_MANDATORY_LABEL,
            TOKEN_QUERY, TOKEN_STATISTICS, TOKEN_USER, TokenIntegrityLevel, TokenStatistics,
            TokenUser,
        },
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK, FindClose, FindFirstFileW,
            FindNextFileW, GetDriveTypeW, GetFileInformationByHandle, GetFileType,
            PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, WIN32_FIND_DATAW,
        },
        System::{
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId,
                GetNamedPipeServerProcessId, PIPE_NOWAIT, PIPE_REJECT_REMOTE_CLIENTS,
                PeekNamedPipe, SetNamedPipeHandleState,
            },
            Threading::{
                GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
            },
            WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
        },
    },
    core::{HSTRING, Owned, PWSTR},
};

pub(in crate::cli) type Stream = File;

// Reject UNC and device prefixes even before expanding a relative path.
// Absolute expansion uses the current directory, without resolving links.
fn local_path(path: &Path) -> Result<PathBuf> {
    let raw = path.as_os_str().as_encoded_bytes();
    ensure!(
        !raw.is_empty()
            && !raw.starts_with(br"\\")
            && !raw.starts_with(b"//")
            && !raw.starts_with(br"/\")
            && !raw.starts_with(br"\/"),
        "Expected a local drive path"
    );
    for component in path.components() {
        match component {
            Component::Prefix(p) => ensure!(
                matches!(p.kind(), Prefix::Disk(_)) && path.has_root(),
                "Expected a local drive path"
            ),
            Component::Normal(name) => {
                workspace::operations::validate_open_name(name.to_str().context("Invalid path")?)?
            }
            _ => (),
        }
    }
    let path = std::path::absolute(path)?;
    ensure!(
        matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
            && path.is_absolute(),
        "Expected a local drive path"
    );
    Ok(path)
}

fn checked_open(path: &Path, read: bool) -> Result<(PathBuf, File)> {
    let path = local_path(path)?;
    let root = path.ancestors().last().context("Missing drive")?;
    // SAFETY: the drive string is NUL-terminated for the duration of the call.
    let drive = unsafe { GetDriveTypeW(&HSTRING::from(root.as_os_str())) };
    ensure!(
        matches!(drive, DRIVE_FIXED | DRIVE_RAMDISK | DRIVE_REMOVABLE),
        "Cannot route network files"
    );
    // Hold each ancestor without delete sharing. OPEN_REPARSE_POINT applies
    // to only the final component, so descend one checked component at a
    // time, including the leaf. Never follow a junction to a remote share.
    let mut pinned = Vec::new();
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let leaf = part == path;
        let mut options = File::options();
        if read && leaf {
            options.read(true);
        } else {
            options.access_mode(FILE_READ_ATTRIBUTES.0);
        }
        let file = options
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
            .open(part)?;
        let meta = file.metadata()?;
        // SAFETY: the handle belongs to the file held for this iteration.
        ensure!(
            unsafe { GetFileType(handle(&file)) } == FILE_TYPE_DISK
                && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
                && (meta.is_dir() && (!leaf || !read) || leaf && meta.is_file()),
            "Expected a local path without links or devices"
        );
        pinned.push(file);
    }
    let canonical = workspace::canonicalize(&path)?;
    Ok((canonical, pinned.pop().context("Missing local file")?))
}

pub(crate) fn resolve_local(path: &Path) -> Result<PathBuf> {
    Ok(checked_open(path, false)?.0)
}

pub(crate) fn open_local(path: &Path) -> Result<File> {
    ensure!(path.is_absolute(), "Expected an absolute path");
    let (canonical, file) = checked_open(path, true)?;
    ensure!(canonical == path, "Expected a canonical local file path");
    Ok(file)
}

pub(super) fn identity(file: &File, length: u64) -> Result<Identity> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: both the file and output structure are live.
    unsafe {
        GetFileInformationByHandle(handle(file), &mut info)?;
    }
    Ok(Identity {
        device: u64::from(info.dwVolumeSerialNumber),
        inode: u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
        length,
        modified: (
            i64::from(info.ftLastWriteTime.dwHighDateTime),
            i64::from(info.ftLastWriteTime.dwLowDateTime),
        ),
    })
}

fn handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}

#[derive(PartialEq)]
struct Principal {
    user: String,
    integrity: String,
    logon: (i32, u32),
}

impl Principal {
    fn current() -> Result<Self> {
        // SAFETY: GetCurrentProcess yields a borrowed pseudo-handle.
        Self::read(unsafe { GetCurrentProcess() })
    }

    fn read(process: HANDLE) -> Result<Self> {
        let mut token = HANDLE::default();
        // SAFETY: process is held by the caller. The token handle is newly
        // acquired. Each fixed-size token query has a matching writable buffer.
        unsafe {
            OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
            let token = Owned::new(token);
            let mut count = 0;
            let mut stats = TOKEN_STATISTICS::default();
            GetTokenInformation(
                *token,
                TokenStatistics,
                Some((&raw mut stats).cast()),
                size_of::<TOKEN_STATISTICS>() as u32,
                &mut count,
            )?;
            let sid = |kind| -> Result<String> {
                // Pointer-aligned storage for the label or user and inline
                // variable-length SID. A larger response fails the query.
                let mut storage = [0usize; 64];
                let mut used = 0;
                let out = storage.as_mut_ptr().cast();
                GetTokenInformation(
                    *token,
                    kind,
                    Some(out),
                    size_of_val(&storage) as u32,
                    &mut used,
                )?;
                let value = if kind == TokenUser {
                    (*out.cast::<TOKEN_USER>()).User.Sid
                } else {
                    (*out.cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid
                };
                let mut text = PWSTR::null();
                ConvertSidToStringSidW(value, &mut text)?;
                let _allocation = Owned::new(HLOCAL(text.0.cast()));
                Ok(text.to_string()?)
            };
            Ok(Self {
                user: sid(TokenUser)?,
                integrity: sid(TokenIntegrityLevel)?,
                logon: (
                    stats.AuthenticationId.HighPart,
                    stats.AuthenticationId.LowPart,
                ),
            })
        }
    }

    fn namespace(&self, project: &Project) -> Result<String> {
        let seed = format!(
            "{}:{}:{:?}:{}",
            self.user,
            self.integrity,
            self.logon,
            profile_key(project)?
        );
        Ok(format!("cgp-{:x}.", Sha256::digest(seed)))
    }
}

fn check_peer(stream: &Stream, server: bool) -> Result<()> {
    let mut pid = 0;
    // SAFETY: the pipe remains open while querying its peer. OpenProcess
    // gives us a new, query-only handle, kept alive through token inspection.
    let process = unsafe {
        if server {
            GetNamedPipeClientProcessId(handle(stream), &mut pid)?;
        } else {
            GetNamedPipeServerProcessId(handle(stream), &mut pid)?;
        }
        Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?)
    };
    ensure!(
        Principal::read(*process)? == Principal::current()?,
        "Window routing requires the same user, logon and integrity level"
    );
    Ok(())
}

fn create(name: &str, user: &str, first: bool) -> Result<File> {
    let mut access = PIPE_ACCESS_DUPLEX;
    if first {
        access |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // Only the token's user SID gets access. Reject remote clients even
    // when they can authenticate to the local machine as that same account.
    let sddl = HSTRING::from(format!("O:{user}D:P(A;;GA;;;{user})"));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let path = HSTRING::from(format!(r"\\.\pipe\{name}"));
    // SAFETY: all strings, attributes and the allocated security descriptor
    // outlive CreateNamedPipeW. File takes ownership only on success.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &sddl,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let _allocation = Owned::new(HLOCAL(descriptor.0));
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            ..Default::default()
        };
        let pipe = CreateNamedPipeW(
            &path,
            access,
            PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            64,
            64,
            MAX_FRAME as u32 + 4,
            0,
            Some(&security),
        );
        if pipe.is_invalid() {
            return Err(io::Error::last_os_error().into());
        }
        Ok(File::from_raw_handle(pipe.0))
    }
}

// Retry only before any request bytes have been sent, or when creating
// the next listening instance. Never replay a partially transmitted open.
fn retry<T>(
    timeout: Duration,
    active: impl Fn() -> bool,
    mut operation: impl FnMut() -> Result<T>,
) -> Result<T> {
    let until = Instant::now() + timeout;
    let mut delay = Duration::from_millis(10);
    loop {
        ensure!(active(), "Window registration closed");
        match operation() {
            Err(error) if Instant::now() < until && transient(&error) => {
                thread::sleep(delay.min(until.saturating_duration_since(Instant::now())));
                delay = (delay * 2).min(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

fn transient(error: &anyhow::Error) -> bool {
    let io = error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::raw_os_error);
    let win = error
        .downcast_ref::<windows::core::Error>()
        .map(windows::core::Error::code);
    [
        ERROR_PIPE_BUSY,
        ERROR_NO_DATA,
        ERROR_PIPE_NOT_CONNECTED,
        ERROR_BROKEN_PIPE,
        ERROR_NO_SYSTEM_RESOURCES,
        ERROR_NOT_ENOUGH_MEMORY,
        ERROR_TOO_MANY_OPEN_FILES,
        ERROR_OPERATION_ABORTED,
        ERROR_SEM_TIMEOUT,
    ]
    .into_iter()
    .any(|e| io == Some(e.0 as i32) || win == Some(e.to_hresult()))
}

fn open(name: &str) -> Result<Option<File>> {
    let path = format!(r"\\.\pipe\{name}");
    retry(
        DEADLINE,
        || true,
        || {
            // Do not allow a pipe server to impersonate its launcher.
            match File::options()
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_IDENTIFICATION.0)
                .open(&path)
            {
                Ok(file) => Ok(Some(file)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.into()),
            }
        },
    )
}

fn advertised(prefix: &str) -> Result<Vec<String>> {
    let mut data = WIN32_FIND_DATAW::default();
    let mut names = Vec::new();
    // SAFETY: search is closed only with FindClose. No pipe names from
    // the namespace are opened before full validation in forward.
    unsafe {
        let search = match FindFirstFileW(windows::core::w!(r"\\.\pipe\*"), &mut data) {
            Ok(handle) => handle,
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Ok(names),
            Err(e) => return Err(e.into()),
        };
        loop {
            let end = data
                .cFileName
                .iter()
                .position(|&ch| ch == 0)
                .unwrap_or(data.cFileName.len());
            if let Ok(name) = String::from_utf16(&data.cFileName[..end])
                && name.starts_with(prefix)
                && name.ends_with(".visible")
            {
                names.push(name);
            }
            if let Err(e) = FindNextFileW(search, &mut data) {
                FindClose(search)?;
                if e.code() != ERROR_NO_MORE_FILES.to_hresult() {
                    return Err(e.into());
                }
                return Ok(names);
            }
        }
    }
}

pub(crate) fn forward(launch: &Launch, explicit: bool, wait: bool) -> Result<Forward> {
    // A no-match launch is still a reuse request. Validate the entire
    // batch, including its file count, identities and byte limits, before
    // discovering endpoints or taking the first-window guard.
    let mut request = Request::new(launch, wait, scope(&launch.project))?;
    let scopes = candidates(launch, explicit)?;
    let user = Principal::current()?;
    let prefix = user.namespace(&launch.project)?;
    // The first instance is an atomic, non-inheritable startup guard.
    let lock = retry(
        DEADLINE,
        || true,
        || create(&format!("{prefix}starting"), &user.user, true),
    )
    .context("Another window is starting. Try --reuse-window again shortly.")?;
    let mut matches = Vec::new();
    for entry in advertised(&prefix)? {
        if let Some(found) = parse_endpoint(&entry, &prefix, &scopes, launch.disable_extensions) {
            matches.push(found);
        }
    }
    matches.sort();
    for (rank, incompatible, _, name) in matches {
        let Some(pipe) = open(&name)? else { continue };
        ensure!(
            !incompatible,
            "The workspace uses different extension options. Match --disable-extensions or use --new-window."
        );
        drop(lock);
        request.scope = scopes[rank].clone();
        return transmit(pipe, &request);
    }
    for target in &request.files {
        target.current()?;
        crate::document::read_routed(&target.path, crate::document::Encoding::Utf8)?;
        target.current()?;
    }
    Ok(Forward::Start(lock))
}

pub(super) fn prepare_client(stream: &Stream) -> Result<()> {
    check_peer(stream, false)?;
    // SAFETY: stream holds a live duplex pipe handle. Neither direction
    // should block indefinitely if a receiver exits during startup.
    unsafe {
        SetNamedPipeHandleState(handle(stream), Some(&PIPE_NOWAIT), None, None)?;
    }
    Ok(())
}

fn available(stream: &Stream) -> Result<usize> {
    let mut count = 0;
    // SAFETY: the output count is writable and no buffer is supplied.
    unsafe {
        PeekNamedPipe(handle(stream), None, 0, None, Some(&mut count), None)?;
    }
    Ok(count as usize)
}

fn read_until(stream: &mut Stream, mut buf: &mut [u8], until: Option<Instant>) -> Result<()> {
    while !buf.is_empty() {
        ensure!(
            until.is_none_or(|d| Instant::now() < d),
            "File request expired"
        );
        let size = available(stream)?.min(buf.len());
        if size == 0 {
            thread::sleep(Duration::from_millis(if until.is_some() { 10 } else { 80 }));
            continue;
        }
        let n = stream.read(&mut buf[..size])?;
        ensure!(n > 0, "Incomplete file request");
        buf = &mut buf[n..];
    }
    Ok(())
}

pub(super) fn read_reply(stream: &mut Stream, wait: bool) -> Result<u8> {
    let mut answer = [0];
    let deadline = (!wait).then(|| Instant::now() + DEADLINE + Duration::from_secs(1));
    read_until(stream, &mut answer, deadline)?;
    Ok(answer[0])
}

pub(super) fn receive(stream: &mut Stream, expires: Instant) -> Result<Request> {
    check_peer(stream, true)?;
    read_request(|buf| read_until(stream, buf, Some(expires)))
}

pub(super) fn cancelled(stream: &Stream) -> bool {
    !matches!(available(stream), Ok(0))
}

// Registration and listener both hold a guard. The first to exit removes
// the advertisement immediately, even if older --wait replies remain live.
struct Lifetime {
    visible: Mutex<Option<File>>,
    sender: async_channel::Sender<Call>,
}
pub(crate) struct Registration(Arc<Lifetime>);

fn accept(pipe: &mut File, name: &str, user: &str) -> Result<Option<File>> {
    // SAFETY: the handle is synchronous and in PIPE_NOWAIT mode. The first
    // successful call may only start listening, then PIPE_CONNECTED signals
    // a ready client. An early disconnect consumes this instance as well.
    let connected = match unsafe { ConnectNamedPipe(handle(pipe), None) } {
        Ok(()) => return Ok(None),
        Err(e) if e.code() == ERROR_PIPE_LISTENING.to_hresult() => {
            thread::sleep(Duration::from_millis(40));
            return Ok(None);
        }
        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
        Err(e)
            if [ERROR_NO_DATA, ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED]
                .into_iter()
                .any(|code| e.code() == code.to_hresult()) =>
        {
            false
        }
        Err(e) => return Err(e.into()),
    };
    // Don't release our final handle on a transient failure to allocate the
    // next instance. A retry will get the same client, or its disconnect.
    let next = create(name, user, false)?;
    let client = std::mem::replace(pipe, next);
    Ok(connected.then_some(client))
}

impl Registration {
    pub(crate) fn bind(
        project: &Project,
        disabled: bool,
    ) -> Result<(Self, async_channel::Receiver<Call>)> {
        let user = Principal::current()?;
        let prefix = user.namespace(project)?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let name = format!("{prefix}{}.{stamp:032x}", endpoint(project, disabled)?);
        // Keep the initial retry budget short on the UI thread.
        let initial = |address: &str| {
            retry(
                Duration::from_millis(40),
                || true,
                || create(address, &user.user, true),
            )
        };
        let mut pipe = initial(&name)?;
        let visible = initial(&format!("{name}.visible"))?;
        let (sender, receiver) = async_channel::bounded(8);
        let state = Arc::new(Lifetime {
            visible: Mutex::new(Some(visible)),
            sender: sender.clone(),
        });
        let registration = Self(state.clone());
        thread::Builder::new()
            .name("window-opens".into())
            .spawn(move || {
                let _guard = Self(state);
                while !sender.is_closed() {
                    let result = retry(
                        DEADLINE,
                        || !sender.is_closed(),
                        || accept(&mut pipe, &name, &user.user),
                    );
                    let Ok(client) = result else { break };
                    if let Some(client) = client
                        && let Ok(call) = Call::receive(client)
                    {
                        let _ = sender.try_send(call);
                    }
                }
            })?;
        Ok((registration, receiver))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.0.sender.close();
        self.0
            .visible
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
}

#[cfg(test)]
pub(super) fn pair() -> Result<(File, File)> {
    let user = Principal::current()?;
    let temp = tempfile::tempdir()?;
    let name = format!(
        "cgp-test-{:x}",
        Sha256::digest(temp.path().as_os_str().as_encoded_bytes())
    );
    let server = create(&name, &user.user, true)?;
    let client = open(&name)?.context("missing pipe")?;
    Ok((client, server))
}

#[cfg(test)]
#[test]
fn windows_pipe_lifetime_and_local_path_rules() -> Result<()> {
    for path in [
        r"\\server\share\x",
        r"//server/share/x",
        r"\/server/share/x",
        r"C:drive-relative",
        r"\\.\pipe\a",
        r"\\?\c:\test",
        r"c:\dir\file:stream",
        r"c:\dir\NUL.txt",
    ] {
        assert!(local_path(Path::new(path)).is_err());
        assert!(open_local(Path::new(path)).is_err());
    }
    let dir = tempfile::tempdir()?;
    let root = workspace::canonicalize(dir.path())?;
    std::fs::create_dir(root.join(".git"))?;
    let commit = root.join(".git/COMMIT_EDITMSG");
    std::fs::write(&commit, "Git editor")?;
    let mut text = String::new();
    open_local(&resolve_local(&commit)?)?.read_to_string(&mut text)?;
    assert_eq!(text, "Git editor");
    let project = Project::single(root);
    let prefix = Principal::current()?.namespace(&project)?;
    let scopes = [scope(&project)];
    let (listener, incoming) = Registration::bind(&project, true)?;
    let entries: Vec<_> = advertised(&prefix)?
        .into_iter()
        .filter(|entry| parse_endpoint(entry, &prefix, &scopes, true).is_some())
        .collect();
    assert_eq!(entries.len(), 1);
    let entry = entries[0].strip_suffix(".visible").unwrap();
    let mut client = open(entry)?.unwrap();
    prepare_client(&client)?;
    client.write_all(&u32::MAX.to_be_bytes())?;
    // If the listener quits, its advertisement must disappear even when
    // the owner still holds the registration and pending responses exist.
    drop(incoming);
    let until = Instant::now() + DEADLINE;
    while advertised(&prefix)?.contains(&entries[0]) {
        ensure!(Instant::now() < until, "Listener remained advertised");
        thread::sleep(Duration::from_millis(20));
    }
    drop(listener);
    Ok(())
}

#[cfg(test)]
#[test]
fn windows_retries_transient_errors_only_while_registered() -> Result<()> {
    let mut attempts = 0;
    retry(
        Duration::from_secs(2),
        || true,
        || {
            attempts += 1;
            if attempts == 1 {
                return Err(io::Error::from_raw_os_error(ERROR_PIPE_BUSY.0 as i32).into());
            }
            Ok(())
        },
    )?;
    assert_eq!(attempts, 2);
    let mut denied = 0;
    let error = retry::<()>(
        DEADLINE,
        || true,
        || {
            denied += 1;
            Err(io::Error::from(io::ErrorKind::PermissionDenied).into())
        },
    );
    assert!(error.is_err());
    assert_eq!(denied, 1);
    assert!(retry::<()>(DEADLINE, || false, || panic!("closed listener")).is_err());
    Ok(())
}
