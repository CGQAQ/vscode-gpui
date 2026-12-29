//! What commands do with one terminal: scroll, select, copy, clear and send
//! text that a shell understands.
use super::{
    marks::{Command, Extent, News, output},
    *,
};
use gpui::Div;
use std::time::{Duration, Instant};

/// The kind of program that reads the input.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shell {
    Pwsh,
    /// cmd.exe
    Prompt,
    GitBash,
    Wsl,
    Bash,
    Zsh,
    Fish,
    /// Any other shell of this system.
    #[default]
    Native,
}

impl Shell {
    pub(super) fn of(command: &CommandBuilder) -> Self {
        match command.get_argv().first() {
            Some(program) => Self::named(Path::new(program), cfg!(windows)),
            None => Self::default(),
        }
    }

    pub(super) fn named(program: &Path, windows: bool) -> Self {
        let path = program.to_string_lossy().to_lowercase();
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
        match name.strip_suffix(".exe").unwrap_or(name) {
            "pwsh" | "powershell" => Self::Pwsh,
            "cmd" if windows => Self::Prompt,
            "wsl" if windows => Self::Wsl,
            "bash" if windows && path.contains("git") => Self::GitBash,
            "bash" if windows => Self::Wsl,
            "bash" => Self::Bash,
            "zsh" => Self::Zsh,
            "fish" => Self::Fish,
            _ => Self::Native,
        }
    }

    /// The name that conditions of key bindings use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pwsh => "pwsh",
            Self::Prompt => "cmd",
            Self::GitBash => "gitbash",
            Self::Wsl => "wsl",
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::Fish => "fish",
            Self::Native => "",
        }
    }

    /// How to write a path as one word, or as a command that starts it.
    pub(super) fn quoted(self, path: &str, windows: bool) -> String {
        // A line break would run the line too early.
        let path: String = path.chars().filter(|ch| !ch.is_control()).collect();
        match self {
            Self::Pwsh if path.contains([' ', '\'', '(', ')']) => {
                format!("& '{}'", path.replace('\'', "''"))
            }
            Self::Pwsh | Self::Prompt | Self::Native if windows => {
                if path.contains(' ') {
                    format!("\"{path}\"")
                } else {
                    path
                }
            }
            Self::GitBash => escape(&path.replace('\\', "/"), false),
            Self::Wsl => {
                let path = path.replace('\\', "/");
                match path.split_once(":/") {
                    Some((drive, rest)) if drive.len() == 1 => {
                        escape(&format!("/mnt/{}/{rest}", drive.to_lowercase()), false)
                    }
                    _ => escape(&path, false),
                }
            }
            _ => escape(&path, self == Self::Fish),
        }
    }

    /// Go to a folder.
    fn enter(self, folder: &str, windows: bool) -> String {
        let path = self.quoted(folder, windows);
        // The call operator of PowerShell starts programs only.
        format!("cd {}", path.strip_prefix("& ").unwrap_or(&path))
    }
}

/// The same rules as in VS Code, which also drops some characters.
fn escape(path: &str, fish: bool) -> String {
    let path: String = path
        .replace('\\', "\\\\")
        .chars()
        .filter(|ch| !"`$|&>~#!^*;<".contains(*ch))
        .collect();
    match (path.contains('\''), path.contains('"')) {
        (true, true) if fish => format!("\"{}\"", path.replace('"', "\\\"")),
        (true, true) => format!("$'{}'", path.replace('\'', "\\'")),
        (true, false) if fish => format!("'{}'", path.replace('\'', "\\'")),
        (true, false) => format!("'{}'", path.replace('\'', "'\\''")),
        _ => format!("'{path}'"),
    }
}

pub(super) fn extent(buffer: &mut Buffer) -> Extent {
    Extent {
        oldest: buffer.oldest(),
        top: buffer.top(),
        view: buffer.view(),
        cursor: buffer.cursor_line(),
        rows: buffer.screen().size().0,
    }
}

/// `\n`, `\r` and `\xAB` in the text that someone typed.
pub fn sequence(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let code = rest
            .strip_prefix("\\x")
            .and_then(|digits| digits.get(..2))
            .filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        let (value, len) = if let Some(code) = code {
            (char::from(code), 4)
        } else if rest.starts_with("\\n") {
            ('\n', 2)
        } else if rest.starts_with("\\r") {
            ('\r', 2)
        } else {
            ('\\', 1)
        };
        out.push(value);
        rest = &rest[len..];
    }
    out + rest
}

impl Terminal {
    pub fn has_selection(&self) -> bool {
        self.buffer().has_selection()
    }

    /// Whether a program uses the whole screen, which has no history.
    pub fn full_screen(&self) -> bool {
        self.buffer().screen().alternate_screen()
    }

    pub fn finds(&self) -> bool {
        self.find.as_ref().is_some_and(|find| find.is_visible())
    }

    /// Whether a list of suggestions is open.
    pub fn suggests(&self) -> bool {
        self.suggest_state().visible
    }

    /// The size of a letter.
    pub fn cell(&self) -> Size<Pixels> {
        self.look.cell
    }

    pub fn shell(&self) -> Shell {
        self.shell
    }

    pub fn selected_text(&self) -> Option<String> {
        self.buffer().selected().filter(|text| !text.is_empty())
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.selected_text();
        if let Some(text) = &text {
            clipboard::put(ClipboardItem::new_string(text.clone()), cx);
        }
        text.is_some()
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.mouse.forget();
        self.buffer().clear_selection();
        cx.notify();
    }

    /// Commands that only need the terminal, by the last part of their name.
    pub fn action(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        match name {
            "scrollUp" => self.scroll_by(-1, cx),
            "scrollDown" => self.scroll_by(1, cx),
            "scrollUpPage" => self.scroll_by(-self.page(), cx),
            "scrollDownPage" => self.scroll_by(self.page(), cx),
            "scrollToTop" => self.scroll_by(i64::MIN, cx),
            "scrollToBottom" => self.scroll_by(i64::MAX, cx),
            "scrollToPreviousCommand" => self.walk(true, true, false, cx),
            "scrollToNextCommand" => self.walk(true, false, false, cx),
            "selectToPreviousCommand" => self.walk(true, true, true, cx),
            "selectToNextCommand" => self.walk(true, false, true, cx),
            "selectToPreviousLine" => self.walk(false, true, true, cx),
            "selectToNextLine" => self.walk(false, false, true, cx),
            "selectAll" => {
                self.buffer().select_all();
                if self.options.copy_on_selection {
                    self.copy_selection(cx);
                }
                cx.notify();
            }
            "clearSelection" => self.clear_selection(cx),
            "clear" => self.clear(cx),
            "deleteWordLeft" => {
                // cmd.exe deletes a letter with Ctrl+W, and a word with this.
                let text = match self.shell {
                    Shell::Prompt => "\x08",
                    _ => "\x17",
                };
                self.send(text.into(), cx);
            }
            "deleteWordRight" => self.send("\x1bd".into(), cx),
            "deleteToLineStart" => self.send("\x15".into(), cx),
            "moveToLineStart" => self.send("\x01".into(), cx),
            "moveToLineEnd" => self.send("\x05".into(), cx),
            _ => return false,
        }
        true
    }

    /// A page keeps one line of the last one.
    fn page(&self) -> i64 {
        (i64::from(self.buffer().screen().size().0) - 1).max(1)
    }

    pub(super) fn scroll_by(&mut self, lines: i64, cx: &mut Context<Self>) {
        self.dismiss_suggestions(cx);
        let mut buffer = self.buffer();
        let line = buffer.view().saturating_add_signed(lines);
        buffer.scroll_to(line);
        drop(buffer);
        cx.notify();
    }

    fn walk(&mut self, commands: bool, up: bool, select: bool, cx: &mut Context<Self>) {
        self.dismiss_suggestions(cx);
        if self.full_screen() {
            return;
        }
        let mut walk = std::mem::take(&mut self.walk);
        let mut buffer = self.buffer();
        let place = extent(&mut buffer);
        let line = if commands {
            let lines = buffer.marks().lines();
            walk.command(up, select, &lines, place)
        } else {
            walk.line_by_line(up, select, place)
        };
        buffer.scroll_to(line);
        if let Some((first, last)) = walk.selection(place) {
            buffer.select_lines(first, last);
        }
        drop(buffer);
        self.walk = walk;
        cx.notify();
    }

    /// Scroll to a command and put a frame around it. False if its lines are
    /// gone.
    pub fn show_command(&mut self, command: &Command, cx: &mut Context<Self>) -> bool {
        if self.full_screen() {
            return false;
        }
        let mut walk = std::mem::take(&mut self.walk);
        let mut buffer = self.buffer();
        let place = extent(&mut buffer);
        let there = command.first_line() >= place.oldest;
        if there {
            let line = walk.show(command.typed(), place);
            buffer.scroll_to(line);
        }
        drop(buffer);
        self.walk = walk;
        cx.notify();
        there
    }

    /// No command has a frame any longer. The terminal goes back to a line.
    pub fn leave_command(&mut self, view: Option<u64>, cx: &mut Context<Self>) {
        self.walk = Default::default();
        if let Some(view) = view {
            self.buffer().scroll_to(view);
        }
        cx.notify();
    }

    /// The bar next to the command someone went to, or a frame around it.
    pub(super) fn marked_row(&self, buffer: &Buffer, cx: &App) -> Option<Div> {
        let accent = rgb(crate::theme::palette(cx).accent);
        if let Some(lines) = self.walk.whole() {
            let (view, rows) = (buffer.view(), u64::from(buffer.screen().size().0));
            let row = |line: u64| line.saturating_sub(view).min(rows) as u16;
            let (first, end) = (row(lines.start), row(lines.end));
            return (first < end).then(|| {
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(self.top_of(first))
                    .h(self.look.cell.height * f32::from(end - first))
                    .border_1()
                    .border_color(accent)
            });
        }
        let line = self.walk.line()?.checked_sub(buffer.view())?;
        let row = u16::try_from(line).ok()?;
        (row < buffer.screen().size().0).then(|| {
            div()
                .absolute()
                .left_0()
                .top(self.top_of(row))
                .h(self.look.cell.height)
                .w(px(5.))
                .bg(accent)
        })
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.dismiss_suggestions(cx);
        self.walk = Default::default();
        self.signs = Default::default();
        self.mouse.forget();
        let console = self.through_console();
        self.buffer().clear(console);
        self.refresh_find(true, cx);
        cx.notify();
    }

    /// Commands the shell told about, the last one at the end.
    pub fn commands(&self) -> Vec<Command> {
        self.buffer().marks().commands().to_vec()
    }

    /// Whether the scripts for shells work in it.
    pub fn is_integrated(&self) -> bool {
        self.buffer().marks().integrated
    }

    pub fn running(&self) -> Option<String> {
        self.buffer().marks().running().map(str::to_owned)
    }

    /// The variables that the shell reports.
    pub fn variables(&self) -> Option<std::collections::BTreeMap<String, String>> {
        self.buffer().reported().vars().cloned()
    }

    pub fn folders(&self) -> Vec<String> {
        self.buffer().marks().folders().to_vec()
    }

    pub fn news(&self) -> News {
        self.buffer().marks().news()
    }

    pub fn output(&self, command: &Command) -> Option<String> {
        let mut buffer = self.buffer();
        let top = buffer.top();
        output(buffer.screen_mut(), top, command)
    }

    /// Give text to the shell, which runs its last line too if asked to.
    pub fn run_text(&mut self, text: &str, run: bool, bracketed: bool, cx: &mut Context<Self>) {
        let bracketed = bracketed && self.buffer().screen().bracketed_paste();
        let mut text = if bracketed {
            paste::encode(text, true)
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        if run && !text.ends_with('\r') {
            text.push('\r');
        }
        self.sends();
        self.send(text, cx);
    }

    /// Type a command at the prompt in place of what is there.
    pub fn run_command(&mut self, text: String, run: bool, cx: &mut Context<Self>) {
        // A shell that just started may not have a prompt yet.
        let ran = self.run.as_ref().map(|run| run.ran());
        let patience = ran.map_or(Duration::ZERO, |ran| {
            self.options.patience.saturating_sub(ran)
        });
        if patience.is_zero() || self.typed_text().is_some() {
            return self.type_command(text, run, cx);
        }
        let end = Instant::now() + patience;
        cx.spawn(async move |this, cx| {
            let waits = |this: &Self, _: &App| this.typed_text().is_none() && this.runs();
            while Instant::now() < end && this.read_with(cx, waits).unwrap_or(false) {
                let pause = Duration::from_millis(50);
                cx.background_executor().timer(pause).await;
            }
            let _ = this.update(cx, |this, cx| this.type_command(text, run, cx));
        })
        .detach();
    }

    fn type_command(&mut self, text: String, run: bool, cx: &mut Context<Self>) {
        let empty = self.typed_text().is_some_and(|typed| typed.is_empty());
        if !run || empty {
            // Several lines that only get typed must not run.
            return self.run_text(&text, run, !run, cx);
        }
        self.send("\x03".into(), cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let _ = this.update(cx, |this, cx| this.run_text(&text, run, false, cx));
        })
        .detach();
    }

    pub fn enter_folder(&mut self, folder: &str, run: bool, cx: &mut Context<Self>) {
        let command = self.shell.enter(folder, self.on_windows());
        self.run_command(command, run, cx);
    }

    /// Whether the shell runs a program now.
    pub fn is_busy(&self, ignored: &[String]) -> bool {
        // The server has looked, with the settings of its computer.
        if let Some(there) = self.session.there() {
            return there.far.facts().busy;
        }
        self.pid()
            .is_some_and(|shell| children::runs_something(shell, ignored))
    }

    /// Where the shell started.
    pub fn first_folder(&self) -> Option<&Path> {
        self.restart_dir.as_deref()
    }

    /// Where the shell is now, if it or the system tells.
    pub fn current_folder(&self) -> Option<PathBuf> {
        let told = self.buffer().marks().folder().map(str::to_owned);
        let told = told.and_then(|folder| self.told_folder(&folder));
        // Only the server can say whether it is still there.
        if self.is_far() {
            return told;
        }
        let is_here = |folder: &PathBuf| folder.is_absolute() && folder.is_dir();
        // Another computer can tell its folders too.
        let told = told.filter(is_here);
        told.or_else(|| children::folder(self.pid()?).filter(is_here))
    }

    /// Only the workbench knows how to start this shell again.
    pub fn can_relaunch(&self) -> bool {
        self.restart_dir.is_some()
    }

    /// Nothing gets lost if this shell starts again.
    pub fn untouched(&self) -> bool {
        self.can_relaunch() && self.run.as_ref().is_some_and(|run| !run.touched())
    }

    pub fn relaunch(&mut self, cx: &mut Context<Self>) {
        self.dismiss_suggestions(cx);
        self.session.close();
        cx.emit(Restart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_shells_by_their_program() {
        for (program, windows, shell) in [
            ("pwsh", false, Shell::Pwsh),
            (
                r"C:\Windows\System32\WindowsPowerShell\v1.0\PowerShell.exe",
                true,
                Shell::Pwsh,
            ),
            (r"C:\Windows\System32\cmd.exe", true, Shell::Prompt),
            (r"C:\Program Files\Git\bin\bash.exe", true, Shell::GitBash),
            (r"C:\Windows\System32\bash.exe", true, Shell::Wsl),
            ("wsl.exe", true, Shell::Wsl),
            ("/bin/bash", false, Shell::Bash),
            ("/bin/zsh", false, Shell::Zsh),
            ("/bin/dash", false, Shell::Native),
            ("/usr/bin/fish", false, Shell::Fish),
            ("/usr/bin/cmd", false, Shell::Native),
        ] {
            assert_eq!(
                Shell::named(Path::new(program), windows),
                shell,
                "{program}"
            );
        }
    }

    #[test]
    fn writes_paths_the_way_each_shell_reads_them() {
        use Shell::*;
        for (shell, windows, path, expected) in [
            (Pwsh, true, r"C:\a\b.ps1", r"C:\a\b.ps1"),
            (Pwsh, true, r"C:\it's (1)\b", r"& 'C:\it''s (1)\b'"),
            (Prompt, true, r"C:\a b\c", "\"C:\\a b\\c\""),
            (Prompt, true, "C:\\a\rb", r"C:\ab"),
            (GitBash, true, r"C:\a b\c", "'C:/a b/c'"),
            (Wsl, true, r"C:\a b\c", "'/mnt/c/a b/c'"),
            (Native, false, "/a b/$(c)", "'/a b/(c)'"),
            (Native, false, "/it's", r"'/it'\''s'"),
            (Native, false, "/it's\"", "$'/it\\'s\"'"),
            (Fish, false, "/it's", r"'/it\'s'"),
        ] {
            assert_eq!(shell.quoted(path, windows), expected);
        }
        let folder = Pwsh.enter("/a b", false);
        assert_eq!(folder, "cd '/a b'");
    }

    #[test]
    fn reads_escapes_in_typed_sequences() {
        assert_eq!(sequence(r"a\nb\r\x1b[A\x4"), "a\nb\r\x1b[A\\x4");
        assert_eq!(sequence(r"C:\temp\é\"), r"C:\temp\é\");
    }
}
