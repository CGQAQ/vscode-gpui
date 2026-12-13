use super::{Duration, Instant, Route, Ticket, gss};
use anyhow::{Context as _, Result, bail, ensure};
use base64::prelude::*;
use ring::rand::{SecureRandom, SystemRandom};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use rustls_pki_types::ServerName;
use std::{
    fs::Permissions,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    os::{
        fd::AsRawFd,
        unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
    },
    sync::Arc,
    thread,
};
use zeroize::Zeroizing;

type Channel = StreamOwned<ClientConnection, TcpStream>;
const TIMEOUT: Duration = Duration::from_secs(6);
const MAX_HEADER: usize = 16 * 1024;

pub(super) struct Challenge {
    io: Channel,
    issued: Instant,
}

// A claimed challenge in Node is insufficient. Verify the exact configured
// proxy independently and obtain a fresh bare Negotiate challenge on the
// same authenticated TLS channel that will receive the single retry.
pub(super) fn challenge(ticket: &Ticket) -> Result<Challenge> {
    ensure!(!cfg!(any(test, feature = "smoke")) && ticket.allowed());
    let route = &ticket.route;
    let config = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(RootCertStore::from_iter(
        webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
    ))
    .with_no_client_auth();
    let name = ServerName::try_from(route.host.clone())?;
    let tls = ClientConnection::new(Arc::new(config), name)?;
    let socket = (route.host.as_str(), route.port)
        .to_socket_addrs()?
        .take(4)
        .find_map(|addr| {
            ticket
                .active()
                .then(|| TcpStream::connect_timeout(&addr, TIMEOUT).ok())
                .flatten()
        })
        .context("Proxy unavailable")?;
    ticket.watch(&socket)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    let mut io = StreamOwned::new(tls, socket);
    ensure!(ticket.allowed());
    probe(&mut io, route, || ticket.active())?;
    ensure!(ticket.allowed());
    Ok(Challenge {
        io,
        issued: Instant::now(),
    })
}

impl Challenge {
    pub(super) fn fresh(&self) -> bool {
        self.issued.elapsed() < Duration::from_secs(45)
    }

    pub(super) fn approve(mut self, ticket: &Ticket) -> Result<Tunnel> {
        let issued = self.issued;
        let approved = Instant::now();
        authorize(
            &mut self.io,
            &ticket.route,
            || {
                issued.elapsed() < Duration::from_secs(45)
                    && approved.elapsed() < Duration::from_secs(12)
                    && ticket.allowed()
            },
            || gss::once(ticket),
        )?;
        ensure!(ticket.allowed());
        // A fresh 0700 directory plus a kernel peer-PID check binds the
        // local destination stream to this particular extension host.
        let directory = tempfile::Builder::new()
            .prefix("code-gpui-")
            .rand_bytes(24)
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let socket = UnixListener::bind(directory.path().join("tunnel"))?;
        socket.set_nonblocking(true)?;
        let mut nonce = Zeroizing::new([0u8; 32]);
        SystemRandom::new()
            .fill(&mut *nonce)
            .map_err(|_| anyhow::anyhow!("Unable to prepare local connection"))?;
        Ok(Tunnel {
            nonce: Zeroizing::new(BASE64_URL_SAFE_NO_PAD.encode(nonce.as_slice())),
            io: self.io,
            directory,
            socket,
        })
    }
}

fn probe(io: &mut (impl Read + Write), route: &Route, active: impl Fn() -> bool) -> Result<()> {
    ensure!(active());
    write!(
        io,
        "CONNECT {0} HTTP/1.1\r\nHost: {0}\r\n\r\n",
        route.authority
    )?;
    io.flush()?;
    response(io, 407, active)
}

fn authorize(
    io: &mut (impl Read + Write),
    route: &Route,
    approved: impl Fn() -> bool,
    broker: impl FnOnce() -> Result<Zeroizing<String>>,
) -> Result<()> {
    ensure!(approved());
    {
        let proof = broker()?;
        ensure!(approved());
        write!(
            io,
            "CONNECT {0} HTTP/1.1\r\nHost: {0}\r\nProxy-Authorization: Negotiate ",
            route.authority
        )?;
        ensure!(approved());
        io.write_all(proof.as_bytes())?;
        io.write_all(b"\r\n\r\n")?;
        io.flush()?;
    }
    response(io, 200, approved)
}

// Do not consume any tunneled bytes. Reject ambiguous framing, connection
// switches, token-bearing challenges and all multi-round exchanges.
fn response(io: &mut impl Read, status: u16, active: impl Fn() -> bool) -> Result<()> {
    let started = Instant::now();
    let mut raw = Vec::new();
    while !raw.ends_with(b"\r\n\r\n") {
        ensure!(raw.len() < MAX_HEADER && started.elapsed() < TIMEOUT);
        if raw.len().is_multiple_of(256) {
            ensure!(active());
        }
        let mut byte = [0u8];
        io.read_exact(&mut byte)?;
        raw.push(byte[0]);
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut parsed = httparse::Response::new(&mut headers);
    ensure!(
        parsed.parse(&raw)?.is_complete()
            && parsed.version == Some(1)
            && parsed.code == Some(status)
    );
    let mut length = None;
    let mut negotiate = false;
    for header in parsed.headers {
        let value = std::str::from_utf8(header.value)?.trim_ascii();
        match header.name.to_ascii_lowercase().as_str() {
            "content-length" => {
                ensure!(length.is_none() && value.bytes().all(|ch| ch.is_ascii_digit()));
                length = Some(value.parse::<usize>()?);
            }
            "transfer-encoding" | "upgrade" => bail!("Unsupported proxy response"),
            "connection" | "proxy-connection" => ensure!(value.eq_ignore_ascii_case("keep-alive")),
            "proxy-authenticate" => {
                ensure!(status == 407);
                if value
                    .split_ascii_whitespace()
                    .next()
                    .is_some_and(|scheme| scheme.eq_ignore_ascii_case("Negotiate"))
                {
                    ensure!(!negotiate && value.eq_ignore_ascii_case("Negotiate"));
                    negotiate = true;
                }
            }
            _ => {}
        }
    }
    if status == 407 {
        let len = length.context("Missing response length")?;
        ensure!(negotiate && len <= MAX_HEADER);
        let mut body = vec![0; len];
        read_bounded(io, &mut body, || active() && started.elapsed() < TIMEOUT)?;
    } else {
        ensure!(length.unwrap_or(0) == 0);
    }
    ensure!(active() && started.elapsed() < TIMEOUT);
    Ok(())
}

pub(super) struct Tunnel {
    io: Channel,
    directory: tempfile::TempDir,
    nonce: Zeroizing<String>,
    socket: UnixListener,
}

// A socket timeout bounds one read, not an entire read_exact operation.
// Recheck the deadline after each partial read, including a trickling peer.
fn read_bounded(
    source: &mut impl Read,
    mut data: &mut [u8],
    active: impl Fn() -> bool,
) -> Result<()> {
    while !data.is_empty() {
        ensure!(active());
        let n = source.read(data)?;
        ensure!(n > 0);
        data = &mut data[n..];
    }
    ensure!(active());
    Ok(())
}

fn claim(local: &mut impl Read, expected: &str, active: impl Fn() -> bool) -> Result<()> {
    let mut nonce = Zeroizing::new([0u8; 43]);
    read_bounded(local, &mut *nonce, active)?;
    ensure!(nonce.as_slice() == expected.as_bytes());
    Ok(())
}

fn verify_peer(local: &UnixStream, pid: u32) -> Result<()> {
    let mut peer: libc::pid_t = 0;
    let mut length = size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: local owns a connected macOS Unix socket. The kernel writes
    // LOCAL_PEERPID into a pid_t with the supplied, checked buffer length.
    let result = unsafe {
        libc::getsockopt(
            local.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut peer).cast(),
            &mut length,
        )
    };
    ensure!(
        result == 0
            && length as usize == size_of::<libc::pid_t>()
            && peer > 0
            && peer as u32 == pid
    );
    Ok(())
}

impl Tunnel {
    pub(super) fn lease(&self) -> serde_json::Value {
        serde_json::json!({
            "path": self.directory.path().join("tunnel"),
            "nonce": self.nonce.as_str(),
        })
    }

    pub(super) fn serve(self, ticket: &Ticket) -> Result<()> {
        let start = Instant::now();
        let mut local = loop {
            ensure!(ticket.active() && start.elapsed() < Duration::from_secs(5));
            match self.socket.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(error) => return Err(error.into()),
            }
        };
        drop(self.socket);
        drop(self.directory);
        verify_peer(&local, ticket.pid)?;
        // Knowing the directory name is insufficient, even for another
        // caller in the same process. Only the approved retry has the lease.
        local.set_nonblocking(false)?;
        local.set_read_timeout(Some(Duration::from_secs(2)))?;
        claim(&mut local, &self.nonce, || {
            ticket.active() && start.elapsed() < Duration::from_secs(5)
        })?;
        drop(self.nonce);
        ensure!(start.elapsed() < Duration::from_secs(5));
        ensure!(ticket.allowed());
        let mut remote = self.io;
        local.set_read_timeout(Some(Duration::from_millis(3)))?;
        local.set_write_timeout(Some(TIMEOUT))?;
        remote
            .sock
            .set_read_timeout(Some(Duration::from_millis(25)))?;
        let mut data = [0u8; 16384];
        let mut remaining = 64 * 1024 * 1024;
        // Re-read the file even if a settings watcher missed an edit or
        // rejected malformed JSON. The app also revokes on trust/host changes.
        let mut checked = Instant::now();
        let active = || ticket.active();
        while active() && remaining > 0 {
            if checked.elapsed() >= Duration::from_millis(250) {
                ensure!(ticket.allowed());
                checked = Instant::now();
            }
            if !copy_chunk(&mut local, &mut remote, &mut data, &mut remaining, active)?
                || !copy_chunk(&mut remote, &mut local, &mut data, &mut remaining, active)?
            {
                break;
            }
        }
        Ok(())
    }
}

fn copy_chunk(
    source: &mut impl Read,
    destination: &mut impl Write,
    data: &mut [u8],
    remaining: &mut usize,
    active: impl Fn() -> bool,
) -> Result<bool> {
    ensure!(active());
    match source.read(data) {
        Ok(0) => Ok(false),
        Ok(length) => {
            ensure!(active());
            *remaining = remaining.checked_sub(length).context("Connection limit")?;
            destination.write_all(&data[..length])?;
            destination.flush()?;
            Ok(true)
        }
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Ok(true)
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::Cursor;

    const CHALLENGE: &str = "HTTP/1.1 407 Authentication Required\r\nProxy-Authenticate: Negotiate\r\nContent-Length: 4\r\n\r\nbody";
    const CONNECTED: &str = "HTTP/1.1 200 Established\r\n\r\n";

    struct Memory {
        received: Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }

    impl Memory {
        fn new(response: &str) -> Self {
            Self {
                received: Cursor::new(response.as_bytes().to_vec()),
                sent: vec![],
            }
        }
    }

    impl Read for Memory {
        fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
            self.received.read(target)
        }
    }

    impl Write for Memory {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.sent.write(data)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn route() -> Route {
        Route::new("https://proxy.example:8443", "https://docs.example:444").unwrap()
    }

    fn fake() -> Result<Zeroizing<String>> {
        Ok(Zeroizing::new("synthetic".to_owned()))
    }

    #[test]
    fn interrupted_partial_reads_stop_before_forwarding_data() {
        struct Partial(Cursor<Vec<u8>>);
        impl Read for Partial {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0.read(&mut buf[..1])
            }
        }
        let expected = "a".repeat(43);
        let mut source = Partial(Cursor::new(expected.as_bytes().to_vec()));
        let live = Cell::new(true);
        assert!(claim(&mut source, &expected, || live.replace(false)).is_err());
        assert_eq!(source.0.position(), 1);
        let mut output = Vec::new();
        let mut remaining = 1024;
        live.set(true);
        assert!(
            copy_chunk(
                &mut source,
                &mut output,
                &mut [0; 16],
                &mut remaining,
                || live.replace(false)
            )
            .is_err()
        );
        assert!(output.is_empty());
    }

    #[test]
    fn only_the_one_time_lease_can_claim_an_accepted_socket() {
        let expected = "a".repeat(43);
        let mut received = Cursor::new(format!("{expected}channel").into_bytes());
        claim(&mut received, &expected, || true).unwrap();
        assert_eq!(received.position(), 43);
        assert!(claim(&mut received, &expected, || true).is_err());
        assert!(claim(&mut Cursor::new(vec![b'b'; 43]), &expected, || true).is_err());
    }

    #[test]
    fn single_challenged_retry_keeps_the_same_destination() {
        let mut io = Memory::new(&format!("{CHALLENGE}{CONNECTED}tunnel"));
        probe(&mut io, &route(), || true).unwrap();
        let initial = "CONNECT docs.example:444 HTTP/1.1\r\nHost: docs.example:444\r\n";
        assert_eq!(io.sent, format!("{initial}\r\n").as_bytes());
        authorize(&mut io, &route(), || true, fake).unwrap();
        assert_eq!(
            io.sent,
            format!("{initial}\r\n{initial}Proxy-Authorization: Negotiate synthetic\r\n\r\n")
                .as_bytes()
        );
        let mut extra = String::new();
        io.read_to_string(&mut extra).unwrap();
        assert_eq!(extra, "tunnel");
    }

    #[test]
    fn reject_unconfirmed_or_ambiguous_challenges_and_connection_switches() {
        for reply in [
            CONNECTED.to_owned(),
            CHALLENGE.replace("407", "401"),
            CHALLENGE.replace("Negotiate", "NTLM"),
            CHALLENGE.replace("Negotiate", "Basic"),
            CHALLENGE.replace("Negotiate", "Negotiate initial-token"),
            CHALLENGE.replace("Negotiate", "Negotiate\r\nProxy-Authenticate: Negotiate"),
            CHALLENGE.replace("4\r\n", "4\r\nContent-Length: 4\r\n"),
            CHALLENGE.replace("Content-Length: 4", "Transfer-Encoding: chunked"),
            CHALLENGE.replace("body", "x"),
            CHALLENGE.replace("Negotiate", "Negotiate\r\nProxy-Connection: close"),
        ] {
            let mut io = Memory::new(&reply);
            assert!(probe(&mut io, &route(), || true).is_err());
            assert!(
                !String::from_utf8(io.sent)
                    .unwrap()
                    .contains("Proxy-Authorization")
            );
        }
    }

    #[test]
    fn stale_denied_and_failed_broker_never_send_a_proof() {
        let mut io = Memory::new(&format!("{CHALLENGE}{CONNECTED}"));
        probe(&mut io, &route(), || true).unwrap();
        let before = io.sent.clone();
        assert!(authorize(&mut io, &route(), || false, || panic!("not approved")).is_err());
        let current = Cell::new(true);
        assert!(
            authorize(
                &mut io,
                &route(),
                || current.get(),
                || {
                    current.set(false);
                    fake()
                }
            )
            .is_err()
        );
        assert!(authorize(&mut io, &route(), || true, || bail!("unavailable")).is_err());
        assert_eq!(io.sent, before);
    }

    #[test]
    fn no_retry_or_alternate_scheme_after_rejection() {
        let mut io = Memory::new(&format!("{CHALLENGE}{CHALLENGE}{CONNECTED}"));
        probe(&mut io, &route(), || true).unwrap();
        assert!(authorize(&mut io, &route(), || true, fake).is_err());
        assert_eq!(
            String::from_utf8(io.sent)
                .unwrap()
                .matches("Proxy-Authorization")
                .count(),
            1
        );
    }
}
