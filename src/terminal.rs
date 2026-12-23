//! A PTY running the user's shell, drawn as styled rows in the GPUI workbench.
//! Local and extension-owned terminals share the VT renderer. Hiding a
//! terminal preserves its session. A virtual terminal never spawns a shell.
mod actions;
mod buffer;
mod debug;
mod extension;
mod find;
mod links;
mod marks;
mod suggest;
pub use actions::{Shell, sequence};
pub use extension::TerminalEvent;
pub use marks::Command;

use crate::{theme::terminal::Colors, workbench::clipboard};
use buffer::{Buffer, HISTORY, Spot};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Entity, FocusHandle, Focusable, Font,
    FontStyle, FontWeight, HighlightStyle, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, ScrollEvent, Size, StyledText, UnderlineStyle, Window, div,
    prelude::*, px, rgb,
};
use gpui_kit::component::{ActiveTheme, input};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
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
};
use vt100::Screen;

/// Its font and the size of one cell.
#[derive(Clone, PartialEq)]
pub struct Look {
    font: Font,
    bold: FontWeight,
    size: Pixels,
    cell: Size<Pixels>,
}

impl Look {
    /// A row is as high as the font, times a number of at least 1.
    pub fn new(font: Font, bold: FontWeight, size: f32, times: f32, cx: &App) -> Self {
        let system = cx.text_system();
        let (id, size) = (system.resolve_font(&font), px(size));
        let height = system.ascent(id, size) + system.descent(id, size).abs();
        Self {
            cell: gpui::size(
                system.layout_width(id, size, '0').max(px(1.)),
                px((f32::from(height).ceil() * times).floor().max(1.)),
            ),
            font,
            bold,
            size,
        }
    }
}

struct Replies {
    input: mpsc::Sender<String>,
    prompt: suggest::Prompt,
    marks: marks::Marks,
}

impl vt100::Callbacks for Replies {
    fn unhandled_osc(&mut self, screen: &mut Screen, params: &[&[u8]]) {
        // Rows count from the newest ones here, wherever someone scrolled to.
        let view = screen.scrollback();
        screen.set_scrollback(0);
        self.prompt.osc(screen, params);
        self.marks.osc(screen, params);
        screen.set_scrollback(view);
    }

    // Cursor position queries are common during shell prompt initialization.
    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        prefix: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        suffix: char,
    ) {
        if prefix.is_none() && suffix == 'n' && params == [&[6_u16]] {
            let (row, col) = screen.cursor_position();
            let _ = self.input.send(format!("\x1b[{};{}R", row + 1, col + 1));
        } else if prefix.is_none()
            && suffix == 'J'
            && params == [&[3_u16]]
            && !screen.alternate_screen()
        {
            buffer::forget(screen);
            self.marks.forgot = true;
        }
    }
}

#[cfg(not(windows))]
type Master = Box<dyn MasterPty + Send>;

// ConPTY keeps the output pipe open even after the shell has exited. Let a
// waiter own the console so it closes on exit, while the reader continues
// draining the last bytes and the UI can still resize a live terminal.
#[cfg(windows)]
struct Master(std::sync::Weak<Mutex<Box<dyn MasterPty + Send>>>);

#[cfg(windows)]
impl Master {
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

// Only ordinary extension-owned processes have a switchable output stream.
// Private shells never forward bytes. Tasks and shell integration require the
// stream even when the last proposed terminal data listener is removed.
#[derive(Clone)]
enum OutputStream {
    Private,
    Required,
    Events(Arc<AtomicBool>),
}

impl OutputStream {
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

impl Session {
    fn spawn(
        root: &Path,
        size: PtySize,
        mut command: CommandBuilder,
        stream: OutputStream,
    ) -> anyhow::Result<(Self, async_channel::Receiver<Vec<u8>>)> {
        Self::terminal_env(&mut command);
        Self::spawn_pty(root, size, command, stream)
    }

    fn terminal_env(command: &mut CommandBuilder) {
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("TERM_PROGRAM", "code-gpui");
    }

    fn spawn_pty(
        root: &Path,
        size: PtySize,
        mut command: CommandBuilder,
        stream: OutputStream,
    ) -> anyhow::Result<(Self, async_channel::Receiver<Vec<u8>>)> {
        anyhow::ensure!(root.is_dir(), "Terminal working directory is unavailable");
        let pair = native_pty_system().openpty(size)?;
        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        command.cwd(root);
        let child = pair.slave.spawn_command(command)?;
        let master = pair.master;
        #[cfg(windows)]
        let master = match Master::watch(master, child.as_ref()) {
            Ok(master) => master,
            Err(error) => {
                let mut child = child;
                stop_task_tree(child.as_ref());
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };

        let (input, keys) = mpsc::channel::<String>();
        let parser = Arc::new(Mutex::new(Buffer::new(
            size.rows,
            size.cols,
            HISTORY,
            input.clone(),
        )));
        let changed = Self::pump(
            pair.slave,
            reader,
            writer,
            keys,
            parser.clone(),
            stream.clone(),
        );
        Ok((
            Self {
                task: false,
                stream,
                master: Some(master),
                child: Some(child),
                input,
                parser,
            },
            changed,
        ))
    }

    // Keep PTY reads, ANSI parsing, and potentially blocking writes off
    // the UI thread. One pending redraw covers all buffered output.
    fn pump(
        slave: Box<dyn portable_pty::SlavePty + Send>,
        mut reader: Box<dyn Read + Send>,
        mut writer: Box<dyn Write + Send>,
        keys: mpsc::Receiver<String>,
        output: Arc<Mutex<Buffer>>,
        stream: OutputStream,
    ) -> async_channel::Receiver<Vec<u8>> {
        let (invalidate, changed) = async_channel::bounded(if stream.enabled() { 32 } else { 1 });
        thread::spawn(move || {
            let mut buf = [0; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(len) => {
                        let forward = stream.enabled();
                        output.lock().unwrap().process(&buf[..len]);
                        // Only opted-in extension PTYs stream bytes. Preserve
                        // boundaries and backpressure off the UI thread, without
                        // copying private terminal output to the extension host.
                        if forward {
                            if invalidate.send_blocking(buf[..len].to_vec()).is_err() {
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

pub struct Terminal {
    restart_dir: Option<PathBuf>,
    shell: Shell,
    focus: FocusHandle,
    session: Session,
    /// Counts the shells that ran here. The end of an earlier one can be
    /// noticed after the next one began.
    turn: usize,
    bounds: Bounds<Pixels>,
    look: Look,
    scroll_remainder: f32,
    /// Where the mouse began to select.
    anchor: Option<Spot>,
    walk: marks::Walk,
    links: links::Links,
    suggest: suggest::Suggest,
    find: Option<find::Find>,
    bright_bold: bool,
}

impl Terminal {
    pub fn open(
        root: &Path,
        command: CommandBuilder,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let shell = Shell::of(&command);
        let (session, changed) =
            Session::spawn(root, PtySize::default(), command, OutputStream::Private)?;
        let terminal =
            Self::from_session(Some(root.to_owned()), session, Some(changed), window, cx);
        terminal.update(cx, |term, _| term.shell = shell);
        Ok(terminal)
    }

    pub fn restart(
        &mut self,
        command: CommandBuilder,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let Some(root) = &self.restart_dir else {
            return Ok(());
        };
        if self.session.child.is_some() {
            return Ok(());
        }
        let shell = Shell::of(&command);
        let (session, changed) = Session::spawn(root, self.size(), command, OutputStream::Private)?;
        self.session = session;
        self.turn += 1;
        self.shell = shell;
        self.anchor = None;
        self.walk = Default::default();
        self.refresh_find(true, cx);
        Self::watch(changed, self.turn, cx);
        cx.notify();
        Ok(())
    }

    /// Rows and columns follow when it is drawn next.
    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.look != look {
            self.look = look;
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
        let look = Look::new(font, FontWeight::BOLD, 13., 1., cx);
        cx.new(|cx| {
            if let Some(changed) = changed {
                Self::watch(changed, 0, cx);
                #[cfg(unix)]
                if session.is_debug() {
                    Self::monitor_debug_group(cx);
                }
            }
            let focus = cx.focus_handle().tab_stop(true);
            cx.on_blur(&focus, window, |this, _, cx| this.dismiss_suggestions(cx))
                .detach();
            Self {
                restart_dir,
                shell: Shell::default(),
                focus,
                suggest: Default::default(),
                session,
                turn: 0,
                bounds: Bounds::default(),
                look,
                scroll_remainder: 0.,
                anchor: None,
                walk: Default::default(),
                links: links::Links::default(),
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
                        this.refresh_find(false, cx);
                        this.validate_suggestions(cx);
                        if !data.is_empty() && this.session.stream.enabled() {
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
            loop {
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
                    if this.session.task && matches!(status, Some(Ok(None))) {
                        return true;
                    }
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

    fn size(&self) -> PtySize {
        PtySize {
            rows: ((self.bounds.size.height / self.look.cell.height) as u16).max(2),
            cols: ((self.bounds.size.width / self.look.cell.width) as u16).max(2),
            pixel_width: f32::from(self.look.cell.width).round() as u16,
            pixel_height: f32::from(self.look.cell.height) as u16,
        }
    }

    fn resize(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.bounds = bounds;
        let size = self.size();
        let mut parser = self.session.parser.lock().unwrap();
        if parser.screen().size() == (size.rows, size.cols) {
            return;
        }
        if let Some(master) = &self.session.master {
            let _ = master.resize(size);
        }
        cx.emit(TerminalEvent::Resize {
            rows: size.rows,
            columns: size.cols,
        });
        parser.screen_mut().set_size(size.rows, size.cols);
        parser.clear_selection();
        drop(parser);
        self.dismiss_suggestions(cx);
        self.refresh_find(false, cx);
        self.anchor = None;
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

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        if self.restart_dir.is_some() && self.session.child.is_none() && key == "enter" {
            // A restart is a new launch. Revalidate the profile, folder and
            // trust in the workbench instead of replaying stale commands.
            cx.emit(Restart);
            cx.stop_propagation();
            return;
        }
        if !self.type_key(stroke, window, cx) {
            return;
        }
        cx.stop_propagation();
    }

    /// Send a key to the shell. False if it means nothing there.
    pub fn type_key(
        &mut self,
        stroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let parser = self.session.parser.lock().unwrap();
        let application_cursor = parser.screen().application_cursor();
        drop(parser);
        let Some(text) = encode_key(stroke, application_cursor) else {
            return false;
        };
        self.typed_input(text, window, cx);
        true
    }

    fn copy(&mut self, _: &input::Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(cx);
    }

    fn paste(&mut self, _: &input::Paste, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(cx);
    }

    fn send(&mut self, text: String, cx: &mut Context<Self>) {
        self.dismiss_suggestions(cx);
        self.walk = Default::default();
        self.buffer().typed(&text);
        if self.session.master.is_some() {
            if self.restart_dir.is_none() && !self.session.task {
                // Invalidate extension fixes without forwarding typed secrets.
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
        self.scroll_remainder += event.delta.pixel_delta(line).y / line;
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
        let parser = self.session.parser.lock().unwrap();
        let screen = parser.screen();
        let colors = cx.global::<crate::theme::Active>().terminal;
        let focused = self.focus.is_focused(window);
        let show_cursor = !closed && !screen.hide_cursor() && screen.scrollback() == 0 && focused;
        let cursor = show_cursor.then(|| screen.cursor_position());
        let active = self.links.hover.and_then(|at| self.links.at(screen, at));
        let picked = parser.picked();
        let marked = self.marked_row(&parser, cx);
        let paint = Paint {
            colors,
            focused,
            cursor,
            link: active.map(|(_, span)| span),
            picked,
        };
        let rows = (0..screen.size().0).map(|row| {
            let row = self.render_row(screen, row, &paint);
            div().h(self.look.cell.height).child(row)
        });
        let surface = div()
            .size_full()
            .overflow_hidden()
            .relative()
            .px(px(16.))
            .py(px(5.))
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
            .cursor(CursorStyle::IBeam)
            .when_some(active, |el, (link, _)| {
                let label = link.label.as_deref().unwrap_or("Follow link");
                let modifier = if cfg!(target_os = "macos") {
                    "Cmd"
                } else {
                    "Ctrl"
                };
                let hint = format!("{label} ({modifier}+click)");
                el.cursor_pointer().tooltip(move |w, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
                })
            })
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if !over {
                    this.hover_links(None, cx);
                }
            }))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll(cx.listener(Self::scroll))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.dismiss_suggestions(cx);
                    if this.activate_link(e, cx) {
                        return;
                    }
                    this.hover_links(None, cx);
                    window.focus(&this.focus, cx);
                    let at = this.spot(e.position);
                    this.anchor = Some(at);
                    this.buffer().selection = at..at;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if let Some(a) = this.anchor {
                    let b = this.spot(e.position);
                    this.buffer().selection = a.min(b)..a.max(b);
                    cx.notify();
                } else if this.links.enabled {
                    this.hover_links(this.link_position(e.position), cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.anchor = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.anchor = None),
            )
            .child(div().size_full().overflow_hidden().children(rows))
            .children(marked)
            .when(closed, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .w_full()
                        .px(px(16.))
                        .bg(rgb(0x252526))
                        .child("Shell exited. Press Enter to restart."),
                )
            });
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .child(surface)
            .children(self.find_widget(screen, cx))
            .children(self.suggestion_widget(screen, cx))
            .on_action(
                cx.listener(|this, _: &input::Search, w, cx| this.find_command("focusFind", w, cx)),
            )
    }
}

fn paste(text: String, bracketed: bool) -> String {
    // A pasted escape must not be able to terminate bracketed paste early.
    let text = text
        .replace(['\x1b', '\0'], "")
        .replace("\r\n", "\n")
        .replace('\n', "\r");
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~")
    } else {
        text
    }
}

fn encode_key(stroke: &Keystroke, application_cursor: bool) -> Option<String> {
    let m = stroke.modifiers;
    if m.platform {
        return None;
    }
    let key = stroke.key.as_str();
    if m.control && key.len() == 1 {
        let byte = key.as_bytes()[0].to_ascii_uppercase();
        if (b'@'..=b'_').contains(&byte) {
            return Some(char::from(byte & 0x1f).to_string());
        }
        return None;
    }
    let bytes = match key {
        "enter" => "\r",
        "backspace" => "\x7f",
        "escape" => "\x1b",
        "tab" if m.shift => "\x1b[Z",
        "tab" => "\t",
        "space" if m.control => "\0",
        "space" => " ",
        "delete" => "\x1b[3~",
        "pageup" => "\x1b[5~",
        "pagedown" => "\x1b[6~",
        "up" | "down" | "left" | "right" | "home" | "end" => {
            let code = match key {
                "up" => 'A',
                "down" => 'B',
                "right" => 'C',
                "left" => 'D',
                "home" => 'H',
                _ => 'F',
            };
            let mods = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
            let prefix = if application_cursor { 'O' } else { '[' };
            return Some(if mods == 1 {
                format!("\x1b{prefix}{code}")
            } else {
                format!("\x1b[1;{mods}{code}")
            });
        }
        _ => stroke
            .key_char
            .as_deref()
            .or_else(|| (key.chars().count() == 1).then_some(key))?,
    };
    Some(bytes.to_owned())
}

/// What is drawn on top of the text.
struct Paint<'a> {
    colors: Colors,
    focused: bool,
    cursor: Option<Position>,
    link: Option<&'a std::ops::RangeInclusive<Position>>,
    picked: buffer::Picked,
}

impl Terminal {
    fn render_row(&self, screen: &Screen, row: u16, paint: &Paint) -> StyledText {
        let colors = &paint.colors;
        let mut text = String::new();
        let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for col in 0..screen.size().1 {
            let Some(cell) = screen.cell(row, col) else {
                break;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let start = text.len();
            text.push_str(if cell.has_contents() {
                cell.contents()
            } else {
                " "
            });
            let mut fg = colors.resolve(cell.fgcolor(), colors.fg, self.bright_bold && cell.bold());
            let mut bg = colors.resolve(cell.bgcolor(), colors.bg, false);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if paint.cursor == Some((row, col)) {
                (fg, bg) = colors.cursor;
            } else if paint.picked.contains(row, col) {
                (fg, bg) = colors.selection(fg, bg, paint.focused);
            } else if let Some(current) = self
                .find
                .as_ref()
                .and_then(|f| f.highlight(screen, row, col))
            {
                (fg, bg) = colors.highlight(fg, bg, current);
            }
            let style = HighlightStyle {
                color: Some(rgb(fg).into()),
                background_color: (bg != colors.bg).then(|| rgb(bg).into()),
                font_weight: cell.bold().then_some(self.look.bold),
                font_style: cell.italic().then_some(FontStyle::Italic),
                underline: (cell.underline()
                    || paint.link.is_some_and(|span| span.contains(&(row, col))))
                .then_some(UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                fade_out: cell.dim().then_some(0.45),
                ..Default::default()
            };
            if let Some((range, previous)) = runs.last_mut()
                && *previous == style
            {
                range.end = text.len();
            } else {
                runs.push((start..text.len(), style));
            }
        }
        StyledText::new(text).with_highlights(runs)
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
        let parser = Arc::new(Mutex::new(Buffer::new(size.rows, size.cols, 0, input)));
        let changed = Session::pump(
            pair.slave,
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
        let parser = Arc::new(Mutex::new(Buffer::new(24, 80, 0, input)));
        // Pace the reader explicitly, independent of shell and TTY settings.
        let (reader, mut child) = UnixStream::pair().unwrap();
        let changed = Session::pump(
            pair.slave,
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
    fn sends_control_and_cursor_keys_without_eating_window_shortcuts() {
        let key = |stroke, application| encode_key(&Keystroke::parse(stroke).unwrap(), application);
        assert_eq!(key("ctrl-c", false).as_deref(), Some("\x03"));
        assert_eq!(key("cmd-p", false), None);
        assert_eq!(key("left", false).as_deref(), Some("\x1b[D"));
        assert_eq!(key("up", true).as_deref(), Some("\x1bOA"));
        assert_eq!(key("ctrl-right", false).as_deref(), Some("\x1b[1;5C"));
    }

    #[test]
    fn wraps_bracketed_pastes_and_normalizes_line_breaks() {
        assert_eq!(paste("a\r\nb\n".into(), false), "a\rb\r");
        assert_eq!(
            paste("a\x1b[201~b".into(), true),
            "\x1b[200~a[201~b\x1b[201~"
        );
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
