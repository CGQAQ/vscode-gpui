//! What a terminal can be named after: the program in front, its folder, the
//! title that a program asked for, and the command that runs.
use super::*;
use std::time::Duration;

/// Look for a new program when there was no output for this long. One needs a
/// moment to start after its command line was typed.
const PAUSE: Duration = Duration::from_millis(800);

#[derive(Default)]
pub(super) struct Program {
    name: String,
    /// The shell itself.
    path: PathBuf,
    pub args: Vec<String>,
    folder: Option<PathBuf>,
    check: Option<gpui::Task<()>>,
    /// There was output since the last look.
    again: bool,
}

impl Program {
    pub fn new(command: &CommandBuilder) -> Self {
        let usual = if cfg!(windows) { "ComSpec" } else { "SHELL" };
        let program = command.get_argv().first().cloned();
        let program = program.or_else(|| std::env::var_os(usual));
        let args = command.get_argv().iter().skip(1);
        Self {
            args: args.map(|arg| arg.to_string_lossy().into_owned()).collect(),
            ..Self::named(Path::new(&program.unwrap_or_default()))
        }
    }

    /// Another program is in front.
    pub fn rename(&mut self, program: &str) {
        self.name = children::short(program).to_owned();
    }

    pub fn named(program: &Path) -> Self {
        Self {
            name: children::short(&program.to_string_lossy()).to_owned(),
            path: program.to_owned(),
            ..Default::default()
        }
    }
}

/// All that a name can tell about a terminal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub program: String,
    pub folder: Option<PathBuf>,
    /// What a program asked for.
    pub title: String,
    pub command: String,
    pub shell: &'static str,
}

fn command_line(program: &str, args: &[String]) -> Option<String> {
    if program.is_empty() {
        return None;
    }
    let long = program.chars().count() > 32;
    let cut = program.rfind(['/', '\\']).filter(|_| long);
    let mut line = cut.map_or(program.to_owned(), |at| format!("…{}", &program[at..]));
    for arg in args {
        line += &match arg.contains(char::is_whitespace) {
            true => format!(" '{arg}'"),
            false => format!(" {arg}"),
        };
    }
    Some(line)
}

/// Some shells ask for their whole path as the title.
pub(super) fn asked(title: &[u8]) -> String {
    let title = String::from_utf8_lossy(title);
    let title: String = title.chars().filter(|ch| !ch.is_control()).collect();
    if cfg!(windows) && is_program(&title) {
        return children::short(&title).to_owned();
    }
    title.chars().take(256).collect()
}

/// Whether this begins with a drive and has an ending.
fn is_program(title: &str) -> bool {
    let bytes = title.as_bytes();
    let [drive, b':', b'\\', rest @ ..] = bytes else {
        return false;
    };
    let ending = |pair: &[u8]| pair[0] == b'.' && pair[1].is_ascii_alphabetic();
    drive.is_ascii_alphabetic()
        && rest
            .get(1..)
            .is_some_and(|rest| rest.windows(2).any(ending))
}

impl Terminal {
    /// The shell that was started. Nothing for the one of the system.
    pub fn path(&self) -> &Path {
        &self.program.path
    }

    pub fn args(&self) -> &[String] {
        &self.program.args
    }

    /// What was started. A long path is cut to the name of the program.
    pub fn command_line(&self) -> Option<String> {
        command_line(&self.program.path.to_string_lossy(), &self.program.args)
    }

    /// Everything that can say which program runs.
    pub(super) fn names(&self) -> String {
        let buffer = self.buffer();
        let told = buffer.callbacks();
        let command = told.marks.running().unwrap_or_default();
        [&self.program.name, &told.title, command].join("\n")
    }

    pub fn about(&self) -> About {
        let buffer = self.buffer();
        let told = buffer.callbacks();
        let folder = told.marks.folder();
        About {
            program: self.program.name.clone(),
            folder: folder
                .and_then(|folder| self.told_folder(folder))
                .or_else(|| self.program.folder.clone())
                .or_else(|| self.restart_dir.clone()),
            title: told.title.clone(),
            command: told.marks.running().unwrap_or_default().to_owned(),
            shell: self.shell.name(),
        }
    }

    /// After every output.
    pub(super) fn notice(&mut self, cx: &mut Context<Self>) {
        self.pass_notes(cx);
        let told = self.buffer().told();
        if told {
            cx.emit(Wish::Named);
        }
        if self.session.child.is_none() || self.session.task {
            return;
        }
        self.program.again = true;
        if self.program.check.is_none() {
            self.program.check =
                Some(cx.spawn(
                    async move |this, cx| {
                        while let Ok(true) = Self::look(&this, cx).await {}
                    },
                ));
        }
    }

    /// True if there was more output in the meantime.
    async fn look(this: &gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp) -> anyhow::Result<bool> {
        // Output that never stops must not keep an old name forever.
        for _ in 0..4 {
            this.update(cx, |term, _| term.program.again = false)?;
            cx.background_executor().timer(PAUSE).await;
            if !this.read_with(cx, |term, _| term.program.again)? {
                break;
            }
        }
        let ids = this.update(cx, |term, _| {
            term.program.again = false;
            term.pid().map(|shell| (term.front(shell), shell))
        })?;
        let found =
            ids.map(
                |(front, shell)| async move { (children::program(front), children::folder(shell)) },
            );
        let (name, folder) = match found {
            Some(found) => cx.background_executor().spawn(found).await,
            None => (None, None),
        };
        this.update(cx, |term, cx| {
            let program = &mut term.program;
            let name = name.unwrap_or_else(|| program.name.clone());
            if (&name, &folder) != (&program.name, &program.folder) {
                (program.name, program.folder) = (name, folder);
                cx.emit(Wish::Named);
            }
            if !program.again {
                program.check = None;
            }
            program.again
        })
    }

    /// The process that has the terminal now. Windows only knows the shell.
    fn front(&self, shell: u32) -> u32 {
        #[cfg(unix)]
        if let Some(Master::Here(master)) = &self.session.master
            && let Some(leader) = master.process_group_leader()
        {
            return u32::try_from(leader).unwrap_or(shell);
        }
        shell
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_path_is_cut_to_the_name() {
        let line = |program, args: &[&str]| {
            let args: Vec<_> = args.iter().map(|arg| arg.to_string()).collect();
            command_line(program, &args)
        };
        assert_eq!(line("", &["-l"]), None);
        assert_eq!(line("/bin/bash", &["-l"]).unwrap(), "/bin/bash -l");
        let long = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
        assert_eq!(
            line(long, &["-c", "echo one"]).unwrap(),
            r"…\powershell.exe -c 'echo one'"
        );
    }

    #[test]
    fn titles_can_be_a_path_or_any_text() {
        for (title, program) in [
            (r"C:\WINDOWS\system32\cmd.exe", true),
            (r"C:\WINDOWS\system32\cmd.exe - ping", true),
            (r"C:\work", false),
            (r"C:\.a", false),
            ("Build: C:\\a.exe", false),
            ("vim", false),
            ("", false),
        ] {
            assert_eq!(is_program(title), program, "{title}");
        }
        assert_eq!(asked("a\u{7}b\nc é".as_bytes()), "abc é");
        assert_eq!(asked(&[b'x'; 999]).len(), 256);
        if cfg!(windows) {
            assert_eq!(asked(br"C:\WINDOWS\system32\cmd.exe"), "cmd");
        }
    }

    #[test]
    fn a_program_is_known_before_it_has_any_output() {
        let program = |path: &str| Program::new(&CommandBuilder::new(path)).name;
        assert_eq!(program("/bin/bash"), "bash");
        if cfg!(windows) {
            assert_eq!(program(r"C:\Program Files\PowerShell\7\pwsh.exe"), "pwsh");
        }
        let usual = Program::new(&CommandBuilder::new_default_prog());
        assert!(cfg!(unix) || !usual.name.is_empty());
    }
}
