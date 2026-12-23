//! Read the selected package's release notes without activation or extraction.
use super::details::{package_markdown, selected_package};
use crate::registry::Listing;
use anyhow::{Context, Result, ensure};
use std::path::Path;

pub(crate) fn fetch(item: &Listing, package: &Path) -> Result<Option<String>> {
    // The package might have been upgraded or replaced since opening Details.
    let selected =
        selected_package(&item.id, package)?.context("The selected extension changed")?;
    ensure!(
        selected.manifest["version"].as_str() == Some(&item.version),
        "The selected extension version changed"
    );
    package_markdown(
        package,
        selected.zip,
        &["CHANGELOG.md", "CHANGELOG.txt", "CHANGELOG"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::details::MARKDOWN_LIMIT;
    use std::{
        fs::{self, File},
        io::Write,
    };
    use zip::{ZipWriter, write::SimpleFileOptions};

    const MANIFEST: &[u8] = br#"{"publisher":"Test","name":"demo","version":"1.0.0"}"#;

    fn item() -> Listing {
        Listing {
            id: "test.demo".into(),
            display_name: "Demo".into(),
            description: String::new(),
            version: "1.0.0".into(),
            downloads: 0,
            ..Default::default()
        }
    }

    fn archive(path: &Path, files: &[(&str, &[u8])]) -> Result<()> {
        let mut zip = ZipWriter::new(File::create(path)?);
        let options = SimpleFileOptions::default();
        zip.start_file("extension/package.json", options)?;
        zip.write_all(MANIFEST)?;
        for &(name, bytes) in files {
            zip.start_file(name, options)?;
            zip.write_all(bytes)?;
        }
        zip.finish()?;
        Ok(())
    }

    #[test]
    fn selects_top_level_names_in_folders_and_rechecks_manifest_identity() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("package.json"), MANIFEST)?;
        fs::create_dir(root.join("docs"))?;
        fs::write(root.join("docs/CHANGELOG.md"), "nested")?;
        fs::write(root.join("CHANGELOG.md.backup"), "backup")?;
        assert!(fetch(&item(), root)?.is_none());
        for name in ["Changelog", "changeLOG.TXT", "ChangeLog.Md"] {
            fs::write(root.join(name), format!("\u{feff}{name}"))?;
            assert_eq!(fetch(&item(), root)?.as_deref(), Some(name));
        }
        let another = Listing {
            id: "other.demo".into(),
            ..item()
        };
        assert!(fetch(&another, root).is_err());
        let newer = Listing {
            version: "1.1.0".into(),
            ..item()
        };
        assert!(fetch(&newer, root).is_err());
        fs::write(root.join("package.json"), "broken")?;
        assert!(fetch(&item(), root).is_err());
        Ok(())
    }

    #[test]
    fn archive_requires_root_document_and_ignores_path_traversal() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("sample.vsix");
        archive(
            &path,
            &[
                ("CHANGELOG.md", b"outside"),
                ("extension/docs/CHANGELOG.md", b"nested"),
                ("extension/../CHANGELOG.md", b"escape"),
                ("extension/docs/../CHANGELOG.md", b"escape"),
                ("extension/CHANGELOG.html", b"unrelated"),
            ],
        )?;
        assert!(fetch(&item(), &path)?.is_none());
        archive(
            &path,
            &[
                ("extension/changelog.TXT", b"old"),
                ("extension/Changelog.MD", "\u{feff}# New 🐛\r\n".as_bytes()),
                ("extension/README.md", &[0xff]),
            ],
        )?;
        assert_eq!(fetch(&item(), &path)?.as_deref(), Some("# New 🐛\r\n"));
        let other = Listing {
            version: "2.0.0".into(),
            ..item()
        };
        assert!(fetch(&other, &path).is_err());
        assert!(!dir.path().join("extension").exists());
        Ok(())
    }

    #[test]
    fn refuses_corrupt_oversized_binary_and_linked_data() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("sample.vsix");
        fs::write(&path, "not a ZIP archive")?;
        assert!(fetch(&item(), &path).is_err());
        let name = "extension/CHANGELOG.md";
        archive(&path, &[(name, b"\n \r")])?;
        assert!(fetch(&item(), &path)?.is_none());
        for bytes in [
            vec![0xff],
            b"text\0".to_vec(),
            vec![b'x'; MARKDOWN_LIMIT as usize + 1],
        ] {
            archive(&path, &[(name, &bytes)])?;
            assert!(fetch(&item(), &path).is_err());
        }
        let options = SimpleFileOptions::default();
        let mut zip = ZipWriter::new(File::create(&path)?);
        zip.start_file("extension/package.json", options)?;
        zip.write_all(MANIFEST)?;
        zip.add_symlink(name, "../other.md", options)?;
        zip.finish()?;
        assert!(fetch(&item(), &path).is_err());
        #[cfg(unix)]
        {
            let root = dir.path().join("pkg");
            fs::create_dir(&root)?;
            fs::write(root.join("package.json"), MANIFEST)?;
            fs::write(dir.path().join("other.md"), "outside")?;
            std::os::unix::fs::symlink("../other.md", root.join("CHANGELOG.md"))?;
            assert!(fetch(&item(), &root).is_err());
        }
        Ok(())
    }
}
