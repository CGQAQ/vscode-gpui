//! The file dialog of Windows. The one of GPUI shows neither a title nor the
//! kinds of files, and opens files wherever the last dialog was.
use super::{Ask, Kind, Paths};
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
            CoInitializeEx, CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST,
            FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog,
            IFileOpenDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName,
            SIGDN_FILESYSPATH,
        },
    },
    core::{HSTRING, Interface, PCWSTR, Result},
};

/// The kinds of files with their names, as `*.js;*.ts`.
fn kinds(filters: &[(String, Vec<String>)]) -> Vec<(HSTRING, HSTRING)> {
    let pattern = |ending: &String| match ending.as_str() {
        "*" => "*.*".to_owned(),
        ending => format!("*.{ending}"),
    };
    let known = filters.iter().filter(|(_, endings)| !endings.is_empty());
    known
        .map(|(name, endings)| {
            let patterns: Vec<_> = endings.iter().map(pattern).collect();
            (name.into(), patterns.join(";").into())
        })
        .collect()
}

fn path(item: &IShellItem) -> Result<PathBuf> {
    // SAFETY: the text belongs to us and is freed once, after it was read.
    unsafe {
        let text = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(String::from_utf16_lossy(text.as_wide()));
        CoTaskMemFree(Some(text.0 as _));
        Ok(path)
    }
}

/// Prepares the dialog, and runs `then` while its texts are still there.
fn with_dialog<T>(ask: &Ask, then: impl FnOnce(&IFileDialog) -> Result<T>) -> Result<T> {
    let save = ask.kind == Kind::Save;
    let kinds = kinds(&ask.filters);
    let specs: Vec<_> = (kinds.iter())
        .map(|(name, pattern)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(pattern.as_ptr()),
        })
        .collect();
    // SAFETY: all texts live until `then` is done, and this thread has an
    // apartment of its own.
    unsafe {
        let dialog: IFileDialog =
            match save {
                true => CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_ALL)?
                    .cast()?,
                false => CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_ALL)?
                    .cast()?,
            };
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        if !save {
            options |= FOS_FILEMUSTEXIST;
        }
        if ask.many {
            options |= FOS_ALLOWMULTISELECT;
        }
        // Windows can't offer both. Electron shows folders then, too.
        let folders = matches!(ask.kind, Kind::Folder | Kind::Either);
        if folders {
            options |= FOS_PICKFOLDERS;
        }
        dialog.SetOptions(options)?;
        if let Some(title) = &ask.title {
            dialog.SetTitle(&HSTRING::from(title))?;
        }
        if let Some(label) = &ask.label {
            dialog.SetOkButtonLabel(&HSTRING::from(label))?;
        }
        if !specs.is_empty() && !folders {
            dialog.SetFileTypes(&specs)?;
        } else if save {
            let all = COMDLG_FILTERSPEC {
                pszName: windows::core::w!("All files"),
                pszSpec: windows::core::w!("*.*"),
            };
            dialog.SetFileTypes(&[all])?;
        }
        // Names without an ending get that of the chosen kind.
        if let Some(first) = ask.types.first().filter(|_| save) {
            dialog.SetDefaultExtension(&HSTRING::from(first))?;
        }
        // A folder that is gone leaves the last one.
        let folder = HSTRING::from(ask.folder.as_os_str());
        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&folder, None) {
            dialog.SetFolder(&folder)?;
        }
        if let Some(name) = &ask.name {
            dialog.SetFileName(&HSTRING::from(name))?;
        }
        then(&dialog)
    }
}

fn show(ask: &Ask, owner: HWND) -> Result<Vec<PathBuf>> {
    // SAFETY: the dialog belongs to this thread, and is asked after it closed.
    with_dialog(ask, |dialog| unsafe {
        dialog.Show(Some(owner))?;
        if ask.kind == Kind::Save {
            return Ok(vec![path(&dialog.GetResult()?)?]);
        }
        let items = dialog.cast::<IFileOpenDialog>()?.GetResults()?;
        (0..items.GetCount()?)
            .map(|index| path(&items.GetItemAt(index)?))
            .collect()
    })
}

/// COM for the dialogs of a new thread.
fn in_apartment<T>(run: impl FnOnce() -> T) -> T {
    // SAFETY: the apartment is left on the thread that entered it.
    unsafe {
        let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let result = run();
        if entered.is_ok() {
            CoUninitialize();
        }
        result
    }
}

/// The dialog has a thread of its own, because it stops the one that shows it.
pub(super) fn ask(ask: Ask, owner: Option<HWND>) -> Paths {
    let (answer, reply) = async_channel::bounded(1);
    let owner = owner.unwrap_or_default().0 as usize;
    std::thread::spawn(move || {
        let paths = in_apartment(|| show(&ask, HWND(owner as *mut _)));
        let _ = answer.send_blocking(paths.ok());
    });
    Box::pin(async move { reply.recv().await.ok()? })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Windows says about a dialog that nobody sees.
    fn prepared(ask: Ask) -> (PathBuf, Option<String>, u32) {
        let run = move || {
            in_apartment(|| {
                // SAFETY: the name belongs to us and is freed once.
                with_dialog(&ask, |dialog| unsafe {
                    // An error means that there is no name yet.
                    let name = dialog.GetFileName().ok().map(|name| {
                        let text = String::from_utf16_lossy(name.as_wide());
                        CoTaskMemFree(Some(name.0 as _));
                        text
                    });
                    Ok((path(&dialog.GetFolder()?)?, name, dialog.GetOptions()?.0))
                })
            })
        };
        std::thread::spawn(run).join().unwrap().unwrap()
    }

    #[test]
    fn windows_takes_all_wishes() {
        let folder = tempfile::tempdir().unwrap();
        let folder = dunce::canonicalize(folder.path()).unwrap();
        let ask = |kind| Ask {
            title: Some("Load".into()),
            label: Some("Take".into()),
            filters: vec![("Scripts".into(), vec!["js".into()])],
            types: vec!["js".into()],
            ..Ask::new(kind, folder.clone())
        };
        let (place, name, _) = prepared(Ask {
            name: Some("new.js".into()),
            ..ask(Kind::Save)
        });
        assert_eq!((place, name.as_deref()), (folder.clone(), Some("new.js")));
        let (place, name, options) = prepared(Ask {
            many: true,
            ..ask(Kind::File)
        });
        assert_eq!((place, name), (folder.clone(), None));
        assert_ne!(options & FOS_ALLOWMULTISELECT.0, 0);
        assert_eq!(options & FOS_PICKFOLDERS.0, 0);
        let (place, _, options) = prepared(ask(Kind::Folder));
        assert_eq!(place, folder);
        assert_ne!(options & FOS_PICKFOLDERS.0, 0);
    }

    #[test]
    fn files_have_patterns() {
        let filter = |name: &str, endings: &[&str]| {
            let endings = endings.iter().map(|ending| ending.to_string());
            (name.to_owned(), endings.collect())
        };
        let found = kinds(&[
            filter("Scripts", &["js", "d.ts"]),
            filter("Nothing", &[]),
            filter("Everything", &["*"]),
        ]);
        let shown: Vec<_> = (found.iter())
            .map(|(name, pattern)| (name.to_string(), pattern.to_string()))
            .collect();
        let row = |name: &str, pattern: &str| (name.to_owned(), pattern.to_owned());
        assert_eq!(
            shown,
            [row("Scripts", "*.js;*.d.ts"), row("Everything", "*.*")]
        );
    }
}
