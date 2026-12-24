//! The options that choose a profile for the windows of a start.
use super::argv::Args;
use crate::workbench::profiles::Ask;
use anyhow::{Result, ensure};

pub(crate) fn read(args: &Args) -> Result<Ask> {
    let ask = match args.text("profile") {
        Some(name) => {
            ensure!(!name.trim().is_empty(), "Missing --profile name");
            ensure!(
                !args.has("profile-temp"),
                "Choose one profile with --profile or --profile-temp"
            );
            Ask::Named(name)
        }
        None if args.has("profile-temp") => Ask::Temporary,
        None => Ask::Usual,
    };
    ensure!(
        ask == Ask::Usual || !args.has("reuse-window"),
        "--reuse-window keeps the profile of the window, so it accepts no --profile"
    );
    Ok(ask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn parse(args: &str) -> Result<(Vec<OsString>, Ask)> {
        let args: Vec<_> = args.split_whitespace().map(OsString::from).collect();
        let args = Args::parse(&args);
        let ask = read(&args)?;
        Ok((args.paths, ask))
    }

    #[test]
    fn options_leave_the_paths() -> Result<()> {
        let paths = |text: &str| text.split_whitespace().map(OsString::from).collect();
        assert_eq!(parse("a -n b")?, (paths("a b"), Ask::Usual));
        let named = |name: &str| Ask::Named(name.into());
        assert_eq!(
            parse("a --profile Rust -n b")?,
            (paths("a b"), named("Rust"))
        );
        assert_eq!(parse("--profile-temp")?, (vec![], Ask::Temporary));
        assert_eq!(parse("-- --profile x")?, (paths("--profile x"), Ask::Usual));
        // The last one counts, as in VS Code.
        assert_eq!(parse("--profile A --profile B")?.1, named("B"));
        for wrong in ["--profile A --profile-temp", "-r --profile A a.txt"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert!(read(&Args::parse(&["--profile".into(), " ".into()])).is_err());
        Ok(())
    }
}
