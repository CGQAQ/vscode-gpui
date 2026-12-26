use super::*;
use crate::host::terminals::Launch;

pub enum TerminalEvent {
    Input(String),
    ShellOutput(Vec<u8>),
    ShellInput,
    /// The first prompt with marks is there, so suggestions can work.
    Ready,
    Complete {
        session: u64,
        command_line: String,
        cursor_index: usize,
        explicit: bool,
    },
    CancelCompletion {
        session: u64,
    },
    Links {
        session: u64,
        line: String,
    },
    ActivateLink {
        session: u64,
        link: u64,
    },
    Resize {
        rows: u16,
        columns: u16,
        /// How many rows and columns there is room for. A terminal can have a
        /// size of its own.
        room: (u16, u16),
    },
    Exit(Option<u32>),
}

/// A selection, and whether it is a rectangle.
pub type Selected = (Range<Spot>, bool);

impl gpui::EventEmitter<TerminalEvent> for Terminal {}

impl Terminal {
    /// `old` is what the terminal showed that this one replaces.
    pub fn open_extension(
        workspace: &Path,
        config: &Launch,
        scripts: Option<&integration::Scripts>,
        old: Option<Past>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let cwd = match crate::remote::is(&config.cwd) {
            true => config.cwd.clone(),
            false => workspace.join(&config.cwd),
        };
        let size = old.as_ref().map(Past::size).unwrap_or_default();
        let mut text = match old {
            Some(old) if !config.clear && !old.text.is_empty() => old.text + "\r\n\r\n",
            _ => String::new(),
        };
        text += config.message.as_deref().unwrap_or_default();
        let (mut kind, mut run) = (Shell::default(), None);
        let mut program = program::Program::default();
        let mut loaded = false;
        let (mut session, changed) = if config.custom {
            // An extension pseudoterminal has no underlying shell or PTY. Feed
            // its output into the same VT parser used by the local session.
            let (input, _) = mpsc::channel();
            let lines = HISTORY.max(text.matches('\n').count());
            let mut parser = Buffer::new(size.rows, size.cols, lines, input.clone());
            parser.process(text.as_bytes());
            let parser = Arc::new(Mutex::new(parser));
            (
                Session {
                    task: config.task,
                    stream: OutputStream::Private,
                    master: None,
                    child: None,
                    input,
                    parser,
                },
                None,
            )
        } else {
            // The folder that the extension names is one of this computer.
            crate::remote::here(workspace, "A terminal")?;
            let shell = config.shell.clone().unwrap_or_else(|| {
                #[cfg(windows)]
                let default = std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
                #[cfg(not(windows))]
                let default = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
                default.into()
            });
            kind = Shell::named(Path::new(&shell), cfg!(windows));
            program = program::Program::named(&shell);
            program.args.clone_from(&config.args);
            let start = || match config.bare {
                true => CommandBuilder::new(&shell),
                false => inheriting(CommandBuilder::new(&shell)),
            };
            run = (!config.task).then(|| {
                let mut command = start();
                command.args(&config.args);
                ending::Run::new(&command)
            });
            let mut command = start();
            command.args(&config.args);
            if config.strict {
                command.env_clear();
            }
            for (name, value) in &config.env {
                match value {
                    Some(value) => command.env(name, value),
                    None => command.env_remove(name),
                }
            }
            if !config.task {
                let secret = config.secret.as_deref();
                (command, loaded) = integration::integrate(command, scripts, secret);
            }
            let stream = match config.task {
                true => OutputStream::Required,
                false => OutputStream::events(config.data_events),
            };
            let (session, changed) = Session::spawn_below(&text, &cwd, size, command, stream)?;
            (session, Some(changed))
        };
        session.task = config.task;
        let terminal = Self::from_session(None, session, changed, window, cx);
        terminal.update(cx, |term, _| {
            (term.shell, term.run) = (kind, run);
            term.program = program;
            term.trust(config.secret.clone().filter(|_| loaded));
            term.links.base = Some(cwd);
        });
        Ok(terminal)
    }

    /// The process on this computer. One on another computer has none here,
    /// because its number can belong to any program of this one.
    pub fn pid(&self) -> Option<u32> {
        self.session.child.as_ref()?.process_id()
    }

    /// The number of the process, only to show and to tell it.
    pub fn number(&self) -> Option<u32> {
        match self.session.there() {
            Some(there) => there.far.facts().pid.filter(|_| self.runs()),
            None => self.pid(),
        }
    }

    pub fn runs(&self) -> bool {
        self.session.child.is_some()
    }

    /// What the scripts of the shell sign their reports with. Nothing if the
    /// shell has none.
    pub fn secret(&self) -> Option<&str> {
        self.secret.as_deref()
    }

    /// How many rows and columns it has.
    pub fn grid(&self) -> (u16, u16) {
        self.buffer().screen().size()
    }

    /// What is selected, unless someone still moves the mouse.
    pub fn settled_selection(&self) -> Option<Option<Selected>> {
        if self.selecting() {
            return None;
        }
        let buffer = self.buffer();
        Some(buffer.has_selection().then(|| buffer.selection()))
    }

    /// Type a command as soon as the shell waits for one.
    pub fn run_soon(&mut self, text: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for _ in 0..20 {
                match this.read_with(cx, |this, _| this.typed_text().is_some()) {
                    Ok(false) => {}
                    Ok(true) => break,
                    Err(_) => return,
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(25))
                    .await;
            }
            let _ = this.update(cx, |this, cx| this.run_command(text, true, cx));
        })
        .detach();
    }

    pub fn enable_data_events(&self, enabled: bool) {
        self.session.stream.subscribe(enabled);
    }

    pub fn process_task(&self) -> bool {
        self.session.task && self.session.master.is_some()
    }

    pub fn stop_task(&mut self, cx: &mut Context<Self>) {
        if self.process_task()
            && let Some(stopped) = self.session.close()
        {
            cx.spawn(async move |this, cx| {
                if stopped.recv().await.is_ok() {
                    let _ = this.update(cx, |_, cx| cx.emit(TerminalEvent::Exit(None)));
                }
            })
            .detach();
        }
    }

    /// Text as if the program had printed it.
    pub fn show_data(&mut self, text: &str, cx: &mut Context<Self>) {
        self.session.parser.lock().unwrap().process(text.as_bytes());
        self.ring(cx);
        self.notice(cx);
        self.watch_guesses(cx);
        self.refresh_find(false, cx);
        self.follow_prompt(cx);
        cx.notify();
    }

    /// A task that is done. The next key belongs to the host, which closes
    /// the terminal.
    pub(super) fn is_over(&self) -> bool {
        self.process_task() && !self.session.is_debug() && self.session.child.is_none()
    }

    pub fn write_data(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.session.master.is_none() || self.is_over() {
            self.show_data(text, cx);
        }
    }

    pub fn send_text(&mut self, text: String, cx: &mut Context<Self>) {
        if self.session.master.is_some() {
            self.send(text, cx);
        }
    }

    /// Where the rows are.
    #[cfg(feature = "smoke")]
    pub fn area(&self) -> gpui::Bounds<gpui::Pixels> {
        self.bounds
    }

    /// Show text as if the shell had written it.
    #[cfg(feature = "smoke")]
    pub fn print(&self, text: &str) {
        self.session.parser.lock().unwrap().process(text.as_bytes());
    }

    /// The same, with what happens after output.
    #[cfg(feature = "smoke")]
    pub fn write_more(&mut self, text: &str, cx: &mut Context<Self>) {
        self.print(text);
        self.refresh_links(cx);
    }

    /// How many rows the view is above the newest one.
    #[cfg(feature = "smoke")]
    pub fn scrolled(&self) -> usize {
        self.session.parser.lock().unwrap().screen().scrollback()
    }

    #[cfg(feature = "smoke")]
    pub fn contents(&self) -> String {
        self.session.parser.lock().unwrap().screen().contents()
    }
}
