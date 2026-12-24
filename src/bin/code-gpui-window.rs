//! What the Start menu of Windows opens. The editor is a console program, so
//! that terminals wait for it and show what it prints. Without a terminal it
//! would open one of its own. This program starts it without that window.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use std::{env, os::windows::process::CommandExt, process::Command};
    use windows::{
        Win32::{
            System::Threading::CREATE_NO_WINDOW,
            UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
        },
        core::{HSTRING, w},
    };

    let start = || {
        let editor = env::current_exe()?.with_file_name("code-gpui.exe");
        Command::new(editor)
            .args(env::args_os().skip(1))
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
    };
    if let Err(error) = start() {
        let text = HSTRING::from(format!("The editor cannot start.\n\n{error}"));
        // SAFETY: Both texts live until the message is closed.
        unsafe { MessageBoxW(None, &text, w!("Code GPUI"), MB_ICONERROR) };
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This program is for Windows. Use code-gpui.");
    std::process::exit(1);
}
