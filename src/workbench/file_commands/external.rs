//! A terminal program outside of this one.
use std::{path::Path, process::Command};

pub(in crate::workbench) struct Shell {
    pub program: String,
}

impl Shell {
    pub const SETTING: &'static str = if cfg!(windows) {
        "terminal.external.windowsExec"
    } else if cfg!(target_os = "macos") {
        "terminal.external.osxExec"
    } else {
        "terminal.external.linuxExec"
    };

    pub fn new(setting: Option<&str>) -> Self {
        let usual = if cfg!(windows) {
            // The shell that Windows itself names, or its usual place.
            std::env::var("ComSpec").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into())
        } else if cfg!(target_os = "macos") {
            "Terminal.app".into()
        } else {
            "x-terminal-emulator".into()
        };
        let named = setting.map(str::trim).filter(|named| !named.is_empty());
        Self {
            program: named.map_or(usual, str::to_owned),
        }
    }

    pub fn command(&self, folder: &Path) -> Command {
        #[cfg(target_os = "macos")]
        {
            let mut command = Command::new("open");
            command.arg("-a").arg(&self.program).arg(folder);
            command
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut command = Command::new(&self.program);
            command.current_dir(folder);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NEW_CONSOLE: u32 = 0x10;
                command.creation_flags(CREATE_NEW_CONSOLE);
                // Windows Terminal does not start in its working directory.
                let stem = Path::new(&self.program).file_stem();
                if stem.is_some_and(|stem| stem.eq_ignore_ascii_case("wt")) {
                    command.args(["-d", "."]);
                }
            }
            command
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_starts_in_the_folder() {
        assert!(!Shell::new(None).program.is_empty());
        assert_eq!(Shell::new(Some("  ")).program, Shell::new(None).program);
        let folder = std::env::temp_dir();
        let command = Shell::new(Some("my-terminal")).command(&folder);
        if cfg!(target_os = "macos") {
            assert_eq!(command.get_program(), "open");
            assert_eq!(command.get_args().last(), Some(folder.as_os_str()));
        } else {
            assert_eq!(command.get_program(), "my-terminal");
            assert_eq!(command.get_current_dir(), Some(folder.as_path()));
        }
        let args = |program| {
            let command = Shell::new(Some(program)).command(&folder);
            command.get_args().count()
        };
        if cfg!(windows) {
            assert_eq!(args("C:/Apps/wt.exe"), 2);
            assert_eq!(args("cmd.exe"), 0);
        }
    }
}
