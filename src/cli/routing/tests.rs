use super::*;
use crate::cli::WindowMode;
use std::{ffi::OsString, os::unix::fs::symlink, sync::mpsc};

fn fixture() -> Result<(tempfile::TempDir, Launch)> {
    let dir = tempfile::tempdir()?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    let root = workspace::canonicalize(dir.path())?;
    let file = root.join("src/notes λ.txt");
    fs::create_dir(root.join("src"))?;
    fs::write(&file, "one\n")?;
    let launch = Launch::from_args([
        OsString::from("--disable-extensions"),
        root.into_os_string(),
        file.into_os_string(),
    ])?;
    Ok((dir, launch))
}

#[test]
fn flags_separate_forwardable_file_opens_from_startup_operations() -> Result<()> {
    let (_dir, launch) = fixture()?;
    let file = launch.files[0].path().to_owned().into_os_string();
    let parse = |flags: &[&str]| {
        Launch::parse_window(
            flags
                .iter()
                .map(OsString::from)
                .chain(std::iter::once(file.clone())),
        )
    };
    for option in ["-n", "--new-window"] {
        assert_eq!(parse(&[option])?.2, WindowMode::New);
    }
    for option in ["-r", "--reuse-window"] {
        let (_, wait, mode) = parse(&[option, "-g", "-w"])?;
        assert_eq!(mode, WindowMode::Reuse { explicit: false });
        assert!(wait);
    }
    assert_eq!(parse(&["--"])?.2, WindowMode::Default);
    assert!(parse(&["-r", "-n"]).is_err());
    assert!(parse(&["-r", "-m"]).is_err());
    assert!(parse(&["-r", "-d"]).is_err());
    assert!(parse(&["-r", "--extension", "."]).is_err());
    assert!(Launch::parse_window(["-r".into(), ".".into()]).is_err());
    Ok(())
}

#[test]
fn only_a_private_owner_directory_and_socket_are_accepted() -> Result<()> {
    let (dir, launch) = fixture()?;
    let root = dir.path();
    let alias = root.join("alias");
    symlink(".", &alias)?;
    assert!(private(&alias).is_err());
    fs::set_permissions(root, fs::Permissions::from_mode(0o755))?;
    assert!(private(root).is_err());
    fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
    let bogus = root.join(format!("{}.off.untrusted", scope(&launch.project)));
    fs::write(&bogus, b"never replace")?;
    assert!(send_to(root, &launch, false, false).is_err());
    assert_eq!(fs::read(bogus)?, b"never replace");
    Ok(())
}

#[test]
fn never_fall_back_after_decline_and_keep_wait_until_real_completion() -> Result<()> {
    let (_dir, launch) = fixture()?;
    let (declined, peer) = UnixStream::pair()?;
    let (accepted, second) = UnixStream::pair()?;
    let project = launch.project.clone();
    let (done, finished) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let request = Request::new(&launch, true, scope(&launch.project)).unwrap();
        assert!(transmit(declined, &request).is_err());
        done.send(matches!(transmit(accepted, &request), Ok(Forward::Handled)))
            .unwrap();
    });
    drop(Call::receive(peer)?);
    let pending = Call::receive(second)?;
    assert!(pending.targets(&project, false).is_err());
    assert_eq!(pending.targets(&project, true)?.len(), 1);
    let (reply, wait) = pending.claim()?;
    assert!(wait);
    assert!(finished.recv_timeout(Duration::from_millis(40)).is_err());
    reply.complete();
    assert!(finished.recv_timeout(DEADLINE)?);
    thread.join().unwrap();
    Ok(())
}

fn frame(bytes: &[u8]) -> Result<(Call, UnixStream)> {
    let (mut client, peer) = UnixStream::pair()?;
    client.write_all(&(bytes.len() as u32).to_be_bytes())?;
    client.write_all(bytes)?;
    Ok((Call::receive(peer)?, client))
}

#[test]
fn reject_stale_cancelled_oversized_and_non_file_requests() -> Result<()> {
    let (_dir, launch) = fixture()?;
    let request = Request::new(&launch, true, scope(&launch.project))?;
    let bytes = serde_json::to_vec(&request)?;
    let mut json = serde_json::to_value(&request)?;
    json["command"] = "not-an-allowed-operation".into();
    assert!(frame(&serde_json::to_vec(&json)?).is_err());
    let (mut client, peer) = UnixStream::pair()?;
    client.write_all(&u32::MAX.to_be_bytes())?;
    assert!(Call::receive(peer).is_err());
    let (cancelled, client) = frame(&bytes)?;
    drop(client);
    assert!(cancelled.claim().is_err());
    let (mut expired, _client) = frame(&bytes)?;
    expired.expires = Instant::now();
    assert!(expired.claim().is_err());
    let (valid, client) = frame(&bytes)?;
    let (reply, _) = valid.claim()?;
    drop(client);
    assert!(reply.cancelled());
    let (stale, _client) = frame(&bytes)?;
    let target = launch.files[0].path();
    let alt = target.with_file_name("other.txt");
    fs::write(&alt, b"two\n")?;
    fs::rename(&alt, target)?;
    assert!(stale.targets(&launch.project, true).is_err());
    fs::rename(target, &alt)?;
    symlink(&alt, target)?;
    assert!(Identity::read(target).is_err());
    assert!(crate::document::read_routed(target, crate::document::Encoding::Utf8).is_err());
    Ok(())
}

#[test]
fn nearest_single_root_or_explicit_project_and_startup_lock() -> Result<()> {
    let (dir, launch) = fixture()?;
    let scopes = candidates(&launch, false)?;
    assert_eq!(scopes[1], scope(&launch.project));
    assert_eq!(candidates(&launch, true)?, vec![scopes[1].clone()]);
    let Forward::Start(held) = send_to(dir.path(), &launch, false, false)? else {
        unreachable!()
    };
    assert!(send_to(dir.path(), &launch, false, false).is_err());
    drop(held);
    assert!(matches!(
        send_to(dir.path(), &launch, false, false)?,
        Forward::Start(_)
    ));
    Ok(())
}

// A separate libtest process exercises the actual wire protocol. Passing one
// end of an anonymous Unix socket on stdin requires no filesystem listener.
#[test]
fn wait_reply_survives_process_isolation() -> Result<()> {
    use std::{
        os::fd::{AsFd, OwnedFd},
        process::{Command, Stdio},
    };
    const FLAG: &str = "CODE_GPUI_TEST_ROUTING_FILE";
    if let Some(path) = std::env::var_os(FLAG) {
        let launch = Launch::from_args(["--disable-extensions".into(), path])?;
        let project = Project::single(launch.project.folders[0].path.parent().unwrap().to_owned());
        let request = Request::new(&launch, true, scope(&project))?;
        let stream = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
        assert!(matches!(transmit(stream, &request)?, Forward::Handled));
        return Ok(());
    }
    let (_dir, launch) = fixture()?;
    let (listener, client) = UnixStream::pair()?;
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "cli::routing::tests::wait_reply_survives_process_isolation",
        ])
        .stdin(Stdio::from(OwnedFd::from(client)))
        .stdout(Stdio::null())
        .env(FLAG, launch.files[0].path())
        .spawn()?;
    let pending = Call::receive(listener)?;
    assert_eq!(
        pending.targets(&launch.project, true)?[0].path,
        launch.files[0].path()
    );
    let (reply, waiting) = pending.claim()?;
    assert!(waiting && child.try_wait()?.is_none());
    reply.complete();
    assert!(child.wait()?.success());
    Ok(())
}

#[test]
fn multi_root_routing_requires_the_same_explicit_project_and_aliases() -> Result<()> {
    let (dir, mut launch) = fixture()?;
    let nested = workspace::canonicalize(dir.path().join("src"))?;
    launch.project = Project::open(vec![workspace::canonicalize(dir.path())?, nested.clone()])?;
    let id = scope(&launch.project);
    assert_eq!(candidates(&launch, true)?, vec![id.clone()]);
    assert!(!candidates(&launch, false)?.contains(&id));
    launch.project.folders[1].name = "Changed".into();
    assert_ne!(scope(&launch.project), id);
    launch.project = Project::single(nested);
    launch.files.push(
        workspace::canonicalize(dir.path())?
            .join("unrelated.txt")
            .into(),
    );
    assert!(candidates(&launch, true).is_err());
    Ok(())
}
