//! A PTY running the user's shell, drawn as styled rows in the GPUI workbench.
//! Local and extension-owned terminals share the VT renderer. Hiding a
//! terminal preserves its session. A virtual terminal never spawns a shell.
mod actions;
mod answers;
mod buffer;
mod children;
#[cfg(test)]
pub mod conform;
mod contrast;
mod cursor;
mod debug;
mod dropped;
mod echo;
mod ending;
mod extension;
pub mod far;
mod find;
mod fixed;
mod fixes;
mod frames;
mod glyphs;
mod html;
pub mod integration;
mod keys;
mod kitty;
mod links;
mod look;
mod marks;
mod mouse;
pub mod notify;
mod options;
mod past;
mod paste;
mod paths;
mod pictures;
mod plain;
mod program;
mod questions;
mod record;
mod reported;
mod resized;
mod rows;
mod ruler;
mod signal;
mod signs;
mod sticky;
pub mod suggest;
mod targets;
mod win32;
pub use actions::{Shell, sequence};
pub(crate) use contrast::readable;
pub use echo::WITHOUT as SLOW;
pub use ending::End;
pub use extension::{Selected, TerminalEvent};
pub use fixed::count as fixed_count;
pub use fixes::Fix;
pub use integration::PATH_PREFIX;
pub use links::Listed;
pub use look::Look;
pub use marks::Command;
pub use options::Options;
pub use past::Past;
pub use paths::Place;
pub use plain::Plain;
pub use program::About;
pub use record::Recording;
pub(crate) use ruler::styled as bar_look;
pub use signal::SIGNALS;
pub use sticky::IGNORED;
pub use targets::{SCHEMES, Target};

use crate::{theme::terminal::Colors, workbench::clipboard};
use buffer::{Buffer, HISTORY, Spot};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Entity, FocusHandle, Focusable, FontStyle,
    FontWeight, KeyDownEvent, KeyUpEvent, Keystroke, ModifiersChangedEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollEvent, Size, Window, canvas, div,
    prelude::*, px, rgb,
};
use gpui_kit::component::{ActiveTheme, input};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde_json::{Value, json};
use std::{
    io::{ErrorKind, Read, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};
use vt100::Screen;

struct Replies {
    input: mpsc::Sender<String>,
    /// How many lines are kept above the screen.
    history: usize,
    /// How a program wants the cursor to look.
    cursor: cursor::Wanted,
    /// The bell rang since someone looked.
    rang: bool,
    /// What a program wants the terminal to be called.
    title: String,
    /// That, the folder or the running command can be new.
    told: bool,
    prompt: suggest::Prompt,
    marks: marks::Marks,
    anchors: links::Anchors,
    kitty: kitty::Kitty,
    /// The console of Windows wants to know all about keys.
    console: bool,
    facts: questions::Facts,
    notes: notify::Notes,
    reported: reported::Reported,
}

impl vt100::Callbacks for Replies {
    fn audible_bell(&mut self, _: &mut Screen) {
        self.rang = true;
    }

    fn set_window_title(&mut self, _: &mut Screen, title: &[u8]) {
        self.title = program::asked(title);
        self.told = true;
    }

    fn unhandled_osc(&mut self, screen: &mut Screen, params: &[&[u8]]) {
        // Rows count from the newest ones here, wherever someone scrolled to.
        let view = screen.scrollback();
        screen.set_scrollback(0);
        self.prompt.osc(screen, params);
        self.marks.osc(screen, params);
        self.anchors.osc(screen, self.marks.top, params);
        screen.set_scrollback(view);
        self.reported.osc(params);
        if let Some(answer) = self.notes.osc(params) {
            let _ = self.input.send(answer);
        }
        self.told = true;
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        prefix: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        suffix: char,
    ) {
        if let Some(wanted) = win32::asked(prefix, params, suffix) {
            self.console = wanted;
            return;
        }
        let answer = match suffix {
            'u' => self.kitty.read(prefix, params, screen.alternate_screen()),
            _ => questions::answer(screen, self.facts, prefix, params, suffix),
        };
        if let Some(answer) = answer {
            let _ = self.input.send(answer);
        } else if prefix.is_none()
            && suffix == 'J'
            && params == [&[3_u16]]
            && !screen.alternate_screen()
        {
            buffer::rebuild(screen, self.history, 0);
            self.marks.forgot = true;
        } else if prefix == Some(b' ') && suffix == 'q' {
            let number = params.first().and_then(|param| param.first());
            self.cursor = cursor::wanted(number.copied().unwrap_or(0));
        }
    }
}

/// Where the program of a terminal runs.
enum Master {
    Here(Console),
    There(far::There),
}

impl Master {
    fn resize(&self, size: PtySize) -> anyhow::Result<()> {
        match self {
            Self::Here(console) => console.resize(size)?,
            Self::There(there) => there.far.resize(size),
        }
        Ok(())
    }
}

/// The two ends of a program that has started.
struct Ends {
    master: Master,
    child: Box<dyn Child + Send + Sync>,
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    slave: Option<Box<dyn portable_pty::SlavePty + Send>>,
}

#[cfg(not(windows))]
type Console = Box<dyn MasterPty + Send>;

// ConPTY keeps the output pipe open even after the shell has exited. Let a
// waiter own the console so it closes on exit, while the reader continues
// draining the last bytes and the UI can still resize a live terminal.
#[cfg(windows)]
struct Console(std::sync::Weak<Mutex<Box<dyn MasterPty + Send>>>);

#[cfg(windows)]
impl Console {
    fn watch(master: Box<dyn MasterPty + Send>, child: &dyn Child) -> anyhow::Result<Self> {
        use std::os::windows::io::{AsRawHandle, BorrowedHandle};
        use windows::Win32::{
            Foundation::HANDLE,
            System::Threading::{INFINITE, WaitForSingleObject},
        };
        let handle = child
            .as_raw_handle()
            .ok_or_else(|| anyhow::anyhow!("Missing terminal process handle"))?;
        // SAFETY: child owns the handle while we duplicate it for the waiter.
        let process = unsafe { BorrowedHandle::borrow_raw(handle) }.try_clone_to_owned()?;
        let master = Arc::new(Mutex::new(master));
        let weak = Arc::downgrade(&master);
        thread::spawn(move || {
            // SAFETY: the process handle remains owned until the wait completes.
            unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), INFINITE) };
            drop(master);
        });
        Ok(Self(weak))
    }

    fn resize(&self, size: PtySize) -> anyhow::Result<()> {
        if let Some(master) = self.0.upgrade() {
            master.lock().unwrap().resize(size)?;
        }
        Ok(())
    }
}

// Terminals of the debugger never forward bytes, and tasks forward all of
// them. All others only tell what the shell integration reports, and the rest
// as long as the extension host wants it.
#[derive(Clone)]
enum OutputStream {
    Private,
    Required,
    Events(Arc<AtomicBool>),
}

impl OutputStream {
    fn events(enabled: bool) -> Self {
        Self::Events(Arc::new(AtomicBool::new(enabled)))
    }

    fn enabled(&self) -> bool {
        match self {
            Self::Private => false,
            Self::Required => true,
            Self::Events(flag) => flag.load(Ordering::Relaxed),
        }
    }

    fn subscribe(&self, enabled: bool) {
        if let Self::Events(flag) = self {
            flag.store(enabled, Ordering::Relaxed);
        }
    }
}

struct Session {
    task: bool,
    stream: OutputStream,
    master: Option<Master>,
    child: Option<Box<dyn Child + Send + Sync>>,
    input: mpsc::Sender<String>,
    parser: Arc<Mutex<Buffer>>,
}

/// A program of a terminal, with the variables that all of them get.
pub fn inheriting(mut command: CommandBuilder) -> CommandBuilder {
    for (name, value) in crate::shell_env::vars() {
        command.env(name, value);
    }
    command
}

impl Session {
    #[cfg(test)]
    fn spawn(
        root: &Path,
        size: PtySize,
        command: CommandBuilder,
        stream: OutputStream,
    ) -> anyhow::Result<(Self, async_channel::Receiver<Vec<u8>>)> {
        Self::spawn_below("", root, size, command, stream)
    }

    /// The terminal shows a text before all that the program prints.
    fn spawn_below(
        text: &str,
        root: &Path,
        size: PtySize,
        mut command: CommandBuilder,
        stream: OutputStream,
    ) -> anyhow::Result<(Self, async_channel::Receiver<Vec<u8>>)> {
        Self::terminal_env(&mut command);
        Self::spawn_pty(text, root, size, command, stream)
    }

    fn terminal_env(command: &mut CommandBuilder) {
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("TERM_PROGRAM", "code-gpui");
    }

    fn spawn_pty(
        text: &str,
        root: &Path,
        size: PtySize,
        mut command: CommandBuilder,
        stream: OutputStream,
    ) -> anyhow::Result<(Self, async_channel::Receiver<Vec<u8>>)> {
        crate::remote::here(root, "A terminal")?;
        anyhow::ensure!(root.is_dir(), "Terminal working directory is unavailable");
        let pair = native_pty_system().openpty(size)?;
        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        command.cwd(root);
        let child = pair.slave.spawn_command(command)?;
        let master = pair.master;
        #[cfg(windows)]
        let master = match Console::watch(master, child.as_ref()) {
            Ok(master) => master,
            Err(error) => {
                let mut child = child;
                stop_task_tree(child.as_ref());
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        let ends = Ends {
            master: Master::Here(master),
            child,
            reader,
            writer,
            slave: Some(pair.slave),
        };
        Ok(Self::run(text, size, ends, stream))
    }

    /// Show what a program prints, and give it what somebody types.
    fn run(
        text: &str,
        size: PtySize,
        ends: Ends,
        stream: OutputStream,
    ) -> (Self, async_channel::Receiver<Vec<u8>>) {
        let Ends {
            master,
            child,
            reader,
            writer,
            slave,
        } = ends;
        let (input, keys) = mpsc::channel::<String>();
        let lines = HISTORY.max(text.matches('\n').count());
        let mut parser = Buffer::new(size.rows, size.cols, lines, input.clone());
        parser.process(text.as_bytes());
        let parser = Arc::new(Mutex::new(parser));
        let changed = Self::pump(slave, reader, writer, keys, parser.clone(), stream.clone());
        let session = Self {
            task: false,
            stream,
            master: Some(master),
            child: Some(child),
            input,
            parser,
        };
        (session, changed)
    }

    // Keep PTY reads, ANSI parsing, and potentially blocking writes off
    // the UI thread. One pending redraw covers all buffered output.
    fn pump(
        slave: Option<Box<dyn portable_pty::SlavePty + Send>>,
        mut reader: Box<dyn Read + Send>,
        mut writer: Box<dyn Write + Send>,
        keys: mpsc::Receiver<String>,
        output: Arc<Mutex<Buffer>>,
        stream: OutputStream,
    ) -> async_channel::Receiver<Vec<u8>> {
        let (invalidate, changed) = async_channel::bounded(if stream.enabled() { 32 } else { 1 });
        thread::spawn(move || {
            let mut buf = [0; 8192];
            let mut frames = frames::Frames::default();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(len) => {
                        let told = match &stream {
                            OutputStream::Private => vec![],
                            _ => frames.pick(&buf[..len], stream.enabled()),
                        };
                        output.lock().unwrap().process(&buf[..len]);
                        // Preserve boundaries and backpressure off the UI
                        // thread, without copying output nobody asked for.
                        if !told.is_empty() {
                            if invalidate.send_blocking(told).is_err() {
                                break;
                            }
                        } else if matches!(
                            invalidate.try_send(Vec::new()),
                            Err(async_channel::TrySendError::Closed(_))
                        ) {
                            break;
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });
        thread::spawn(move || {
            // A fast child can leave us with the last slave descriptor.
            // On macOS closing it waits for the master to drain, then
            // discards unread output. Start the reader first and let this
            // thread close the slave without blocking the UI or reader.
            drop(slave);
            for text in keys {
                if writer.write_all(text.as_bytes()).is_err() {
                    break;
                }
            }
        });
        changed
    }

    fn close(&mut self) -> Option<async_channel::Receiver<()>> {
        let mut child = self.child.take()?;
        let task = self.task && !(cfg!(unix) && self.is_debug());
        // A private debug terminal owns the whole PTY session. Its leader
        // can already be a zombie while a descendant still holds the PTY.
        // Signal the group while we still own its unreaped leader PID.
        #[cfg(unix)]
        if self.is_debug() {
            debug::terminate_group(child.as_ref());
        }
        let (done, stopped) = async_channel::bounded(1);
        // Some platforms give the shell a grace period after SIGHUP.
        thread::spawn(move || {
            if let Ok(None) = child.try_wait() {
                if task {
                    stop_task_tree(child.as_ref());
                }
                let _ = child.kill();
            }
            let _ = child.wait();
            let _ = done.try_send(());
        });
        Some(stopped)
    }
}

// A task can own a shell and a compiler, or an entire watch pipeline.
// Only target the private session created for this child by portable-pty.
#[cfg(unix)]
fn stop_task_tree(child: &dyn Child) {
    let Some(pid) = child
        .process_id()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n > 1)
    else {
        return;
    };
    // SAFETY: the unreaped child owns its PID. Verify the session and
    // process group before addressing its descendants.
    unsafe {
        if libc::getsid(pid) == pid && libc::getpgid(pid) == pid {
            libc::killpg(pid, libc::SIGTERM);
            std::thread::sleep(std::time::Duration::from_millis(250));
            libc::killpg(pid, libc::SIGKILL);
        }
    }
}

#[cfg(windows)]
fn stop_task_tree(child: &dyn Child) {
    use std::os::windows::process::CommandExt;
    if let (Some(root), Some(pid)) = (std::env::var_os("SystemRoot"), child.process_id()) {
        let _ =
            std::process::Command::new(PathBuf::from(root).join("System32").join("taskkill.exe"))
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(0x08000000)
                .status();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

type Position = (u16, u16);

pub struct Restart;
impl gpui::EventEmitter<Restart> for Terminal {}

/// What only the workbench can do.
pub enum Wish {
    /// Open the menu of the terminal here.
    Menu(Point<Pixels>),
    /// Never ask again before several lines are pasted.
    NoWarning,
    /// The bell rang.
    Ring,
    /// Its name can be another one now.
    Named,
    /// Something about the suggestions.
    Suggest(suggest::Ask),
    /// Open the menu of the chosen command here, or a longer one.
    Command(Point<Pixels>, bool),
    /// Something can be tried after the last command.
    Fixable,
    /// Offer that here.
    Fixes(Point<Pixels>),
    /// Open the menu of the command that stays above its output.
    Sticky(Point<Pixels>),
    /// Go where a link leads.
    Open(Target),
    /// Something that a program wants to show, or not any more.
    Note(notify::Note),
    /// The program ended by itself.
    Ended(End),
    /// The program of another computer has got its number.
    Started,
}
impl gpui::EventEmitter<Wish> for Terminal {}

pub struct Terminal {
    restart_dir: Option<PathBuf>,
    shell: Shell,
    program: program::Program,
    /// Not for tasks and the debugger, which tell by themselves how they ended.
    run: Option<ending::Run>,
    /// What the scripts of the shell sign their reports with.
    secret: Option<String>,
    /// Keys that a program wants to hear about when they come up.
    held: Vec<String>,
    /// The keys that are held with others, as the console knows them.
    modifiers: gpui::Modifiers,
    /// What it showed before the shell began.
    past: Option<Past>,
    focus: FocusHandle,
    session: Session,
    /// Counts the shells that ran here. The end of an earlier one can be
    /// noticed after the next one began.
    turn: usize,
    /// Where the rows are. They can be larger than their place.
    bounds: Bounds<Pixels>,
    place: Bounds<Pixels>,
    fixed: fixed::Fixed,
    look: Look,
    scroll_remainder: f32,
    mouse: mouse::Mouse,
    options: Options,
    blink: cursor::Blink,
    guesses: echo::Watch,
    walk: marks::Walk,
    links: links::Links,
    signs: signs::Signs,
    resized: resized::Resized,
    suggest: suggest::Suggest,
    find: Option<find::Find>,
    bright_bold: bool,
}

impl Terminal {
    pub fn open(
        root: &Path,
        command: CommandBuilder,
        scripts: Option<&integration::Scripts>,
        past: Option<Past>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let (shell, run) = (Shell::of(&command), ending::Run::new(&command));
        let program = program::Program::new(&command);
        let secret = integration::secret();
        let (command, loaded) = integration::integrate(command, scripts, secret.as_deref());
        let size = past.as_ref().map(Past::size).unwrap_or_default();
        let text = past
            .as_ref()
            .map(|past| past.replay(size.rows, cfg!(windows)));
        let text = text.unwrap_or_default();
        let (session, changed) =
            Session::spawn_below(&text, root, size, command, OutputStream::events(false))?;
        let terminal =
            Self::from_session(Some(root.to_owned()), session, Some(changed), window, cx);
        terminal.update(cx, |term, _| {
            (term.shell, term.run) = (shell, Some(run));
            (term.program, term.past) = (program, past);
            term.trust(secret.filter(|_| loaded));
        });
        Ok(terminal)
    }

    pub fn restart(
        &mut self,
        command: CommandBuilder,
        scripts: Option<&integration::Scripts>,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let Some(root) = &self.restart_dir else {
            return Ok(());
        };
        if self.session.child.is_some() {
            return Ok(());
        }
        let (shell, run) = (Shell::of(&command), ending::Run::new(&command));
        let program = program::Program::new(&command);
        let secret = integration::secret();
        let (command, loaded) = integration::integrate(command, scripts, secret.as_deref());
        let size = self.size();
        let text = match self.past.as_ref().filter(|_| self.untouched()) {
            Some(past) => past.replay(size.rows, cfg!(windows)),
            None => String::new(),
        };
        let stream = self.session.stream.clone();
        let (session, changed) = Session::spawn_below(&text, root, size, command, stream)?;
        self.replace_session(session, text.is_empty(), cx);
        (self.shell, self.run) = (shell, Some(run));
        self.program = program;
        self.trust(secret.filter(|_| loaded));
        self.follow_session(changed, cx);
        Ok(())
    }

    fn replace_session(&mut self, session: Session, anew: bool, cx: &mut Context<Self>) {
        if anew {
            self.past = None;
        }
        self.drop_pictures(cx);
        self.session = session;
        self.turn += 1;
    }

    fn follow_session(
        &mut self,
        changed: async_channel::Receiver<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        self.prepare_buffer();
        self.mouse.forget();
        self.restart_suggestions(cx);
        self.walk = Default::default();
        self.signs = Default::default();
        self.refresh_find(true, cx);
        Self::watch(changed, self.turn, cx);
        cx.notify();
    }

    /// What the scripts of the shell sign their reports with.
    fn trust(&mut self, secret: Option<String>) {
        let mut buffer = self.buffer();
        buffer.reported().secret.clone_from(&secret);
        buffer.marks().secret.clone_from(&secret);
        drop(buffer);
        self.secret = secret;
    }

    /// The graphics card keeps pictures until someone says that they can go.
    fn drop_pictures(&self, cx: &mut App) {
        let gone = self.buffer().pictures.end();
        for image in gone {
            cx.drop_image(image, None);
        }
    }

    /// Rows and columns follow when it is drawn next.
    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.look != look {
            self.look = look;
            self.prepare_buffer();
            cx.notify();
        }
    }

    pub fn set_bright_bold(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.bright_bold != enabled {
            self.bright_bold = enabled;
            cx.notify();
        }
    }

    fn from_session(
        restart_dir: Option<PathBuf>,
        session: Session,
        changed: Option<async_channel::Receiver<Vec<u8>>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let font = gpui::font(cx.theme().mono_font_family.clone());
        let look = Look::new(font, FontWeight::BOLD, 13., 1., |_| Value::Null, cx);
        cx.new(|cx| {
            if let Some(changed) = changed {
                Self::watch(changed, 0, cx);
                #[cfg(unix)]
                if session.is_debug() {
                    Self::monitor_debug_group(cx);
                }
            }
            cx.on_release(|this: &mut Self, cx| this.drop_pictures(cx))
                .detach();
            let focus = cx.focus_handle().tab_stop(true);
            cx.on_blur(&focus, window, |this, _, cx| this.dismiss_suggestions(cx))
                .detach();
            Self {
                restart_dir,
                shell: Shell::default(),
                program: Default::default(),
                run: None,
                secret: None,
                held: vec![],
                modifiers: Default::default(),
                past: None,
                focus,
                suggest: Default::default(),
                session,
                turn: 0,
                bounds: Bounds::default(),
                place: Bounds::default(),
                fixed: Default::default(),
                look,
                scroll_remainder: 0.,
                mouse: Default::default(),
                options: Options::default(),
                blink: Default::default(),
                guesses: None,
                walk: Default::default(),
                links: links::Links::default(),
                signs: Default::default(),
                resized: Default::default(),
                find: None,
                bright_bold: true,
            }
        })
    }

    fn watch(changed: async_channel::Receiver<Vec<u8>>, turn: usize, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Ok(data) = changed.recv().await {
                if this
                    .update(cx, |this, cx| {
                        if this.turn != turn {
                            return;
                        }
                        this.watch_guesses(cx);
                        this.refresh_find(false, cx);
                        this.refresh_links(cx);
                        this.follow_prompt(cx);
                        this.record_prompt();
                        this.find_fixes(cx);
                        this.ring(cx);
                        this.notice(cx);
                        if !data.is_empty() {
                            cx.emit(TerminalEvent::ShellOutput(data));
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            // EOF can precede the actual process exit. A task may still be
            // finishing its work after closing stdio. Keep it cancellable
            // and report the real exit status before starting dependencies.
            // Others get half a second to do that.
            let mut rounds = 0;
            loop {
                rounds += 1;
                let waiting = this.update(cx, |this, cx| {
                    if this.turn != turn {
                        return false;
                    }
                    // Explicit cancellation owns the child until the process
                    // has been reaped. EOF can arrive before that completes.
                    if this.session.task && this.session.child.is_none() {
                        return false;
                    }
                    #[cfg(unix)]
                    if this.session.is_debug()
                        && let Some(child) = this.session.child.as_ref()
                        && debug::group_running(child.as_ref())
                    {
                        return true;
                    }
                    let status = this.session.child.as_mut().map(|child| child.try_wait());
                    let patient = this.session.task || this.run.is_some() && rounds < 25;
                    if patient && matches!(status, Some(Ok(None))) {
                        return true;
                    }
                    let stopped = status.is_none();
                    let code = status
                        .and_then(Result::ok)
                        .flatten()
                        .map(|status| status.exit_code());
                    if this.session.is_debug() && code.is_some() {
                        // try_wait already reaped the process. Never signal a reused ID.
                        this.session.child.take();
                    } else {
                        this.session.close();
                    }
                    cx.emit(TerminalEvent::Exit(code));
                    let far = this.session.there().map(|there| &there.far);
                    // The text stays, and the user can start it again.
                    let goes = !stopped && !far.is_some_and(|far| far.is_lost());
                    if let Some(run) = this.run.as_ref().filter(|_| goes) {
                        let problem = far.and_then(|far| far.problem());
                        cx.emit(Wish::Ended(match problem {
                            Some(problem) => End::failed(problem),
                            None => run.end(code),
                        }));
                    }
                    cx.notify();
                    false
                });
                if !matches!(waiting, Ok(true)) {
                    return;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(20))
                    .await;
            }
        })
        .detach();
    }

    fn resize(&mut self, place: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.place = place;
        self.bounds = self.lay_out();
        let size = self.size();
        let room = self.room();
        let resized = TerminalEvent::Resize {
            rows: size.rows,
            columns: size.cols,
            room,
        };
        let moved = std::mem::replace(&mut self.fixed.room, room) != room;
        let mut parser = self.session.parser.lock().unwrap();
        if parser.screen().size() == (size.rows, size.cols) {
            if moved {
                cx.emit(resized);
            }
            return;
        }
        if let Some(master) = &self.session.master {
            let _ = master.resize(size);
        }
        cx.emit(resized);
        parser.resize(size.rows, size.cols);
        drop(parser);
        self.tell_size(size, cx);
        self.dismiss_suggestions(cx);
        self.refresh_find(false, cx);
        self.mouse.forget();
        let weak = cx.weak_entity();
        window.on_next_frame(move |_, cx| {
            let _ = weak.update(cx, |_, cx| cx.notify());
        });
    }

    fn buffer(&self) -> MutexGuard<'_, Buffer> {
        self.session.parser.lock().unwrap()
    }

    fn position(&self, point: Point<Pixels>) -> Position {
        let local = point - self.bounds.origin;
        let size = self.size();
        let row = ((local.y / self.look.cell.height) as u16).min(size.rows - 1);
        let col = ((local.x / self.look.cell.width).round() as u16).min(size.cols);
        (row, col)
    }

    fn spot(&self, point: Point<Pixels>) -> Spot {
        let (row, col) = self.position(point);
        (self.buffer().view() + u64::from(row), col)
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        if self.restart_dir.is_some() && self.session.child.is_none() && key == "enter" {
            // A restart is a new launch. Revalidate the profile, folder and
            // trust in the workbench instead of replaying stale commands.
            cx.emit(Restart);
            cx.stop_propagation();
            return;
        }
        let kind = match event.is_held {
            true => kitty::Event::Repeat,
            false => kitty::Event::Press,
        };
        if self.press_key(stroke, kind, cx) {
            cx.stop_propagation();
        }
    }

    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let Some(ix) = self.held.iter().position(|key| *key == stroke.key) else {
            return;
        };
        self.held.remove(ix);
        let (mode, wishes) = self.key_mode();
        if self.tells_console(wishes) {
            if let Some(text) = win32::encode(stroke, false) {
                self.tell(text, cx);
            }
            return;
        }
        if let Some(text) = kitty::encode(stroke, mode, wishes, kitty::Event::Release) {
            self.tell(text, cx);
        }
    }

    /// Send a key to the shell. False if it means nothing there.
    pub fn type_key(&mut self, stroke: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        self.press_key(stroke, kitty::Event::Press, cx)
    }

    fn key_mode(&self) -> (keys::Mode, u8) {
        let buffer = self.buffer();
        let mode = keys::Mode {
            application_cursor: buffer.screen().application_cursor(),
            alt_types: cfg!(target_os = "macos") && !self.options.option_is_meta,
            alt_gr: cfg!(windows),
        };
        (mode, buffer.key_wishes())
    }

    /// Whether keys go to the console of Windows as they are.
    fn tells_console(&self, wishes: u8) -> bool {
        wishes == 0 && self.options.win32 && self.buffer().console()
    }

    fn modifiers_changed(&mut self, now: gpui::Modifiers, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.modifiers, now);
        if self.tells_console(self.key_mode().1) {
            let text = win32::changed(before, now);
            if !text.is_empty() {
                self.tell(text, cx);
            }
        }
    }

    fn press_key(
        &mut self,
        stroke: &gpui::Keystroke,
        kind: kitty::Event,
        cx: &mut Context<Self>,
    ) -> bool {
        let (mode, wishes) = self.key_mode();
        let plain = kitty::encode(stroke, mode, wishes, kind);
        let raw = (self.tells_console(wishes))
            .then(|| win32::encode(stroke, true))
            .flatten();
        if wishes == 0 && raw.is_none() {
            self.held.clear();
        } else if !self.held.contains(&stroke.key) {
            self.held.push(stroke.key.clone());
        }
        match (raw, plain) {
            // The rest of the terminal goes by what the key usually is.
            (raw, Some(plain)) => self.typed_input(raw.unwrap_or_else(|| plain.clone()), plain, cx),
            (Some(raw), None) => self.tell(raw, cx),
            (None, None) => return false,
        }
        true
    }

    /// PowerShell has actions for some keys that only our script can bind.
    pub fn names_keys(&self) -> bool {
        self.options.win32 && self.has_prompts()
    }

    /// Something that a program asked for. It is no input of a person.
    fn tell(&mut self, text: String, cx: &mut Context<Self>) {
        match self.session.master {
            Some(_) => drop(self.session.input.send(text)),
            None => cx.emit(TerminalEvent::Input(text)),
        }
    }

    fn copy(&mut self, _: &input::Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(cx);
    }

    fn paste(&mut self, _: &input::Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(window, cx);
    }

    pub fn set_options(&mut self, options: Options, cx: &mut Context<Self>) {
        if self.options != options {
            self.options = options;
            cx.notify();
        }
        self.prepare_buffer();
    }

    /// A new shell gets a new buffer.
    fn prepare_buffer(&self) {
        let mut buffer = self.buffer();
        buffer.keep(self.options.history);
        buffer.set_tab(self.options.tab);
        buffer.answers.set(&self.options.answers);
        buffer.allow(self.options.pictures, self.options.kitty, self.look.cell);
        buffer.notes().on = self.options.notes;
        buffer.pictures.through_console = self.through_console();
        buffer.answers.redraws = self.on_windows();
        let far = self.session.there().is_some();
        buffer.echo.follow(&self.options.echo, far);
    }

    /// Tell when a program rang the bell.
    fn ring(&mut self, cx: &mut Context<Self>) {
        if self.buffer().rang() {
            cx.emit(Wish::Ring);
        }
    }

    fn send(&mut self, text: String, cx: &mut Context<Self>) {
        self.forget_typing(cx);
        self.write(text, cx);
    }

    /// Keeps the list of suggestions.
    fn write(&mut self, text: String, cx: &mut Context<Self>) {
        self.write_as(text.clone(), &text, cx);
    }

    /// The text can be a sequence that means something shorter.
    fn write_as(&mut self, text: String, means: &str, cx: &mut Context<Self>) {
        self.walk = Default::default();
        self.signs.leave();
        self.blink.restart();
        self.typed_here();
        let names = self.names();
        let mut buffer = self.buffer();
        buffer.typed(means);
        buffer.guess(means, &names, Instant::now());
        drop(buffer);
        self.watch_guesses(cx);
        if let Some(run) = &mut self.run {
            run.typed(means);
        }
        if self.session.master.is_some() && !self.is_over() {
            if !self.session.task {
                // Never forward typed secrets.
                cx.emit(TerminalEvent::ShellInput);
            }
            let _ = self.session.input.send(text);
        } else {
            cx.emit(TerminalEvent::Input(text));
        }
        cx.notify();
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let line = self.look.cell.height;
        let delta = self.slide(event.delta.pixel_delta(line));
        self.scroll_remainder += delta.y / line;
        let delta = self.scroll_remainder.trunc() as isize;
        self.scroll_remainder -= delta as f32;
        if delta != 0 {
            self.dismiss_suggestions(cx);
            let mut parser = self.session.parser.lock().unwrap();
            let screen = parser.screen_mut();
            screen.set_scrollback(screen.scrollback().saturating_add_signed(delta));
            drop(parser);
            cx.notify();
        }
        cx.stop_propagation();
    }
}

impl Focusable for Terminal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let closed = self.restart_dir.is_some() && self.session.child.is_none();
        self.follow_cursor();
        self.bounds = self.lay_out();
        let hidden = self.place.origin - self.bounds.origin;
        let cursor = self.cursor(window, cx).filter(|_| !closed);
        let colors = cx.global::<crate::theme::Active>().terminal;
        let mut parser = self.session.parser.lock().unwrap();
        for image in parser.pictures.take_gone() {
            let _ = window.drop_image(image);
        }
        let sticky = self.sticky(&mut parser, colors);
        let sticky = sticky.map(|shown| self.sticky_view(shown, cx));
        let signs = self.sign_views(&mut parser, cx);
        let ruler = self.ruler(&mut parser, cx);
        let link = self.shown_link(&mut parser, cx);
        let hint = link
            .as_ref()
            .and_then(|link| self.link_hint_view(link, window, cx));
        let anchors = self.anchors_in_view(&mut parser);
        let screen = parser.screen();
        let focused = self.focus.is_focused(window);
        let picked = parser.picked();
        let marked = self.marked_row(&parser, cx);
        let paint = rows::Paint {
            colors,
            focused,
            cursor,
            link: link.as_ref().map(|link| link.cells.clone()),
            anchors,
            picked,
            pictures: parser.pictures.shown(),
        };
        let guessed = parser.guessed_row();
        let rows = self.rows(screen, &paint, guessed.as_ref());
        let surface = div()
            .size_full()
            .overflow_hidden()
            .relative()
            .px(px(16.))
            .pt(px(5.))
            .pb(px(self.room_below()))
            .bg(rgb(colors.bg))
            .text_color(rgb(colors.fg))
            .font(self.look.font.clone())
            .text_size(self.look.size)
            .line_height(self.look.cell.height)
            .whitespace_nowrap()
            .key_context("Terminal")
            .track_focus(&self.focus)
            .on_children_prepainted(cx.processor(
                |this, bounds: Vec<Bounds<Pixels>>, window, cx| this.resize(bounds[0], window, cx),
            ))
            .id("terminal-surface")
            .role(gpui::Role::Terminal)
            .aria_label("Terminal")
            .cursor(CursorStyle::IBeam)
            .when(link.is_some(), |el| el.cursor_pointer())
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if !over {
                    this.hover_links(None, cx);
                    this.hover_command(None, cx);
                }
            }))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_scroll(cx.listener(Self::scroll))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::middle_click))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_click))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                this.hover_command(Some(e.position), cx);
                this.arm_links(e.modifiers, cx);
                if !this.selecting() {
                    this.hover_links(this.link_position(e.position), cx);
                }
            }))
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, cx| {
                this.arm_links(e.modifiers, cx);
                this.modifiers_changed(e.modifiers, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e, _, cx| this.release(e, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, e, _, cx| this.release(e, cx)),
            )
            .child(
                div().size_full().overflow_hidden().child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, cx| rows.paint(bounds.origin - hidden, w, cx),
                    )
                    .size_full(),
                ),
            )
            .children(signs)
            .children(marked)
            .children(self.follow_mouse(cx))
            .when(closed, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .w_full()
                        .px(px(16.))
                        .bg(rgb(crate::theme::named(
                            cx,
                            "editorWidget.background",
                            colors.bg,
                        )))
                        .text_color(rgb(crate::theme::named(
                            cx,
                            "editorWidget.foreground",
                            colors.bg,
                        )))
                        .child("Shell exited. Press Enter to restart."),
                )
            });
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .child(surface)
            .children(sticky)
            .children(ruler)
            .children(self.sideways_bar(cx))
            .children(hint)
            .children(self.size_label(cx))
            .children(self.find_widget(screen, cx))
            .children(self.suggestion_widget(cx))
            .on_action(
                cx.listener(|this, _: &input::Search, w, cx| this.find_command("focusFind", w, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_real_pty_in_the_requested_directory() {
        use std::time::{Duration, Instant};

        let root = tempfile::tempdir().unwrap();
        let path = crate::workspace::canonicalize(root.path()).unwrap();
        let size = PtySize {
            cols: 256,
            ..Default::default()
        };
        // Avoid shell startup scripts. Exercise early sendText on ConPTY.
        #[cfg(unix)]
        let command = CommandBuilder::new("/bin/pwd");
        #[cfg(windows)]
        let command = {
            let mut command = CommandBuilder::new("cmd.exe");
            command.args(["/d", "/q"]);
            command
        };
        let (session, changed) =
            Session::spawn(&path, size, command, OutputStream::Private).unwrap();
        #[cfg(windows)]
        session.input.send("cd\rexit\r".to_string()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !changed.is_closed() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let contents = session.parser.lock().unwrap().screen().contents();
        assert!(changed.is_closed(), "Terminal did not close: {contents:?}");
        assert!(
            changed.try_recv().unwrap().is_empty(),
            "private terminal output was forwarded"
        );
        #[cfg(windows)]
        assert!(
            contents
                .lines()
                .any(|line| line.eq_ignore_ascii_case(&path.to_string_lossy())),
            "{contents:?}"
        );
        #[cfg(unix)]
        assert_eq!(contents, path.to_string_lossy());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn queued_output_survives_the_last_slave_close() {
        use std::os::unix::fs::OpenOptionsExt;
        use std::time::{Duration, Instant};

        // Reproduce the short-lived-child race deterministically. Write
        // through a second slave descriptor and close it before the session
        // starts, leaving only the parent's descriptor and queued output.
        let size = PtySize::default();
        let pair = native_pty_system().openpty(size).unwrap();
        let mut child = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NOCTTY)
            .open(pair.master.tty_name().unwrap())
            .unwrap();
        child.write_all(b"early output").unwrap();
        drop(child);

        let (input, keys) = mpsc::channel();
        let parser = Arc::new(Mutex::new(Buffer::new(size.rows, size.cols, 10, input)));
        let changed = Session::pump(
            Some(pair.slave),
            pair.master.try_clone_reader().unwrap(),
            pair.master.take_writer().unwrap(),
            keys,
            parser.clone(),
            OutputStream::Required,
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while !changed.is_closed() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(changed.is_closed(), "last slave did not close");
        let mut bytes = Vec::new();
        while let Ok(chunk) = changed.try_recv() {
            bytes.extend_from_slice(&chunk);
        }
        assert_eq!(bytes, b"early output");
        assert_eq!(parser.lock().unwrap().screen().contents(), "early output");
    }

    #[cfg(unix)]
    #[test]
    fn extension_pty_observes_only_subscribed_output() {
        use std::os::unix::net::UnixStream;

        let stream = OutputStream::Events(Arc::new(AtomicBool::new(false)));
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let (input, keys) = mpsc::channel();
        let parser = Arc::new(Mutex::new(Buffer::new(24, 80, 10, input)));
        // Pace the reader explicitly, independent of shell and TTY settings.
        let (reader, mut child) = UnixStream::pair().unwrap();
        let changed = Session::pump(
            Some(pair.slave),
            Box::new(reader),
            Box::new(std::io::sink()),
            keys,
            parser.clone(),
            stream.clone(),
        );
        for (enabled, byte) in [(false, b'a'), (true, b'b'), (false, b'c')] {
            stream.subscribe(enabled);
            child.write_all(&[byte]).unwrap();
            let data = changed.recv_blocking().unwrap();
            if enabled {
                assert_eq!(data, [byte]);
            } else {
                assert!(data.is_empty());
            }
        }
        assert_eq!(parser.lock().unwrap().screen().contents(), "abc");
        OutputStream::Private.subscribe(true);
        assert!(!OutputStream::Private.enabled());
        OutputStream::Required.subscribe(false);
        assert!(OutputStream::Required.enabled());
    }

    #[cfg(unix)]
    #[test]
    fn extension_pty_delivers_raw_shell_output_before_eof() {
        use std::time::{Duration, Instant};

        let root = tempfile::tempdir().unwrap();
        let mut command = CommandBuilder::new("/bin/sh");
        command.args([
            "-c",
            r"printf '\033]633;C\007'; printf 'héllo'; printf '\033]633;D;7\007'",
        ]);
        let (_session, changed) = Session::spawn(
            root.path(),
            PtySize::default(),
            command,
            OutputStream::Required,
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut bytes = Vec::new();
        while Instant::now() < deadline {
            match changed.try_recv() {
                Ok(chunk) => bytes.extend_from_slice(&chunk),
                Err(async_channel::TryRecvError::Empty) => thread::sleep(Duration::from_millis(5)),
                Err(async_channel::TryRecvError::Closed) => break,
            }
        }
        assert!(changed.is_closed());
        assert_eq!(bytes, "\x1b]633;C\x07héllo\x1b]633;D;7\x07".as_bytes());
    }

    #[test]
    fn responds_to_cursor_queries_and_maps_ansi_colors() {
        let (input, keys) = mpsc::channel();
        let mut parser = Buffer::new(4, 40, 10, input);
        parser.process(b"\x1b[38;5;196mred\x1b[0m\r\n> \x1b[6n");
        assert_eq!(keys.try_recv().unwrap(), "\x1b[2;3R");
        let screen = parser.screen();
        assert_eq!(screen.cell(0, 0).unwrap().fgcolor(), vt100::Color::Idx(196));
        assert_eq!(screen.contents_between(0, 0, 1, 1), "red\n>");
    }
}
