//! The file dialog of a Linux desktop. The one of GPUI shows neither a title nor
//! the kinds of files, and opens files wherever the last dialog was.
use super::{Ask, Kind, any_case};
use anyhow::Result;
use ashpd::{
    Error, WindowIdentifier,
    desktop::file_chooser::{FileFilter, SelectedFiles},
};
use gpui::{App, Window};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::{path::PathBuf, time::Duration};

/// How the desktop finds the window that the dialog belongs to.
fn owner(w: &Window, cx: &App) -> Option<WindowIdentifier> {
    let window = HasWindowHandle::window_handle(w).ok()?.as_raw();
    let screen = HasDisplayHandle::display_handle(w).ok()?.as_raw();
    // The window has to stay until the desktop knows it.
    let found = WindowIdentifier::from_raw_handle(&window, Some(&screen));
    let patience = Duration::from_millis(500);
    let found = (cx.foreground_executor()).block_with_timeout(patience, found);
    found.ok().flatten()
}

fn kind((name, endings): &(String, Vec<String>)) -> FileFilter {
    let patterns = endings.iter().map(|ending| match ending.as_str() {
        "*" => "*".to_owned(),
        ending => format!("*.{}", any_case(ending)),
    });
    patterns.fold(FileFilter::new(name), |kind, pattern| kind.glob(&pattern))
}

async fn show(ask: Ask, owner: Option<WindowIdentifier>) -> Result<Option<Vec<PathBuf>>> {
    let title = ask.title.as_deref().unwrap_or(match ask.kind {
        Kind::File => "Open File",
        Kind::Folder | Kind::Either => "Open Folder",
        Kind::Save => "Save File",
    });
    // A single line would be drawn below the next letter.
    let label = ask.label.as_ref().map(|label| label.replace('_', "__"));
    let known = ask
        .filters
        .iter()
        .filter(|(_, endings)| !endings.is_empty());
    let folder = Some(&ask.folder).filter(|folder| folder.is_dir());
    let request = match ask.kind {
        Kind::Save => {
            let request = SelectedFiles::save_file()
                .identifier(owner)
                .modal(true)
                .title(title)
                .accept_label(label.as_deref())
                .current_name(ask.name.as_deref())
                .filters(known.map(kind))
                .current_folder::<&PathBuf>(folder)?;
            request.send().await?
        }
        // The desktop can't offer files and folders together.
        what => {
            let folders = what != Kind::File;
            let request = SelectedFiles::open_file()
                .identifier(owner)
                .modal(true)
                .title(title)
                .accept_label(label.as_deref())
                .multiple(ask.many)
                .directory(folders)
                .filters(known.filter(|_| !folders).map(kind))
                .current_folder::<&PathBuf>(folder)?;
            request.send().await?
        }
    };
    match request.response() {
        Ok(files) => {
            let urls = files.uris().iter();
            let urls = urls.filter_map(|uri| url::Url::parse(uri.as_str()).ok());
            Ok(Some(
                urls.filter_map(|url| url.to_file_path().ok()).collect(),
            ))
        }
        Err(Error::Response(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn ask(
    ask: Ask,
    w: &Window,
    cx: &App,
) -> impl Future<Output = Result<Option<Vec<PathBuf>>>> + use<> {
    show(ask, owner(w, cx))
}
