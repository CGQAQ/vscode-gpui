//! A profile goes to a file and comes back from one, in the format of VS Code.
//! The user chooses the parts on the page of the profiles.
use super::{
    page::{Draft, Origin, Source},
    template::{ENDING, Id, Look, Named, Template, file_name, portable},
    *,
};
use crate::installed::{channels, enablement};
use crate::workbench::locale::say;
use file_dialogs::{Ask as Question, Kind};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write as _,
};

/// Extensions of an imported file that the profile doesn't have yet.
const WANTED: &str = "wanted-extensions.json";
/// So many names say what a part has.
const NAMES: usize = 5;

/// What a file can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Piece {
    Part(Part),
    /// Where views are, and which ones are hidden.
    Look,
}

impl Piece {
    pub const ALL: [Self; 6] = [
        Self::Part(Part::Settings),
        Self::Part(Part::Keys),
        Self::Part(Part::Snippets),
        Self::Part(Part::Tasks),
        Self::Look,
        Self::Part(Part::Extensions),
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Part(part) => part.title(),
            Self::Look => "UI State",
        }
    }
}

/// A part that can go to the file.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Row {
    pub piece: Piece,
    pub on: bool,
    pub about: String,
}

/// An export that the page shows.
pub(in crate::workbench) struct Export {
    pub profile: Profile,
    pub rows: Vec<Row>,
    /// It has everything. The file gets what the user chooses.
    template: Template,
}

fn count(number: usize, one: &str) -> String {
    let end = if number == 1 { "" } else { "s" };
    format!("{number} {one}{end}")
}

fn names<'a>(all: impl Iterator<Item = &'a str> + Clone) -> String {
    let number = all.clone().count();
    let mut text = all.take(NAMES).collect::<Vec<_>>().join(", ");
    if number > NAMES {
        text += &format!(" and {} more", number - NAMES);
    }
    text
}

impl Template {
    /// What the user reads about a part, before it goes anywhere.
    pub fn about(&self, piece: Piece) -> String {
        let entries = |part: Part| -> Value {
            let text = self.file(part).ok().flatten().unwrap_or_default();
            crate::jsonc::jsonc(&text).unwrap_or_default()
        };
        let size = |value: &Value| value.as_array().map_or(0, Vec::len);
        match piece {
            Piece::Part(Part::Settings) => {
                let all = entries(Part::Settings);
                count(all.as_object().map_or(0, |all| all.len()), "setting")
            }
            Piece::Part(Part::Keys) => count(size(&entries(Part::Keys)), "shortcut"),
            Piece::Part(Part::Tasks) => count(size(&entries(Part::Tasks)["tasks"]), "task"),
            Piece::Part(Part::Snippets) => names(
                self.snippets()
                    .unwrap_or_default()
                    .keys()
                    .map(String::as_str),
            ),
            Piece::Part(Part::Extensions) => {
                let all = self.extensions().unwrap_or_default();
                names(all.iter().map(Named::title))
            }
            Piece::Look => "Places of views, and what is hidden".into(),
        }
    }

    fn only(&self, rows: &[Row]) -> Self {
        let mut all = self.clone();
        for row in rows.iter().filter(|row| !row.on) {
            all.remove(row.piece);
        }
        all
    }
}

impl Named {
    fn title(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.identifier.id)
    }
}

/// Everything that a file about this profile can have.
fn gather(
    data: &Path,
    profile: &Profile,
    workspace: &Path,
    machine: &BTreeSet<String>,
    look: &Look,
) -> Result<Template> {
    let mut all = Template::new(profile.name.clone(), profile.icon.clone());
    for part in [Part::Settings, Part::Keys, Part::Tasks] {
        let path = profile.file(data, part);
        if !path.try_exists()? {
            continue;
        }
        let mut text = document::read(&path)?.text.to_string();
        if part == Part::Settings {
            text = portable(&text, "", machine)
                .with_context(|| format!("Cannot export {}", path.display()))?;
        }
        all.set_file(part, text);
    }
    let mut files = BTreeMap::new();
    for path in snippet_files::own(&profile.file(data, Part::Snippets)) {
        let name = path.file_name().context("Missing file name")?;
        let text = document::read(&path)?.text.to_string();
        files.insert(name.to_string_lossy().into_owned(), text);
    }
    if !files.is_empty() {
        all.set_snippets(files);
    }
    all.set_look(look);
    let set = extensions::selection(profile, workspace)?;
    let (list, off) = extensions::own(&set, workspace)?;
    let channels = channels::read(&set.checked_dir(workspace)?)?;
    let mut named: Vec<_> = list
        .into_iter()
        .map(|ext| {
            let pinned = channels.pinned(&ext.id);
            Named {
                display_name: Some(ext.name),
                disabled: ext.off,
                version: pinned.then_some(ext.version),
                pre_release: !pinned && channels.previews(&ext.id),
                application_scoped: ext.everywhere,
                identifier: Id { id: ext.id },
            }
        })
        .collect();
    // Extensions of the app itself are only worth a word if they are off.
    named.extend(off.into_iter().map(|id| Named {
        disabled: true,
        identifier: Id { id },
        ..Default::default()
    }));
    if !named.is_empty() {
        all.set_extensions(&named);
    }
    Ok(all)
}

fn rows(all: &Template, profile: &Profile) -> Vec<Row> {
    let there = |piece: &Piece| match piece {
        Piece::Part(part) => all.has(*part),
        Piece::Look => all.has_look(),
    };
    let rows = Piece::ALL.into_iter().filter(there).map(|piece| {
        // As in VS Code, a part that belongs to Default isn't chosen at first.
        let shared = matches!(piece, Piece::Part(part) if profile.shared.has(part));
        let note = if shared {
            " · From Default Profile"
        } else {
            ""
        };
        Row {
            piece,
            on: !shared,
            about: all.about(piece) + note,
        }
    });
    rows.collect()
}

/// The file for an export. The dialog of a system may let someone leave out the
/// ending, and has not asked about the file that has it then.
fn complete(path: PathBuf) -> Result<PathBuf> {
    let end = path.extension();
    if end.is_some_and(|end| end.eq_ignore_ascii_case(ENDING)) {
        return Ok(path);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let path = path.with_file_name(format!("{name}.{ENDING}"));
    ensure!(
        !path.exists(),
        "{} is already there. Choose it in the dialog to replace it.",
        path.display()
    );
    Ok(path)
}

/// Someone else may read an exported file, as any other file of the user.
fn write_file(path: &Path, text: &str) -> Result<()> {
    put(document::unnamed(folder(path)?)?, path, text)
}

fn write(path: &Path, text: &str) -> Result<()> {
    put(tempfile::NamedTempFile::new_in(folder(path)?)?, path, text)
}

fn folder(path: &Path) -> Result<&Path> {
    let folder = path.parent().context("Missing folder")?;
    fs::create_dir_all(folder)?;
    Ok(folder)
}

fn put(mut file: tempfile::NamedTempFile, path: &Path, text: &str) -> Result<()> {
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    document::replace(file, path).with_context(|| format!("Cannot write {}", path.display()))
}

pub(super) fn wanted(folder: &Path) -> Vec<String> {
    let text = fs::read(folder.join(WANTED)).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

fn want(folder: &Path, ids: &[String]) -> Result<()> {
    let path = folder.join(WANTED);
    if !ids.is_empty() {
        return write(&path, &serde_json::to_string(ids)?);
    }
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// The files of a profile that an import writes.
fn plan(
    template: &Template,
    draft: &Draft,
    profile: &Profile,
    data: &Path,
    machine: &BTreeSet<String>,
) -> Result<Vec<(PathBuf, String)>> {
    let taken = |part: Part| draft.source(part) == Source::Copy && !profile.shared.has(part);
    let mut files = vec![];
    for part in [Part::Settings, Part::Keys, Part::Tasks] {
        let Some(mut text) = template.file(part)?.filter(|_| taken(part)) else {
            continue;
        };
        let path = profile.file(data, part);
        if part == Part::Settings {
            let own = match path.try_exists()? {
                true => document::read(&path)?.text.to_string(),
                false => String::new(),
            };
            text = portable(&text, &own, machine)?;
        }
        files.push((path, text));
    }
    if taken(Part::Snippets) {
        let folder = profile.file(data, Part::Snippets);
        let all = template.snippets()?.into_iter();
        files.extend(all.map(|(name, text)| (folder.join(name), text)));
    }
    for (path, _) in &files {
        ensure!(
            !path.is_symlink(),
            "Cannot write {} through a symbolic link",
            path.display()
        );
    }
    Ok(files)
}

impl Workbench {
    /// Settings that extensions have for one computer.
    fn machine_settings(&self) -> BTreeSet<String> {
        let machine = |scope: &str| matches!(scope, "machine" | "machine-overridable");
        let all = self.preferences.iter().filter(|p| machine(&p.scope));
        all.map(|p| p.key.clone()).collect()
    }

    /// The look of this window. All profiles share it.
    pub(in crate::workbench) fn window_look(&self) -> Look {
        let mut look = Look::new();
        self.add_arrangement(&mut look);
        self.add_places(&mut look);
        look
    }

    /// Show what a file about this profile can have.
    pub(super) fn start_export(
        &mut self,
        profile: Profile,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (machine, look) = (self.machine_settings(), self.window_look());
        let places =
            settings::profile().and_then(|data| Ok((data, self.workspace.project.profile()?)));
        let Some((data, workspace)) = self.profile_failed(places, cx) else {
            return;
        };
        let read = cx.background_spawn(async move {
            let all = gather(&data, &profile, &workspace, &machine, &look)?;
            Ok((all, profile))
        });
        cx.spawn_in(w, async move |this, cx| {
            let found = read.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let Some((template, profile)) = app.profile_failed(found, cx) else {
                    return;
                };
                let Some(page) = app.profile_page() else {
                    return;
                };
                if page.chosen.as_ref() != Some(&profile.id) {
                    return;
                }
                let default = profile.is_default();
                page.export = Some(Export {
                    rows: rows(&template, &profile),
                    profile,
                    template,
                });
                // The default profile has no name that another one could have.
                if default {
                    let name = page.name.clone();
                    name.update(cx, |input, cx| input.set_value("", w, cx));
                    w.focus(&name.focus_handle(cx), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Why the export can't go on now.
    pub(in crate::workbench) fn export_problem(
        &self,
        page: &page::Page,
        cx: &App,
    ) -> Option<&'static str> {
        let export = page.export.as_ref()?;
        if export.profile.is_default() && page.name.read(cx).value().trim().is_empty() {
            return Some(say("Profile name must be provided."));
        }
        let any = export.rows.iter().any(|row| row.on);
        (!any).then_some("Choose what the file should have.")
    }

    /// Ask for the file and write it.
    pub(super) fn finish_export(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Profiles(_)));
        let Some(Tab::Profiles(page)) = ix.map(|ix| &self.tabs[ix]) else {
            return;
        };
        let Some(export) = page
            .export
            .as_ref()
            .filter(|_| self.export_problem(page, cx).is_none())
        else {
            return;
        };
        let mut file = export.template.only(&export.rows);
        if export.profile.is_default() {
            file.name = page.name.read(cx).value().trim().to_owned();
        }
        let name = file.name.clone();
        let text = file.text();
        let ask = Question {
            types: vec![ENDING.into()],
            ..Question::new(Kind::Save, self.file_folder())
                .title("Save Profile")
                .name(&file_name(&name))
        };
        let path = self.ask_path(ask, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Some(path) = path.await else {
                return;
            };
            let written = cx
                .background_spawn(async move { write_file(&complete(path)?, &text?) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.profile_failed(written, cx).is_none() {
                    return;
                }
                if let Some(page) = app.profile_page() {
                    page.export = None;
                }
                let text = format!("Profile '{name}' was exported successfully.");
                app.message("info", text, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Ask for a file and show what it has.
    pub(super) fn import_profile(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_profiles(None, w, cx);
        let ask = Question {
            types: vec![ENDING.into()],
            ..Question::new(Kind::File, self.file_folder()).title("Select Profile Template File")
        };
        let path = self.ask_path(ask, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Some(path) = path.await else {
                return;
            };
            let read = cx.background_spawn(async move { Template::read(&path) });
            let template = read.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if let Some(template) = app.profile_failed(template, cx) {
                    app.new_profile(Origin::File(Rc::new(template)), w, cx);
                }
            });
        })
        .detach();
    }

    /// Create the profile of a file, or ask to replace one with its name.
    pub(super) fn finish_import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let registry = self.profiles.registry.clone();
        let Some(draft) = self.profile_page().and_then(|page| page.draft.as_ref()) else {
            return;
        };
        let Some(old) = registry.named(draft.name.trim()) else {
            let result = self.write_import(None, w, cx);
            self.profile_failed(result, cx);
            return;
        };
        let question = format!(
            "Profile with name '{}' already exists. Do you want to replace its contents?",
            old.name
        );
        let answers = &["Replace", "Cancel"];
        let answer = w.ask(PromptLevel::Info, &question, None, answers, cx);
        cx.spawn_in(w, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_here(cx, |app, w, cx| {
                    let result = app.write_import(Some(old), w, cx);
                    app.profile_failed(result, cx);
                });
            }
        })
        .detach();
    }

    fn write_import(
        &mut self,
        old: Option<Profile>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let machine = self.machine_settings();
        let data = settings::profile()?;
        let registry = self.profiles.registry.clone();
        let Some(draft) = self.profile_page().and_then(|page| page.draft.as_ref()) else {
            return Ok(());
        };
        let Origin::File(template) = &draft.from else {
            return Ok(());
        };
        let template = template.clone();
        let made = Profile::new(&draft.name, draft.icon.clone(), draft.shared());
        let is_new = old.is_none();
        let profile = match old {
            Some(old) if old.is_default() => old,
            Some(old) => Profile { id: old.id, ..made },
            None => made,
        };
        let default = profile.is_default();
        if !default {
            let own = (!is_new).then_some(profile.id.as_str());
            if let Some(problem) = registry.problem(&profile.name, profile.shared, own) {
                anyhow::bail!(problem);
            }
        }
        // Read everything before the first change.
        let files = plan(&template, draft, &profile, &data, &machine)?;
        let extensions =
            draft.source(Part::Extensions) == Source::Copy && !profile.shared.has(Part::Extensions);
        let named = match extensions {
            true => template.extensions()?,
            false => vec![],
        };
        let look = match draft.look {
            true => Some(template.look()?),
            false => None,
        };
        let folder = profile.folder(&data);
        let result = (|| -> Result<()> {
            fs::create_dir_all(&folder)?;
            files
                .iter()
                .try_for_each(|(path, text)| write(path, text))?;
            if extensions {
                let ids = named.iter().filter(|ext| !ext.disabled);
                let ids: Vec<_> = ids.map(|ext| ext.identifier.id.clone()).collect();
                want(&folder, &ids)?;
                if !default {
                    turn_off(&profile.file(&data, Part::Extensions), &named)?;
                }
            }
            if !default {
                self.edit_profiles(
                    |registry| match is_new {
                        true => registry.add(profile.clone()),
                        false => registry.change(profile.clone()),
                    },
                    w,
                    cx,
                )?;
            }
            Ok(())
        })();
        if result.is_err() && is_new {
            model::discard(&data, &profile.id)?;
        }
        result?;
        if let Some(look) = look {
            self.take_arrangement(&look, cx);
            self.take_places(&look, w, cx);
        }
        if let Some(page) = self.profile_page() {
            page.draft = None;
        }
        self.show_profile(Some(profile.id), w, cx);
        Ok(())
    }

    /// The extensions that the shown profile still wants from its file.
    pub(super) fn look_up_wanted(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.profile_page() else {
            return;
        };
        let ids = page.extensions.wanted.clone();
        self.import_extensions(ids, w, cx);
    }

    pub(super) fn forget_wanted(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.shown_profile() else {
            return;
        };
        let forgotten = settings::profile().and_then(|data| want(&profile.folder(&data), &[]));
        if self.profile_failed(forgotten, cx).is_some()
            && let Some(page) = self.profile_page()
        {
            page.extensions.wanted.clear();
        }
        self.load_profile_rows(w, cx);
    }
}

/// Extensions of the app itself that are off in the file.
fn turn_off(dir: &Path, named: &[Named]) -> Result<()> {
    let off = named.iter().filter(|ext| ext.disabled);
    let off: Vec<_> = off
        .map(|ext| ext.identifier.id.as_str())
        .filter(|id| extensions::built_in(id))
        .collect();
    if off.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let _lock = crate::installed::plan::lock(dir)?;
    let before = enablement::read(dir)?;
    enablement::change_all(dir, &before, &off, false)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> Registry {
        Registry::default()
    }

    /// A profile with something in every part.
    fn full(data: &Path) -> Result<Profile> {
        let profile = Profile::new("Work", Some("rocket".into()), Default::default());
        let folder = profile.folder(data);
        fs::create_dir_all(folder.join("snippets"))?;
        let write = |name: &str, text: &str| fs::write(folder.join(name), text);
        write(
            "settings.json",
            "{\n  // Mine\n  \"editor.tabSize\": 2,\n  \"git.path\": \"x\"\n}\n",
        )?;
        write("keybindings.json", "[{\"key\":\"f1\",\"command\":\"a\"}]")?;
        write("tasks.json", "{\"version\":\"2.0.0\",\"tasks\":[{},{}]}")?;
        write("snippets/rust.json", "{}")?;
        write("snippets/notes.txt", "")?;
        write("snippets/all.code-snippets", "{ }")?;
        Ok(profile)
    }

    #[test]
    fn a_profile_survives_the_way_through_a_file() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let (one, two) = (temp.path().join("one"), temp.path().join("two"));
        let profile = full(&one)?;
        let workspace = one.join("installed").join("folder");
        fs::create_dir_all(profile.file(&one, Part::Extensions))?;
        let look = Look::from([("workbench.panel.alignment".into(), "left".into())]);
        let all = gather(&one, &profile, &workspace, &BTreeSet::new(), &look)?;
        let found = rows(&all, &profile);
        let about: Vec<_> = found.iter().map(|row| (row.piece, &*row.about)).collect();
        assert_eq!(
            about,
            [
                (Piece::Part(Part::Settings), "1 setting"),
                (Piece::Part(Part::Keys), "1 shortcut"),
                (Piece::Part(Part::Snippets), "all.code-snippets, rust.json"),
                (Piece::Part(Part::Tasks), "2 tasks"),
                (Piece::Look, "Places of views, and what is hidden"),
            ]
        );
        assert!(found.iter().all(|row| row.on));

        let path = temp.path().join("Work.code-profile");
        write(&path, &all.text()?)?;
        let file = Template::read(&path)?;
        assert_eq!(file, all);
        let draft = Draft::new(Origin::File(Rc::new(file.clone())), &registry());
        assert_eq!(
            (draft.name.as_str(), draft.icon.as_deref()),
            ("Work", Some("rocket"))
        );
        let copy = Profile::new(&draft.name, None, draft.shared());
        let files = plan(&file, &draft, &copy, &two, &BTreeSet::new())?;
        for (path, text) in &files {
            write(path, text)?;
        }
        assert_eq!(files.len(), 5);
        let read = |path: &str| fs::read_to_string(copy.folder(&two).join(path));
        assert!(read("settings.json")?.contains("// Mine"));
        assert!(!read("settings.json")?.contains("git.path"));
        assert_eq!(read("snippets/all.code-snippets")?, "{ }");
        assert!(read("snippets/notes.txt").is_err());
        Ok(())
    }

    #[test]
    fn an_export_replaces_no_file_that_nobody_chose() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = |name: &str| temp.path().join(name);
        let whole = path("Work.code-profile");
        assert_eq!(complete(path("Work"))?, whole);
        assert_eq!(complete(path("v1.2"))?, path("v1.2.code-profile"));
        write_file(&whole, "one")?;
        assert!(complete(path("Work")).is_err());
        // The dialog has asked about this one.
        assert_eq!(complete(whole.clone())?, whole);
        assert_eq!(complete(path("a.Code-Profile"))?, path("a.Code-Profile"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |path: &Path| fs::metadata(path).map(|data| data.permissions().mode());
            let usual = path("usual");
            fs::write(&usual, "")?;
            assert_eq!(mode(&whole)?, mode(&usual)?);
        }
        Ok(())
    }

    #[test]
    fn a_file_has_only_what_the_user_chose() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut profile = full(temp.path())?;
        fs::write(temp.path().join("keybindings.json"), "[]")?;
        profile.shared.set(Part::Keys, true);
        fs::create_dir_all(profile.file(temp.path(), Part::Extensions))?;
        let workspace = temp.path().join("installed").join("folder");
        let look = Look::new();
        let all = gather(temp.path(), &profile, &workspace, &BTreeSet::new(), &look)?;
        let mut rows = rows(&all, &profile);
        // What comes from Default isn't chosen at first.
        assert_eq!(rows[1].about, "0 shortcuts · From Default Profile");
        assert!(rows[0].on && !rows[1].on);
        rows[3].on = false;
        let file = all.only(&rows);
        assert!(file.has(Part::Settings) && file.has(Part::Snippets) && file.has_look());
        assert!(!file.has(Part::Keys) && !file.has(Part::Tasks));

        // An import can leave out something too.
        let mut draft = Draft::new(Origin::File(Rc::new(file.clone())), &registry());
        assert_eq!(draft.source(Part::Settings), Source::Copy);
        assert_eq!(draft.source(Part::Keys), Source::Own);
        draft.sources[Part::Settings as usize] = Source::Own;
        let copy = Profile::new("Other", None, draft.shared());
        let files = plan(&file, &draft, &copy, temp.path(), &BTreeSet::new())?;
        assert!(
            files
                .iter()
                .all(|(path, _)| path.parent().unwrap().ends_with("snippets"))
        );
        assert_eq!(files.len(), 2);
        Ok(())
    }

    #[test]
    fn a_profile_remembers_the_extensions_that_it_wants() -> Result<()> {
        let temp = tempfile::tempdir()?;
        assert!(wanted(temp.path()).is_empty());
        want(temp.path(), &[])?;
        want(temp.path(), &["a.one".to_owned()])?;
        assert_eq!(wanted(temp.path()), ["a.one"]);
        want(temp.path(), &[])?;
        assert!(wanted(temp.path()).is_empty());
        let named = |id: &str| Named {
            identifier: Id { id: id.into() },
            disabled: true,
            ..Default::default()
        };
        let dir = temp.path().join("extensions");
        turn_off(&dir, &[named("a.one")])?;
        assert!(!dir.exists());
        turn_off(&dir, &[named("a.one"), named("vscode.git")])?;
        let off = enablement::read(&dir)?;
        assert_eq!(off.iter().collect::<Vec<_>>(), ["vscode.git"]);
        Ok(())
    }

    #[test]
    fn many_names_are_only_counted() {
        assert_eq!(names(["a", "b"].into_iter()), "a, b");
        let many = ["a", "b", "c", "d", "e", "f", "g"];
        assert_eq!(names(many.into_iter()), "a, b, c, d, e and 2 more");
        assert_eq!(
            (count(1, "task"), count(2, "task")),
            ("1 task".into(), "2 tasks".into())
        );
    }
}
