use super::{fake::Fake, *};
use anyhow::Result;
#[cfg(any(windows, target_os = "macos"))]
use std::fs;

fn version(text: &str) -> Version {
    text.parse().unwrap()
}

#[test]
fn only_a_newer_release_is_offered() -> Result<()> {
    let server = Fake::start(Some("0.9.10"))?;
    let source = Source::local(server.port);
    let found = |current: &str| newer(&source, &version(current));
    let release = found("0.9.9")?.unwrap();
    assert_eq!(release.version, version("0.9.10"));
    assert_eq!(release.notes, "### Changed\n\n- A **new** version.\n");
    assert!(release.page.ends_with("/releases/tag/v0.9.10"));
    assert_eq!(
        release.published.unwrap().to_string(),
        "2026-10-09T08:07:06Z"
    );
    let name = package_name(&release.version);
    assert_eq!(release.package.map(|package| package.name), name);
    for current in ["0.9.10", "0.9.11", "0.10.0", "1.0.0"] {
        assert_eq!(found(current), Ok(None), "{current}");
    }
    server.shelf().version = Some("0.10.0-beta.1".into());
    assert_eq!(found("0.9.9"), Ok(None));
    Ok(())
}

#[test]
fn a_private_repository_only_has_no_releases() -> Result<()> {
    let server = Fake::start(None)?;
    let source = Source::local(server.port);
    let check = |status| {
        server.shelf().status = status;
        newer(&source, &version("0.1.0"))
    };
    assert_eq!(check(None), Err(Problem::NoReleases));
    assert_eq!(check(Some(403)), Err(Problem::Busy));
    assert_eq!(check(Some(429)), Err(Problem::Busy));
    assert_eq!(check(Some(500)), Err(Problem::Answer(500)));
    // Nobody listens there.
    let free = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let nobody = Source::local(free.port());
    assert_eq!(newer(&nobody, &current()), Err(Problem::Offline));
    Ok(())
}

#[test]
fn an_answer_must_describe_a_release() {
    let source = Source::default();
    let read = |text: &str| read(text, &version("0.1.0"), &source);
    assert_eq!(read("<html>"), Err(Problem::Unclear));
    assert_eq!(read("{\"tag_name\":\"nightly\"}"), Err(Problem::Unclear));
    assert_eq!(read("{\"tag_name\":\"v1\"}"), Err(Problem::Unclear));
    let draft = "{\"tag_name\":\"v9.0.0\",\"draft\":true}";
    assert_eq!(read(draft), Ok(None));
    // A page of somebody else doesn't open, and their files don't count.
    let other = "{\"tag_name\":\"v9.0.0\",\"html_url\":\"https://example.org/\"}";
    let release = read(other).unwrap().unwrap();
    assert_eq!((release.page.as_str(), release.package), (PAGE, None));
}

#[test]
fn downloads_stay_with_github() {
    let source = Source::default();
    for (url, allowed) in [
        (LATEST, true),
        (
            "https://github.com/CGQAQ/vscode-gpui/releases/download/v1/a",
            true,
        ),
        ("https://release-assets.githubusercontent.com/a?b=c", true),
        ("https://objects.githubusercontent.com/a", true),
        ("https://raw.githubusercontent.com/a", false),
        ("http://github.com/a", false),
        ("https://github.com:444/a", false),
        ("https://me@github.com/a", false),
        ("https://github.com.example.org/a", false),
        ("http://127.0.0.1/a", false),
        ("file:///a", false),
    ] {
        assert_eq!(source.allows(&url.parse().unwrap()), allowed, "{url}");
    }
}

/// Linux has no package.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_package_arrives_whole_or_not_at_all() -> Result<()> {
    let server = Fake::start(Some("9.0.0"))?;
    let source = Source::local(server.port);
    let Some(package) = newer(&source, &current())?.unwrap().package else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let updates = dir.path().join("updates");
    let get = || {
        let progress = Progress::default();
        fetch(&source, &package, &updates, &progress).map(|kept| (kept, progress.done()))
    };
    let files = || -> Vec<String> {
        let entries = fs::read_dir(&updates).unwrap().flatten();
        let mut names: Vec<_> = entries
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let nothing: [&str; 0] = [];
    server.shelf().sum = Some("1".repeat(64));
    assert_eq!(get().unwrap_err(), Problem::WrongSum);
    assert_eq!(files(), nothing);
    server.shelf().sum = Some("unknown".into());
    assert_eq!(get().unwrap_err(), Problem::NoSum);
    server.shelf().sum = None;
    server.shelf().breaks = Some(1000);
    assert_eq!(get().unwrap_err(), Problem::Broken);
    assert_eq!(files(), nothing);
    server.shelf().breaks = None;
    server.shelf().elsewhere = Some("http://localhost/storage".into());
    assert_eq!(get().unwrap_err(), Problem::Unclear);
    server.shelf().elsewhere = None;
    // The package of an older version goes, and nothing else.
    fs::write(updates.join("CodeGPUI-0.1.0-windows-x64-setup.exe"), "")?;
    fs::write(updates.join("notes.txt"), "")?;
    let (kept, done) = get()?;
    assert_eq!(done, 300_000);
    assert_eq!(fs::read(kept.path())?, server.shelf().package);
    assert_eq!(files(), [package.name.as_str(), "notes.txt"]);
    // It is there already, so only the checksum is asked for.
    drop(kept);
    server.shelf().asked.clear();
    drop(get()?);
    assert_eq!(server.shelf().asked, ["/sums"]);
    // Somebody changed it in the meantime.
    fs::write(updates.join(&package.name), "other")?;
    let (kept, _) = get()?;
    assert_eq!(fs::read(kept.path())?, server.shelf().package);
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_download_can_be_stopped() -> Result<()> {
    let server = Fake::start(Some("9.0.0"))?;
    server.shelf().waits = true;
    let source = Source::local(server.port);
    let Some(package) = newer(&source, &current())?.unwrap().package else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let progress = Progress::default();
    std::thread::scope(|scope| {
        let work = scope.spawn(|| fetch(&source, &package, dir.path(), &progress));
        while progress.done() == 0 {
            std::thread::yield_now();
        }
        assert!(progress.done() < package.size);
        progress.stop();
        server.shelf().waits = false;
        assert_eq!(work.join().unwrap().unwrap_err(), Problem::Stopped);
    });
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}
