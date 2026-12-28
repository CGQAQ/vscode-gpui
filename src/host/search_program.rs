//! Extensions start the search program of VS Code from the folder of the app.
//! An installed app has one there. A build of the sources puts its own there.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

/// Where extensions look for the program. The packages in these folders come
/// with the host, and `host/build-search.mjs` has the same list.
fn places(dist: &Path) -> [PathBuf; 2] {
    let system = match env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    };
    let processor = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    let folder = dist.join("node_modules/@vscode");
    let name = format!("rg{}", env::consts::EXE_SUFFIX);
    [
        folder.join("ripgrep/bin").join(&name),
        (folder.join("ripgrep-universal/bin"))
            .join(format!("{system}-{processor}"))
            .join(name),
    ]
}

/// Take the program from beside the app, if there is one.
pub(super) fn place(dist: &Path) {
    let Ok(exe) = env::current_exe() else { return };
    let built = exe.with_file_name(format!("rg{}", env::consts::EXE_SUFFIX));
    for place in places(dist) {
        // An extension can use the older one just now. It stays then.
        if let Err(error) = renew(&built, &place)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("Could not renew {}: {error}", place.display());
        }
    }
}

fn renew(built: &Path, place: &Path) -> io::Result<()> {
    let new = built.metadata()?;
    if let Ok(old) = place.metadata()
        && old.len() == new.len()
        && old.modified()? >= new.modified()?
    {
        return Ok(());
    }
    let folder = place.parent().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(folder)?;
    // Several windows can start at once, and none must see half of a program.
    let copy = tempfile::Builder::new()
        .tempfile_in(folder)?
        .into_temp_path();
    fs::copy(built, &copy)?;
    copy.persist(place)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_newer_program_takes_the_place_of_the_old_one() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let built = folder.path().join("built");
        let [place, other] = places(folder.path());
        assert_ne!(place, other);
        let missing = renew(&built, &place).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        assert!(!place.exists());
        fs::write(&built, "one")?;
        renew(&built, &place)?;
        assert_eq!(fs::read_to_string(&place)?, "one");
        // The same length, but newer.
        fs::write(&built, "two")?;
        let later = SystemTime::now() + Duration::from_secs(60);
        (fs::File::options().write(true).open(&built)?).set_modified(later)?;
        renew(&built, &place)?;
        assert_eq!(fs::read_to_string(&place)?, "two");
        // Nothing is left beside it.
        let entries = fs::read_dir(place.parent().unwrap())?.count();
        assert_eq!(entries, 1);
        Ok(())
    }
}
