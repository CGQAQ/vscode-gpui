//! The list of the profiles, to start one of them or to use it from now on.
//! It also asks for the name of a new profile.
use super::*;
use crate::workbench::quick_access::Button;

#[derive(Clone)]
enum Target {
    Open(Selection),
    /// One of an extension.
    Offer(Offer),
    Folder(usize, Selection),
    /// Some profiles of the settings can't start.
    Configure,
}

struct Row {
    label: String,
    detail: String,
    /// The first row of a group has its name.
    group: Option<&'static str>,
    icon: Option<String>,
    color: Option<String>,
    target: Target,
}

/// A profile for the settings, which gets the next typed name.
struct Naming {
    program: Value,
    taken: Vec<String>,
}

pub(in crate::workbench) struct Menu {
    project: workspace::Project,
    trusted: bool,
    default: Option<String>,
    choosing_default: bool,
    /// Alt puts the new terminal beside the one in use.
    split: bool,
    current: Option<usize>,
    rows: Vec<Row>,
    naming: Option<Naming>,
}

/// The rows as VS Code sorts them: the profiles that somebody asked for,
/// those of extensions, and the other shells of the computer. The usual one
/// is the first of its group.
fn sections(catalog: &Catalog, offers: &[Offer]) -> (Vec<Row>, Option<usize>) {
    let usual = catalog.default.as_deref();
    let is_offered = offers
        .iter()
        .any(|offer| Some(offer.label.as_str()) == usual);
    let is_usual = |choice: &Selection| match choice.name.as_deref() {
        Some(name) => Some(name) == usual,
        None => !is_offered && !usual.is_some_and(|name| catalog.has(name)),
    };
    let row = |choice: Selection| {
        let is_usual = is_usual(&choice);
        let mut detail = catalog.summary(&choice);
        if is_usual {
            detail = format!("Default · {detail}");
        }
        let face = catalog.face(&choice).unwrap_or_default();
        let row = Row {
            label: choice.name.as_deref().unwrap_or(SYSTEM).to_owned(),
            detail,
            group: None,
            icon: face.icon,
            color: face.color,
            target: Target::Open(choice),
        };
        (!is_usual, row)
    };
    let (extra, own): (Vec<_>, Vec<_>) = catalog.choices().partition(|it| catalog.is_extra(it));
    let offers = offers.iter().map(|offer| {
        let is_usual = Some(offer.label.as_str()) == usual;
        let row = Row {
            label: offer.label.clone(),
            detail: if is_usual { "Default" } else { "" }.into(),
            group: None,
            icon: offer.icon.clone(),
            color: offer.color.clone(),
            target: Target::Offer(offer.clone()),
        };
        (!is_usual, row)
    });
    let groups = [
        ("profiles", own.into_iter().map(row).collect::<Vec<_>>()),
        ("contributed", offers.collect()),
        ("detected", extra.into_iter().map(row).collect()),
    ];
    let mut rows = vec![];
    let mut current = None;
    for (name, mut group) in groups {
        // The shell of the system comes after those with a name.
        group.sort_by_cached_key(|(rest, row)| {
            let is_system = matches!(&row.target, Target::Open(choice) if choice.name.is_none());
            (*rest, is_system, row.label.to_lowercase())
        });
        if let Some((_, first)) = group.first_mut() {
            first.group = Some(name);
        }
        if group.first().is_some_and(|(rest, _)| !rest) {
            current = Some(rows.len());
        }
        rows.extend(group.into_iter().map(|(_, row)| row));
    }
    (rows, current)
}

impl Menu {
    pub(super) fn new(app: &Workbench, choosing_default: bool) -> Result<Self> {
        let own = choosing_default || app.uses_own_shells();
        let catalog = Catalog::of(app, own)?;
        let offers = match app.offers_extension_shells() {
            true => app.terminals.offers.as_slice(),
            false => &[],
        };
        let (mut rows, current) = sections(&catalog, offers);
        if !own {
            for row in &mut rows {
                row.detail = "Restricted Mode".into();
            }
        }
        let usual = app.terminal_setting("tabs.defaultIcon");
        for row in &mut rows {
            row.icon = (row.icon.take())
                .or_else(|| usual.as_str().map(str::to_owned))
                .or_else(|| Some("terminal".into()));
        }
        if catalog.skipped > 0 {
            rows.push(Row {
                label: "Configure Terminal Profiles (JSON)…".into(),
                detail: format!(
                    "{} · {} unavailable",
                    app.shell_setting("profiles"),
                    catalog.skipped
                ),
                group: None,
                icon: None,
                color: None,
                target: Target::Configure,
            });
        }
        Ok(Menu {
            project: app.workspace.project.clone(),
            trusted: app.is_trusted(),
            default: catalog.default,
            choosing_default,
            split: false,
            current,
            rows,
            naming: None,
        })
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn prompt(&self) -> &str {
        if self.naming.is_some() {
            ""
        } else if matches!(self.rows.first(), Some(row) if matches!(row.target, Target::Folder(..)))
        {
            "Select the working directory for the new terminal"
        } else if self.choosing_default {
            "Select your default terminal profile"
        } else {
            "Select the terminal profile to create"
        }
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (index, row) in self.rows.iter().enumerate() {
            add(index, &row.label, &row.detail);
        }
    }

    pub fn group(&self, index: usize) -> Option<&'static str> {
        self.rows.get(index)?.group
    }

    /// The picture of a row and its color.
    pub fn picture(&self, index: usize, cx: &gpui::App) -> (Option<&'static [u8]>, Option<u32>) {
        let Some(row) = self.rows.get(index) else {
            return (None, None);
        };
        let back = crate::theme::palette(cx).picker;
        let color = row.color.as_deref();
        let color = color.and_then(|name| crate::theme::named_color(cx, name, back));
        (row.icon.as_deref().and_then(symbols::named), color)
    }

    pub fn buttons(&self, index: usize) -> Vec<Button> {
        let target = self.rows.get(index).map(|row| &row.target);
        let is_own = matches!(target, Some(Target::Open(choice)) if choice.name.is_some());
        is_own.then_some(Button::Profile).into_iter().collect()
    }

    /// A text is asked for, and there is no list.
    pub fn is_input(&self) -> bool {
        self.naming.is_some()
    }

    /// The text below the field.
    pub fn note(&self) -> Option<&'static str> {
        self.is_input().then_some("Enter terminal profile name")
    }

    pub fn mistake(&self, typed: &str) -> Option<&'static str> {
        let naming = self.naming.as_ref()?;
        let is_taken = naming.taken.iter().any(|name| name == typed);
        is_taken.then_some("A terminal profile already exists with that name")
    }

    pub fn submit(
        self,
        item: Option<usize>,
        typed: &str,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        if let Some(naming) = self.naming {
            if typed.is_empty() {
                return;
            }
            let key = app.shell_setting("profiles");
            let saved = match app.changing_files() {
                true => Err(anyhow::anyhow!("Wait for settings to finish saving.")),
                false => app.write_setting(false, &[&key, typed], naming.program, cx),
            };
            if let Err(e) = saved {
                app.message("error", format!("Cannot save the profile. {e}"), cx);
            }
            return;
        }
        let Some(index) = item else {
            return;
        };
        let open = match self.rows.get(index).map(|row| &row.target) {
            Some(Target::Open(choice)) => Catalog::of(app, true)
                .ok()
                .and_then(|catalog| catalog.open_to_others(choice).map(str::to_owned)),
            _ => None,
        };
        app.if_sure(open, w, cx, move |app, w, cx| {
            if let Err(e) = self.run(index, app, w, cx) {
                app.message("error", format!("Terminal profile unavailable. {e}"), cx);
            }
        });
    }

    fn run(
        mut self,
        index: usize,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Result<()> {
        ensure!(
            app.workspace.project == self.project
                && self.trusted == app.is_trusted()
                && !app.folder_changes.pending,
            "Workspace changed. Select the profile again."
        );
        ensure!(index < self.rows.len(), "Profile not found.");
        self.split |= w.modifiers().alt;
        let place = match app.selected_terminal_id().filter(|_| self.split) {
            Some(id) if app.editor_index_for_terminal(id).is_some() => {
                Destination::Editor(Some(-2))
            }
            Some(id) => Destination::Panel(Some(id)),
            None => app.usual_place(),
        };
        match self.rows.swap_remove(index).target {
            Target::Configure => app.open_preference_file("settings.user", w, cx),
            Target::Offer(offer) if self.choosing_default => {
                self.use_from_now_on(Some(offer.label), app, cx)?;
            }
            Target::Offer(offer) => app.start_offer(&offer, place, None, None, w, cx),
            Target::Open(choice) if self.choosing_default => {
                let catalog = Catalog::of(app, true)?;
                ensure!(
                    self.default == catalog.default,
                    "Default profile changed. Select it again."
                );
                catalog.validate(&choice)?;
                self.use_from_now_on(choice.name, app, cx)?;
            }
            Target::Open(choice) if shell_folders(&self.project, None).len() > 1 => {
                self.rows = shell_folders(&self.project, app.editor_file().as_deref())
                    .into_iter()
                    .map(|i| {
                        let folder = &self.project.folders[i];
                        Row {
                            label: folder.name.clone(),
                            detail: workspace::full_label(&folder.path),
                            group: None,
                            icon: None,
                            color: None,
                            target: Target::Folder(i, choice.clone()),
                        }
                    })
                    .collect();
                self.current = None;
                app.pick(Picker::TerminalProfile(Box::new(self)), w, cx);
            }
            Target::Open(choice) => {
                let folder = self.project.main_index();
                app.launch_shell(folder, place, Some(choice), None, w, cx)?
            }
            Target::Folder(folder, choice) => {
                app.launch_shell(folder, place, Some(choice), None, w, cx)?
            }
        }
        Ok(())
    }

    fn use_from_now_on(
        &self,
        name: Option<String>,
        app: &mut Workbench,
        cx: &mut Context<Workbench>,
    ) -> Result<()> {
        ensure!(!app.changing_files(), "Wait for settings to finish saving.");
        let key = app.shell_setting("defaultProfile");
        app.write_preference(false, &key, json!(name), cx)?;
        let name = name.as_deref().unwrap_or(SYSTEM);
        app.message("info", format!("New terminals will use {name}."), cx);
        Ok(())
    }
}

impl Workbench {
    /// Do something with a program unless others can change it. Then only the
    /// user decides.
    fn if_sure(
        &mut self,
        open: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(file) = open else {
            return then(self, w, cx);
        };
        let question = format!(
            "This terminal profile uses a potentially unsafe path that can be modified by another user: \"{file}\". Are you sure you want to use it?"
        );
        let question = phrase(&question);
        let buttons = ["Yes", "Cancel"];
        let answer = w.ask(PromptLevel::Warning, &question, None, &buttons, cx);
        let next = cx.spawn_in(w, async move |app, cx| {
            if answer.await == Ok(0) {
                let _ = app.update_here(cx, then);
            }
        });
        next.detach();
    }

    /// Make a profile for the settings out of a row of the list.
    pub(in crate::workbench) fn configure_profile(
        &mut self,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Picker::TerminalProfile(menu)) = &self.picker else {
            return;
        };
        let Some(Target::Open(choice)) = menu.rows.get(index).map(|row| row.target.clone()) else {
            return;
        };
        self.dismiss(w, cx);
        let known = Catalog::of(self, true).and_then(|catalog| {
            let open = catalog.open_to_others(&choice).map(str::to_owned);
            Ok((catalog.definition(&choice)?, open))
        });
        let (program, open) = match known {
            Ok(known) => known,
            Err(e) => {
                return self.message("error", format!("Terminal profile unavailable. {e}"), cx);
            }
        };
        let name = choice.name.unwrap_or_default();
        self.if_sure(open, w, cx, move |app, w, cx| {
            let key = app.shell_setting("profiles");
            let own = app.settings.user[key.as_str()].as_object();
            let own = own.into_iter().flat_map(|own| own.keys().cloned());
            let system = key.rsplit('.').next().unwrap_or_default();
            let usual = model::found::common(system)
                .iter()
                .map(|name| (*name).to_owned());
            let menu = Menu {
                project: app.workspace.project.clone(),
                trusted: app.is_trusted(),
                default: None,
                choosing_default: false,
                split: false,
                current: None,
                rows: vec![],
                naming: Some(Naming {
                    program,
                    taken: usual.chain(own).collect(),
                }),
            };
            app.pick_with_query(Picker::TerminalProfile(Box::new(menu)), &name, w, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_profile_is_the_first_of_its_group() {
        let shells = |usual: Option<&str>| {
            let mut catalog = Catalog::restricted();
            catalog.add_for_test("zsh", false);
            catalog.add_for_test("bash", false);
            catalog.add_for_test("sh", true);
            catalog.add_for_test("bash (2)", true);
            catalog.default = usual.map(str::to_owned);
            catalog
        };
        let offer = |label: &str| Offer {
            id: label.into(),
            label: label.into(),
            owner: "test.one".into(),
            icon: Some("star".into()),
            color: None,
        };
        let offers = [offer("Virtual"), offer("Agent")];
        let rows = |usual| {
            let (rows, current) = sections(&shells(usual), &offers);
            let names = rows.iter().map(|row| match row.group {
                Some(group) => format!("{group}: {}", row.label),
                None => row.label.clone(),
            });
            (names.collect::<Vec<_>>().join(", "), current)
        };
        let all = |own, offers, extra| {
            format!("profiles: {own}, contributed: {offers}, detected: {extra}")
        };
        let (own, others, extra) = ("bash, zsh", "Agent, Virtual", "bash (2), sh");
        let system = format!("{SYSTEM}, {own}");
        assert_eq!(rows(None), (all(&system, others, extra), Some(0)));
        // One that is gone leaves the shell of the system.
        assert_eq!(rows(Some("fish")), (all(&system, others, extra), Some(0)));
        let last = format!("zsh, bash, {SYSTEM}");
        assert_eq!(rows(Some("zsh")), (all(&last, others, extra), Some(0)));
        let own = format!("{own}, {SYSTEM}");
        let first = all(&own, "Virtual, Agent", extra);
        assert_eq!(rows(Some("Virtual")), (first, Some(3)));
        let first = all(&own, others, "sh, bash (2)");
        assert_eq!(rows(Some("sh")), (first, Some(5)));
    }
}
