//! Asks for files and folders: with the dialog of the system, or with a list
//! in the window when `files.simpleDialog.enable` is on.
use super::*;
use quick_access::history::Visit;
use std::pin::Pin;

mod computer;
pub(super) use computer::clean;
pub(in crate::workbench) mod local;
#[cfg(windows)]
mod native;
pub(super) mod simple;
mod there;
use simple::{Dialog, Field, Step};

pub(super) type Paths = Pin<Box<dyn Future<Output = Option<Vec<PathBuf>>>>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    File,
    Folder,
    Either,
    /// The place of a file that is written afterwards.
    Save,
}

#[derive(Clone)]
pub(super) struct Ask {
    pub kind: Kind,
    /// Several can be chosen. Only the dialog of the system can do it.
    pub many: bool,
    pub title: Option<String>,
    /// The text of the button.
    pub label: Option<String>,
    pub folder: PathBuf,
    /// The first name for a new file.
    pub name: Option<String>,
    /// The kinds of files that somebody can choose from, with their endings.
    /// The dialogs of other systems have no place for them.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub filters: Vec<(String, Vec<String>)>,
    /// The endings of the files that fit. Empty means all.
    pub types: Vec<String>,
    /// The answer can also be a path that isn't on this computer.
    pub there: bool,
}

impl Ask {
    pub fn new(kind: Kind, folder: PathBuf) -> Self {
        Self {
            kind,
            many: false,
            title: None,
            label: None,
            folder,
            name: None,
            filters: vec![],
            types: vec![],
            there: false,
        }
    }

    pub fn title(mut self, title: &str) -> Self {
        self.title = Some(title.to_owned());
        self
    }

    /// The dialog may show the place that has the folder of this window.
    pub fn there(mut self) -> Self {
        self.there = true;
        self
    }

    pub fn name(mut self, name: &str) -> Self {
        self.name = Some(name.to_owned());
        self
    }
}

/// `files.dialog.defaultPath`, when it names an existing folder.
fn preferred(settings: &settings::Settings) -> Option<PathBuf> {
    let path = PathBuf::from(settings.user.get("files.dialog.defaultPath")?.as_str()?);
    (path.is_absolute() && path.exists()).then_some(path)
}

impl Workbench {
    /// The one that the user had last, on the side that has the folder of the
    /// window.
    fn last_file(&self) -> Option<PathBuf> {
        let fits = |path: &PathBuf| crate::remote::is(path) == self.is_off_disk();
        let earlier = || {
            let mut files = self.quick.opened.iter().filter_map(|visit| match visit {
                Visit::File(path) => Some(path),
                Visit::Tab(_) => None,
            });
            files.find(|path| fits(path)).cloned()
        };
        self.editor_file().filter(fits).or_else(earlier)
    }

    /// The first folder of the workspace, or the one with the active file.
    fn last_root(&self) -> Option<PathBuf> {
        let project = &self.workspace.project;
        let active = self.editor_file();
        let folder = active.as_deref().and_then(|path| project.folder(path));
        folder
            .filter(|folder| crate::remote::is(&folder.path) == self.is_off_disk())
            .or_else(|| project.main())
            .map(|folder| folder.path.clone())
    }

    fn home_folder(&self) -> PathBuf {
        self.home_there().unwrap_or_else(|| self.home_here())
    }

    fn home_here(&self) -> PathBuf {
        preferred(&self.settings)
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| self.workspace.root.clone())
    }

    /// Where the app saves something of its own. That stays on this computer.
    pub(super) fn own_folder(&self) -> PathBuf {
        match crate::remote::is(&self.workspace.root) {
            true => self.home_here(),
            false => self.workspace.root.clone(),
        }
    }

    /// Where a dialog for files starts.
    pub(super) fn file_folder(&self) -> PathBuf {
        let near = self.last_file();
        near.as_deref()
            .and_then(Path::parent)
            .filter(|folder| crate::remote::is(folder) || folder.is_dir())
            .map(Path::to_owned)
            .or_else(|| self.last_root())
            .unwrap_or_else(|| self.home_folder())
    }

    /// Where a dialog for folders starts.
    pub(super) fn folder_folder(&self) -> PathBuf {
        let near = self.last_root().or_else(|| self.last_file());
        near.as_deref()
            .and_then(computer::parent)
            .filter(|folder| crate::remote::is(folder) || folder.is_dir())
            .unwrap_or_else(|| self.home_folder())
    }

    /// Where a dialog for workspace files starts.
    pub(super) fn workspace_folder(&self) -> PathBuf {
        let project = &self.workspace.project;
        let unnamed = projects::untitled::is_untitled(project);
        let file = project.file.as_deref().filter(|_| !unnamed);
        file.and_then(Path::parent)
            .map_or_else(|| self.file_folder(), Path::to_owned)
    }

    pub(super) fn simple_dialogs(&self) -> bool {
        self.settings.get("files.simpleDialog.enable", "") == true
    }

    /// Ask for paths. Nothing means that the user changed their mind.
    pub(super) fn ask_paths(&self, mut ask: Ask, w: &mut Window, cx: &mut Context<Self>) -> Paths {
        let there = crate::remote::is(&ask.folder);
        ask.there &= !self.distant.only_here;
        if there && !(ask.there && self.has_way_to(&ask.folder)) {
            ask.folder = self.home_here();
            if ask.kind == Kind::Save && !self.distant.only_here {
                return self.ask_to_save_here(ask, w, cx);
            }
        }
        if self.simple_dialogs() || crate::remote::is(&ask.folder) {
            let (answer, reply) = async_channel::bounded(1);
            // Callers are often in the middle of closing another list.
            cx.defer_here(w, move |app, w, cx| {
                app.show_path_dialog(ask, answer, w, cx);
            });
            return Box::pin(async move { reply.recv().await.ok() });
        }
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            return Box::pin(std::future::ready(None));
        }
        #[cfg(windows)]
        return native::ask(ask, crate::webview::handle(w));
        #[cfg(not(windows))]
        {
            if ask.kind == Kind::Save {
                let path = cx.prompt_for_new_path(&ask.folder, ask.name.as_deref());
                return Box::pin(async move { Some(vec![path.await.ok()?.ok()??]) });
            }
            let paths = cx.prompt_for_paths(PathPromptOptions {
                files: ask.kind != Kind::Folder,
                directories: ask.kind != Kind::File,
                multiple: ask.many,
                prompt: ask.label.map(Into::into),
            });
            Box::pin(async move { paths.await.ok()?.ok()? })
        }
    }

    /// Ask for one path.
    pub(super) fn ask_path(
        &self,
        ask: Ask,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pin<Box<dyn Future<Output = Option<PathBuf>>>> {
        let paths = self.ask_paths(ask, w, cx);
        Box::pin(async move { paths.await?.into_iter().next() })
    }

    fn show_path_dialog(
        &mut self,
        ask: Ask,
        answer: async_channel::Sender<Vec<PathBuf>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let select = match self
            .settings
            .get("files.simpleDialog.selectInitialPath", "")
            .as_str()
        {
            Some("on") => true,
            Some("off") => false,
            // Screen readers read the selected text.
            _ => self.settings.get("editor.accessibilitySupport", "") == "on",
        };
        let on = self.computer_of(&ask.folder);
        let mut dialog = Dialog::new(ask, on, !self.quick.stored.hide_dots);
        self.distant.dialogs += 1;
        dialog.id = self.distant.dialogs;
        dialog.answer = Some(answer);
        let field = dialog.field(select);
        self.pick_with_query(Picker::Path(Box::new(dialog)), &field.text, w, cx);
        self.show_field(Some(field), w, cx);
        self.dialog_does(true, Dialog::open, |app, (), _, cx| app.filter(cx), w, cx);
    }

    fn path_dialog(&mut self) -> Option<&mut Box<Dialog>> {
        match &mut self.picker {
            Some(Picker::Path(dialog)) => Some(dialog),
            _ => None,
        }
    }

    fn show_field(&mut self, field: Option<Field>, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = field {
            self.query.update(cx, |query, cx| {
                query.set_value(field.text, w, cx);
                query.set_selected_range(field.selection, cx);
                // A new value shows its start, but the end is what changes.
                query.set_scroll_offset(gpui::point(f32::MIN.into(), 0f32.into()), cx);
            });
        }
        self.filter(cx);
    }

    /// The rows of the dialog.
    pub(super) fn list_paths(&mut self, cx: &mut Context<Self>) {
        let Some(Picker::Path(dialog)) = &self.picker else {
            return;
        };
        self.choices = (dialog.rows.iter().enumerate())
            .map(|(index, row)| Choice {
                index,
                title: row.name.clone(),
                ..Default::default()
            })
            .collect();
        self.selected = dialog.active.unwrap_or(self.choices.len());
        let shown = dialog.active.unwrap_or_default();
        self.choice_scroll
            .scroll_to_item(shown, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(super) fn path_typed(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = self.query.read(cx).value();
        let Some(dialog) = self.path_dialog() else {
            return false;
        };
        if dialog.busy.is_none() {
            let leaves = dialog.leaves_folder(&text);
            self.dialog_does(
                leaves,
                move |dialog| dialog.typed(&text),
                |app, field, w, cx| app.show_field(field, w, cx),
                w,
                cx,
            );
        }
        true
    }

    /// The keys went to another row.
    pub(super) fn path_moved(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let row = self.selected;
        if let Some(dialog) = self.path_dialog()
            && dialog.busy.is_none()
            && dialog.active != Some(row)
            && let Some(field) = dialog.moved(row)
        {
            self.show_field(Some(field), w, cx);
        }
    }

    pub(super) fn path_chosen(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.query.read(cx).value();
        let selected = self.selected;
        let Some(dialog) = self.path_dialog() else {
            return false;
        };
        if dialog.busy.is_some() {
            dialog.accepts = row == selected;
            return true;
        }
        dialog.active = (row < dialog.rows.len()).then_some(row);
        self.dialog_does(
            true,
            move |dialog| dialog.accept(&text),
            Self::path_accepted,
            w,
            cx,
        );
        true
    }

    fn path_accepted(&mut self, step: Step, w: &mut Window, cx: &mut Context<Self>) {
        match step {
            Step::Stay(field) => {
                self.show_field(field, w, cx);
                w.focus(&self.query.focus_handle(cx), cx);
            }
            Step::Done(path) => {
                let answer = self.path_dialog().and_then(|dialog| dialog.answer.take());
                self.dismiss(w, cx);
                if let Some(answer) = answer {
                    let _ = answer.try_send(vec![crate::workspace::normalize(path)]);
                }
            }
        }
    }

    /// Escape answers a question with no before it closes the dialog.
    pub(super) fn path_back(&mut self, cx: &mut Context<Self>) -> bool {
        let asked = self
            .path_dialog()
            .is_some_and(|dialog| dialog.busy.is_none() && dialog.question.take().is_some());
        if asked {
            cx.notify();
        }
        asked
    }

    pub(super) fn toggle_dot_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.change_stored(|state| state.hide_dots ^= true, cx);
        let dots = !self.quick.stored.hide_dots;
        if self.path_dialog().is_some_and(|it| it.busy.is_none()) {
            let show = move |dialog: &mut Dialog| dialog.show_dots(dots);
            self.dialog_does(true, show, |app, (), _, cx| app.filter(cx), w, cx);
        }
        w.focus(&self.query.focus_handle(cx), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_existing_folder_of_the_user_is_preferred() {
        let folder = tempfile::tempdir().unwrap();
        let with = |user: Value, workspace: Value| settings::Settings {
            user,
            workspace,
            ..Default::default()
        };
        let setting = |path: &Path| json!({ "files.dialog.defaultPath": path });
        let own = setting(folder.path());
        assert_eq!(
            preferred(&with(own.clone(), json!({}))).as_deref(),
            Some(folder.path())
        );
        assert_eq!(preferred(&with(json!({}), own)), None);
        let missing = setting(&folder.path().join("missing"));
        assert_eq!(preferred(&with(missing, json!({}))), None);
        let relative = json!({"files.dialog.defaultPath": "src"});
        assert_eq!(preferred(&with(relative, json!({}))), None);
    }
}
