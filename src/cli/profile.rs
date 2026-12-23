//! The options that choose a profile for the windows of a start.
use crate::workbench::profiles::Ask;
use anyhow::{Context as _, Result, ensure};
use std::ffi::OsString;

/// Take the options out of the arguments. Everything after `--` is a path.
pub(crate) fn take(args: Vec<OsString>) -> Result<(Vec<OsString>, Ask)> {
    let mut rest = vec![];
    let mut ask = Ask::Usual;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let wanted = match arg.to_str() {
            Some("--") => {
                rest.push(arg);
                rest.extend(args);
                break;
            }
            Some("--profile") => {
                let name = args.next().context("Missing --profile name")?;
                let name = name.into_string().ok().context("Invalid --profile name")?;
                ensure!(!name.trim().is_empty(), "Missing --profile name");
                Ask::Named(name)
            }
            Some("--profile-temp") => Ask::Temporary,
            _ => {
                rest.push(arg);
                continue;
            }
        };
        ensure!(
            ask == Ask::Usual || ask == wanted,
            "Choose one profile with --profile or --profile-temp"
        );
        ask = wanted;
    }
    let paths = rest.iter().position(|arg| arg == "--");
    let options = &rest[..paths.unwrap_or(rest.len())];
    ensure!(
        ask == Ask::Usual
            || !options
                .iter()
                .any(|arg| arg == "-r" || arg == "--reuse-window"),
        "--reuse-window keeps the profile of the window, so it accepts no --profile"
    );
    Ok((rest, ask))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &str) -> Result<(String, Ask)> {
        let (rest, ask) = take(args.split_whitespace().map(OsString::from).collect())?;
        let rest: Vec<_> = rest.iter().map(|arg| arg.to_string_lossy()).collect();
        Ok((rest.join(" "), ask))
    }

    #[test]
    fn options_leave_the_other_arguments() -> Result<()> {
        assert_eq!(parse("a -n b")?, ("a -n b".into(), Ask::Usual));
        let named = |name: &str| Ask::Named(name.into());
        assert_eq!(
            parse("a --profile Rust -n b")?,
            ("a -n b".into(), named("Rust"))
        );
        assert_eq!(parse("--profile-temp")?, (String::new(), Ask::Temporary));
        let text = "-- --profile x";
        assert_eq!(parse(text)?, (text.into(), Ask::Usual));
        for wrong in [
            "--profile",
            "--profile A --profile B",
            "--profile A --profile-temp",
            "-r --profile A a.txt",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert!(take(vec!["--profile".into(), " ".into()]).is_err());
        Ok(())
    }
}
