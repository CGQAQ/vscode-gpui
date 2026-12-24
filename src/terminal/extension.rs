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
    },
    Exit(Option<u32>),
}

impl gpui::EventEmitter<TerminalEvent> for Terminal {}

impl Terminal {
    pub fn open_extension(
        workspace: &Path,
        config: &Launch,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let cwd = workspace.join(&config.cwd);
        let size = PtySize::default();
        let (mut kind, mut run) = (Shell::default(), None);
        let mut program = program::Program::default();
        let (mut session, changed) = if config.custom {
            // An extension pseudoterminal has no underlying shell or PTY. Feed
            // its output into the same VT parser used by the local session.
            let (input, _) = mpsc::channel();
            let parser = Arc::new(Mutex::new(Buffer::new(
                size.rows,
                size.cols,
                HISTORY,
                input.clone(),
            )));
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
            let shell = config.shell.clone().unwrap_or_else(|| {
                #[cfg(windows)]
                let default = std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
                #[cfg(not(windows))]
                let default = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
                default.into()
            });
            kind = Shell::named(Path::new(&shell), cfg!(windows));
            program = program::Program::named(&shell);
            let integration = config.integration.as_ref().filter(|_| !config.strict);
            run = (!config.task).then(|| {
                let mut command = inheriting(CommandBuilder::new(&shell));
                command.args(&config.args);
                ending::Run::new(&command)
            });
            let program = integration.map_or(&shell, |i| &i.shell);
            let mut command = inheriting(CommandBuilder::new(program));
            command.args(integration.map_or(&config.args, |i| &i.args));
            if config.strict {
                command.env_clear();
            }
            for (name, value) in config
                .env
                .iter()
                .chain(integration.into_iter().flat_map(|i| &i.env))
            {
                match value {
                    Some(value) => command.env(name, value),
                    None => command.env_remove(name),
                }
            }
            let stream = if config.task || integration.is_some() {
                OutputStream::Required
            } else {
                OutputStream::Events(Arc::new(AtomicBool::new(config.data_events)))
            };
            let (session, changed) = Session::spawn(&cwd, size, command, stream)?;
            (session, Some(changed))
        };
        session.task = config.task;
        if let Some(text) = &config.message {
            session.parser.lock().unwrap().process(text.as_bytes());
        }
        let terminal = Self::from_session(None, session, changed, window, cx);
        terminal.update(cx, |term, _| {
            (term.shell, term.run) = (kind, run);
            term.program = program;
            term.links.base = Some(cwd);
        });
        Ok(terminal)
    }

    pub fn pid(&self) -> Option<u32> {
        self.session.child.as_ref()?.process_id()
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

    pub fn write_data(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.session.master.is_none() {
            self.session.parser.lock().unwrap().process(text.as_bytes());
            self.ring(cx);
            self.notice(cx);
            self.refresh_find(false, cx);
            self.follow_prompt(cx);
            cx.notify();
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
