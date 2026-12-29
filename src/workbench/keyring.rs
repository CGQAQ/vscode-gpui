//! Without a keyring, secrets are gone at the end. The user can have them in
//! files instead, as with VS Code.
use super::*;
use crate::host::secrets::{self, keeper::Lack};
use gpui::App;
use notices::{
    model::{Act, Button, Level, Notice},
    text::Text,
};

const HELP: &str =
    "https://github.com/CGQAQ/vscode-gpui/blob/main/docs/accounts.md#where-secrets-are-on-linux";

/// What a message says and what its buttons do.
fn note(lack: Lack) -> Notice {
    let why = match lack {
        Lack::Missing => "Code GPUI found no keyring on this computer.",
        Lack::Locked => "The keyring of this computer is locked.",
    };
    let what = "Sign-ins of extensions and passwords for proxies will be gone when you quit.";
    let button = |label: &str, act| Button {
        label: locale::say(label).to_owned(),
        act,
    };
    let text = format!("{} {}", locale::say(why), locale::say(what));
    let mut notice = Notice::new(Level::Warning, Text::plain(text)).with_buttons(vec![
        button("Keep Them in a File", Act::KeepSecrets),
        button("Learn More", Act::Page(HELP)),
    ]);
    notice.sticky = true;
    notice
}

/// Tell the user when the first secret has no safe place.
pub(crate) fn watch(cx: &mut App) {
    let lacks = secrets::lacks();
    cx.spawn(async move |cx| {
        while let Ok(lack) = lacks.recv().await {
            let _ = cx.update(|cx| {
                let (window, app) = windows::views(cx).pop()?;
                window
                    .update(cx, |_, _, cx| {
                        app.update(cx, |app, cx| {
                            app.post(note(lack), cx);
                        })
                    })
                    .ok()
            });
        }
    })
    .detach();
}

impl Workbench {
    /// Files that only the user can read have them from now on.
    pub(super) fn keep_secrets(&mut self, cx: &mut Context<Self>) {
        let kept = cx.background_spawn(async {
            let note = "Where passwords are. Without this line it is the keyring.";
            startup_file::choose(startup_file::PASSWORDS, Some("basic"), note)?;
            secrets::use_files()
        });
        cx.spawn(async move |app, cx| {
            let kept = kept.await;
            let _ = app.update(cx, |app, cx| match kept {
                Ok(()) => app.message("info", "Your sign-ins are in a file now.", cx),
                Err(error) => app.message(
                    "error",
                    format!("Could not keep the sign-ins. {error:#}"),
                    cx,
                ),
            });
        })
        .detach();
    }
}
