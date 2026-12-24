#[cfg(unix)]
use super::unix::{private, send_to};
use super::*;
use crate::cli::WindowMode;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};
use std::{ffi::OsString, fs, sync::mpsc};

// The Windows tests that discover the current profile run in the same
// test binary. Avoid contending for the intentional one-window startup lock.
#[cfg(windows)]
static WINDOWS_DISCOVERY: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn pair() -> Result<(Stream, Stream)> {
    #[cfg(unix)]
    {
        Ok(Stream::pair()?)
    }
    #[cfg(windows)]
    {
        win::pair()
    }
}

fn fixture() -> Result<(tempfile::TempDir, Launch)> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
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
    assert_eq!(parse(&["--"])?.2, WindowMode::Files);
    let folder = Launch::parse_window([".".into(), file.clone()])?;
    assert_eq!(folder.2, WindowMode::Default);
    assert!(parse(&["-r", "-n"]).is_err());
    assert!(parse(&["-r", "-m"]).is_err());
    assert!(parse(&["-r", "-d"]).is_err());
    assert!(parse(&["-r", "--extension", "."]).is_err());
    // The extension argument precedes the mode. Reject it without trying
    // to resolve a path that may refer to another machine.
    let error = parse(&["--extension", "missing-extension-name", "-r"])
        .err()
        .unwrap();
    assert!(
        error
            .to_string()
            .contains("opens files and folders, without")
    );
    // The window that was used last takes a folder, without these pipes.
    let (folder, _, mode) = Launch::parse_window(["-r".into(), ".".into()]).unwrap();
    assert!(folder.files.is_empty() && mode == WindowMode::Default);
    Ok(())
}

#[test]
fn request_limits_apply_even_without_a_listening_window() -> Result<()> {
    let (_dir, mut launch) = fixture()?;
    let path = launch.files[0].path().to_owned();
    #[cfg(unix)]
    let validate = |launch: &Launch| send_to(_dir.path(), launch, false, false);
    #[cfg(windows)]
    let validate = |launch: &Launch| Request::new(launch, false, scope(&launch.project));
    launch.files = (0..17).map(|_| path.clone().into()).collect();
    assert!(validate(&launch).is_err());
    launch.files.truncate(3);
    File::options()
        .write(true)
        .open(&path)?
        .set_len(crate::document::MOST as u64)?;
    assert!(validate(&launch).is_err());
    launch.files.truncate(2);
    assert!(validate(&launch).is_ok());
    File::options()
        .write(true)
        .open(&path)?
        .set_len(crate::document::MOST as u64 + 1)?;
    assert!(validate(&launch).is_err());
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_no_match_validates_text_and_workspace_folders_before_startup() -> Result<()> {
    let _guard = WINDOWS_DISCOVERY.lock().unwrap();
    let (_dir, launch) = fixture()?;
    let root = &launch.project.folders[0].path;
    let path = launch.files[0].path();
    fs::write(path, [1, 0, 2])?;
    assert!(forward(&launch, true, false).is_err());
    fs::write(path, "valid")?;
    assert!(matches!(forward(&launch, true, false)?, Forward::Start(_)));

    let project = root.join("remote.code-workspace");
    fs::write(&project, r#"{"folders":[{"path":"//server/share"}]}"#)?;
    let error = Launch::parse_window([
        "--reuse-window".into(),
        project.into_os_string(),
        path.as_os_str().to_owned(),
    ])
    .err()
    .unwrap();
    assert!(format!("{error:#}").contains("Expected a local drive path"));
    Ok(())
}

#[test]
fn windows_discovery_selects_only_valid_local_endpoints_in_preference_order() {
    let scopes = vec!["inner".to_owned(), "outer".to_owned()];
    let key = |scope: &str| address_tag(scope, "001122334455aabb");
    let id = key("inner");
    let valid =
        format!("cgp-profile.{id}.off.001122334455aabb.00000000000000000000000000000002.visible");
    assert_ne!(id, address_tag("inner", "001122334455aabc"));
    assert!(!valid.contains("inner"));
    let parse = |text: &str| parse_endpoint(text, "cgp-profile.", &scopes, true);
    let best = parse(&valid).unwrap();
    for wrong in [
        valid.replace("profile", "other"),
        valid.replace(&id, &key("nearby")),
        valid.replace("001122334455aabb", "001122334455aabc"),
        valid.replace(".off.", ".other."),
        valid.replace("0011", "../x"),
        valid.replace("0011", "001"),
        valid.replace(".visible", ".visible.extra"),
        valid.replace("0002.visible", "000x.visible"),
        valid.replace("0002.visible", "000.visible"),
    ] {
        assert!(parse(&wrong).is_none());
    }
    for lower in [
        valid.replace(&id, &key("outer")),
        valid.replace(".off.", ".on."),
        valid.replace("0002.visible", "0001.visible"),
    ] {
        assert!(best < parse(&lower).unwrap());
    }
}

#[cfg(unix)]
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
    let (declined, peer) = pair()?;
    let (accepted, second) = pair()?;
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

fn frame(bytes: &[u8]) -> Result<(Call, Stream)> {
    let (mut client, peer) = pair()?;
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
    let (mut client, peer) = pair()?;
    client.write_all(&u32::MAX.to_be_bytes())?;
    assert!(Call::receive(peer).is_err());
    let (extra, mut client) = frame(&bytes)?;
    client.write_all(b"X")?;
    assert!(extra.claim().is_err());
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
    #[cfg(unix)]
    {
        fs::rename(target, &alt)?;
        symlink(&alt, target)?;
        assert!(Identity::read(target).is_err());
        assert!(crate::document::read_routed(target, crate::document::Encoding::Utf8).is_err());
    }
    Ok(())
}

#[test]
fn nearest_single_root_or_explicit_project_and_startup_lock() -> Result<()> {
    #[cfg(windows)]
    let _guard = WINDOWS_DISCOVERY.lock().unwrap();
    let (_dir, launch) = fixture()?;
    let scopes = candidates(&launch, false)?;
    assert_eq!(scopes[1], scope(&launch.project));
    assert_eq!(candidates(&launch, true)?, vec![scopes[1].clone()]);
    #[cfg(unix)]
    let discover = || send_to(_dir.path(), &launch, false, false);
    #[cfg(windows)]
    let discover = || win::forward(&launch, true, false);
    let Forward::Start(held) = discover()? else {
        unreachable!()
    };
    assert!(discover().is_err());
    drop(held);
    assert!(matches!(discover()?, Forward::Start(_)));
    Ok(())
}

// A separate libtest process exercises the actual wire protocol. Passing one
// end of an anonymous Unix socket on stdin requires no filesystem listener.
#[cfg(unix)]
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
        let stream = Stream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
        assert!(matches!(transmit(stream, &request)?, Forward::Handled));
        return Ok(());
    }
    let (_dir, launch) = fixture()?;
    let (listener, client) = pair()?;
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

// The named-pipe listener must be discoverable by a separate --wait
// launcher, even when an unrelated desktop process shares our profile.
#[cfg(windows)]
#[test]
fn windows_wait_reply_survives_process_isolation() -> Result<()> {
    use std::process::{Command, Stdio};
    const FLAG: &str = "CODE_GPUI_TEST_WINDOWS_ROUTED_FILE";
    if let Some(path) = std::env::var_os(FLAG) {
        let root = Path::new(&path)
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let launch =
            Launch::from_args(["--disable-extensions".into(), root.into_os_string(), path])?;
        assert!(matches!(forward(&launch, true, true)?, Forward::Handled));
        return Ok(());
    }
    let (_dir, launch) = fixture()?;
    let _guard = WINDOWS_DISCOVERY.lock().unwrap();
    let (registration, incoming) = Registration::bind(&launch.project, true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "cli::routing::tests::windows_wait_reply_survives_process_isolation",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .env(FLAG, launch.files[0].path())
        .spawn()?;
    let deadline = Instant::now() + DEADLINE;
    let call = loop {
        if let Ok(call) = incoming.try_recv() {
            break call;
        }
        assert!(
            child.try_wait()?.is_none(),
            "The waiting child exited before sending its request"
        );
        ensure!(Instant::now() < deadline, "No request from the child");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(
        call.targets(&launch.project, true)?[0].path,
        launch.files[0].path()
    );
    let (reply, waiting) = call.claim()?;
    assert!(waiting && child.try_wait()?.is_none());
    drop(registration);
    // A waiting reply is independent of the advertisement. Once a window
    // unregisters, it must no longer be a candidate for future clients.
    assert!(matches!(forward(&launch, true, false)?, Forward::Start(_)));
    reply.complete();
    assert!(child.wait()?.success());
    Ok(())
}
