//! What the icon of the app offers with a right click: the Jump List in the
//! taskbar of Windows, and the menu in the Dock of macOS. Both have a new
//! window and the folders of the last time.
use super::{recent::Entry, *};
use gpui::App;

/// As many as in VS Code.
const MOST: usize = 7;

/// What a click on this in the Jump List starts the app with. GPUI writes it
/// with the number of the menu item.
pub(crate) const OPTION: &str = "dock-action";

/// In the Dock no window has to be in front.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
struct NewWindow;

/// The folders and workspaces, the last one first.
fn offered(entries: &[Entry]) -> Vec<Vec<PathBuf>> {
    let folders = entries
        .iter()
        .filter(|entry| !matches!(entry, Entry::File(_)));
    // Each link of Windows has all paths between quotes.
    let plain = folders.filter(|entry| {
        let mut paths = entry.paths().iter();
        paths.all(|path| !path.to_string_lossy().contains('"'))
    });
    let paths = plain.map(|entry| entry.paths().to_vec());
    paths.take(MOST).collect()
}

/// The icon belongs to the installed app and shows what is in the usual data
/// folder. Another one, a test or a build from the sources leaves it alone.
fn ours() -> bool {
    let usual = !services::smoke_test() && std::env::var_os("CODE_GPUI_DATA_DIR").is_none();
    let program = std::env::current_exe().ok();
    let name = program.as_deref().and_then(Path::file_name);
    // The links start this program. The other one opens a console.
    usual && (!cfg!(windows) || name.is_some_and(|name| name == "code-gpui-window.exe"))
}

/// Keep the list of the icon up to date from now on.
pub(crate) fn begin(cx: &mut App) {
    if !ours() {
        return;
    }
    cx.on_action(|_: &NewWindow, cx| {
        cx.defer(|cx| windows::open(Launch::empty(false), Default::default(), None, None, cx));
    });
    cx.observe_global::<recent::List>(refresh).detach();
    let known = recent::read(cx).unwrap_or_default();
    cx.set_global(recent::List(known));
}

fn refresh(cx: &mut App) {
    let entries = offered(&cx.global::<recent::List>().0);
    let menu = vec![gpui::MenuItem::action(translated("New Window"), NewWindow)];
    #[cfg(windows)]
    {
        let links = entries.into_iter().map(|paths| paths.into_iter().collect());
        let removed = cx.update_jump_list(menu, links.collect());
        cx.spawn(async move |cx| {
            let removed: Vec<_> = removed
                .await
                .into_iter()
                .map(|paths| paths.to_vec())
                .collect();
            if removed.is_empty() {
                return;
            }
            // Who takes a folder out there doesn't want to see it here.
            cx.update(|cx| match recent::forget(&removed, cx) {
                Ok(entries) => cx.set_global(recent::List(entries)),
                Err(error) => eprintln!("Could not update recent items. {error:#}"),
            });
        })
        .detach();
    }
    #[cfg(not(windows))]
    {
        cx.set_dock_menu(menu);
        // macOS keeps the list itself, the newest at the bottom.
        for paths in entries.iter().rev() {
            if let [path] = &paths[..] {
                cx.add_recent_document(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_offers_folders_and_no_files() {
        let folder = |ix: usize| PathBuf::from(format!("folder {ix}"));
        let mut entries = vec![
            Entry::File("a.txt".into()),
            Entry::Folders(vec![folder(20), folder(21)]),
            Entry::Folder("with \" in it".into()),
            Entry::Workspace("b.code-workspace".into()),
        ];
        entries.extend((0..9).map(|ix| Entry::Folder(folder(ix))));
        let found = offered(&entries);
        assert_eq!(found.len(), MOST);
        assert_eq!(found[0], [folder(20), folder(21)]);
        assert_eq!(found[1], [PathBuf::from("b.code-workspace")]);
        assert_eq!(found[6], [folder(4)]);
        assert!(offered(&[]).is_empty());
    }

    #[test]
    fn a_test_leaves_the_icon_alone() {
        assert!(!cfg!(windows) || !ours());
    }
}
