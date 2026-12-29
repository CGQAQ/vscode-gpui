//! What a terminal is called, and the picture in front of its name. Two
//! settings with variables make the names, unless someone chose one.
use super::*;
use crate::workbench::locale::say;
use crate::{
    remote,
    terminal::About,
    theme,
    workbench::{frame::fill, view},
};
use gpui::App;

pub(super) const TITLE: &str = "${process}";
pub(super) const DETAIL: &str =
    "${task}${separator}${local}${separator}${host}${separator}${cwdFolder}";
pub(super) const SEPARATOR: &str = " - ";

/// How a terminal differs from the others in a list.
#[derive(Clone, Default)]
pub(super) struct Face {
    /// A name that does not change by itself.
    pub name: Option<String>,
    /// The name of an icon.
    pub icon: Option<String>,
    /// The name of a color in the theme.
    pub color: Option<String>,
    /// Shown in place of the icon.
    pub picture: Option<std::rc::Rc<crate::host::TreeIcon>>,
    pub label: Label,
}

impl Face {
    pub fn new(name: Option<String>, icon: Option<&str>) -> Self {
        Self {
            name,
            icon: icon.map(str::to_owned),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Label {
    pub title: String,
    /// Shown behind the title in a weaker color.
    pub detail: String,
}

impl Label {
    pub fn whole(&self, separator: &str) -> String {
        match self.detail.is_empty() {
            true => self.title.clone(),
            false => format!("{}{separator}{}", self.title, self.detail),
        }
    }
}

/// What the variables stand for.
struct Facts<'a> {
    about: &'a About,
    task: bool,
    /// The workspace folder that the terminal belongs to, by name and path.
    folder: Option<(&'a str, &'a Path)>,
    /// There are several of them.
    several: bool,
    home: Option<&'a Path>,
    /// It runs here, while the folder of the window is elsewhere.
    local: bool,
}

struct Templates {
    title: String,
    detail: String,
    separator: String,
}

impl Facts<'_> {
    fn value(&self, name: &str) -> String {
        let root = self.folder.map(|(_, path)| path);
        let here = self.about.folder.as_deref().or(root);
        match name {
            "cwd" => here.map_or(String::new(), |here| near(here, self.home)),
            "cwdFolder" => here
                .filter(|here| self.several || root.is_some_and(|root| !same(here, root)))
                .map_or(String::new(), base),
            "workspaceFolder" => root.map_or(String::new(), base),
            "workspaceFolderName" => self.folder.map_or("", |(name, _)| name).to_owned(),
            "process" => self.about.program.clone(),
            "sequence" => self.about.title.clone(),
            "task" if self.task => say("Task").into(),
            "local" if self.local => say("Local").into(),
            "shellType" => self.about.shell.into(),
            "shellCommand" => self.about.command.clone(),
            _ => String::new(),
        }
    }

    fn label(&self, chosen: Option<&str>, templates: &Templates) -> Label {
        let clean = |text: &str| {
            let text: String = text.chars().filter(|ch| !"\n\r\t".contains(*ch)).collect();
            text.trim().to_owned()
        };
        let fill = |template: &str| {
            clean(&fill(template.trim(), &templates.separator, |name| {
                self.value(name)
            }))
        };
        let title = match chosen {
            // Nothing to fill in means the program, whatever the name is.
            _ if templates.title.trim().is_empty() => String::new(),
            Some(name) => clean(name),
            None => fill(&templates.title),
        };
        let usual = || match self.about.program.as_str() {
            "" => chosen.map_or("Terminal".into(), clean),
            program => program.to_owned(),
        };
        Label {
            title: Some(title)
                .filter(|title| !title.is_empty())
                .unwrap_or_else(usual),
            detail: fill(&templates.detail),
        }
    }
}

fn base(folder: &Path) -> String {
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Shells do not always write a folder like the workspace does.
fn same(one: &Path, other: &Path) -> bool {
    let plain = |path: &Path| {
        let path: PathBuf = path.components().collect();
        let path = path.to_string_lossy().into_owned();
        match cfg!(target_os = "linux") {
            true => path,
            false => path.to_lowercase(),
        }
    };
    plain(one) == plain(other)
}

/// Other systems write the home folder as `~`.
fn near(folder: &Path, home: Option<&Path>) -> String {
    let rest = home.and_then(|home| folder.strip_prefix(home).ok());
    match rest.filter(|_| !remote::on_windows(folder)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => remote::label(folder),
    }
}

impl Workbench {
    pub(super) fn keep_terminal(&mut self, id: Id, pane: Pane, cx: &mut Context<Self>) {
        self.terminals.panes.insert(id, pane);
        self.name_terminals(cx);
    }

    /// Work out all names again, after anything in them can have changed. True
    /// if an editor has a new one.
    pub(in crate::workbench) fn name_terminals(&mut self, cx: &mut Context<Self>) -> bool {
        let text = |name: &str, usual: &str| {
            let text = self.terminal_setting(name).as_str();
            text.unwrap_or(usual).to_owned()
        };
        let templates = Templates {
            title: text("tabs.title", TITLE),
            detail: text("tabs.description", DETAIL),
            separator: text("tabs.separator", SEPARATOR),
        };
        let project = &self.workspace.project;
        let here = std::env::home_dir();
        let home = match self.authority() {
            Some(_) => self.distant.home.clone(),
            None => here.clone(),
        };
        let label = |id: &Id, pane: &Pane| {
            let about = pane.terminal.read(cx).about();
            let folder = project.folder(&pane.folder);
            let local = self.is_local_shell(*id);
            let facts = Facts {
                about: &about,
                task: pane.panel_only && matches!(id, Id::Extension(_)),
                folder: folder.map(|folder| (folder.name.as_str(), folder.path.as_path())),
                several: project.multi(),
                home: if local { &here } else { &home }.as_deref(),
                local,
            };
            facts.label(pane.face.name.as_deref(), &templates)
        };
        let panes = self.terminals.panes.iter();
        let labels: Vec<_> = panes.map(|(id, pane)| (*id, label(id, pane))).collect();
        let mut renamed = false;
        for (id, label) in labels {
            let Some(pane) = self.terminals.panes.get_mut(&id) else {
                continue;
            };
            if pane.face.label == label {
                continue;
            }
            for tab in &mut self.tabs {
                if let Tab::Terminal(page) = tab
                    && page.terminal_id() == id
                {
                    renamed |= page.title != label.title;
                    page.title = label.title.clone();
                }
            }
            let title = (pane.face.label.title != label.title).then(|| label.title.clone());
            pane.face.label = label;
            if let Some(title) = title {
                self.tell_terminal(id, "title", json!({ "title": title }));
            }
            cx.notify();
        }
        renamed
    }

    /// The icon of a terminal, in its own color or in this one.
    pub(in crate::workbench) fn terminal_icon(
        &self,
        id: Id,
        size: f32,
        color: u32,
        cx: &App,
    ) -> gpui::AnyElement {
        let face = self.terminals.panes.get(&id).map(|pane| &pane.face);
        if let Some(picture) = face.and_then(|face| face.picture.as_ref())
            && let Some(picture) = self.item_picture(picture, false, color, color, cx)
        {
            return picture;
        }
        let setting = |name: &str| self.terminal_setting(name).as_str();
        let icon = face.and_then(|face| face.icon.as_deref());
        let icon = icon.or_else(|| setting("tabs.defaultIcon"));
        let (icon, glyph) = icon
            .and_then(|name| Some((name, symbols::named(name)?)))
            .unwrap_or(("terminal", icons::TERMINAL));
        let own = face.and_then(|face| face.color.as_deref());
        let own = own.or_else(|| setting("tabs.defaultColor"));
        let own = own.and_then(|name| theme::named_color(cx, name, theme::palette(cx).panel));
        view::icon(
            self.product_icons.get(icon, glyph),
            size,
            own.unwrap_or(color),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(folder: Option<&Path>) -> About {
        About {
            program: "node".into(),
            folder: folder.map(Path::to_owned),
            title: "watch\ting".into(),
            command: "npm run watch".into(),
            shell: "pwsh",
        }
    }

    fn templates(title: &str, detail: &str) -> Templates {
        Templates {
            title: title.into(),
            detail: detail.into(),
            separator: " - ".into(),
        }
    }

    #[test]
    fn variables_stand_for_what_the_terminal_does() {
        let root = std::env::temp_dir().join("app");
        let sub = root.join("sub");
        let about = about(Some(&sub));
        let mut facts = Facts {
            about: &about,
            task: false,
            folder: Some(("App", &root)),
            several: false,
            home: None,
            local: false,
        };
        let title =
            |facts: &Facts, template: &str| facts.label(None, &templates(template, "")).title;
        for (template, expected) in [
            ("${process}", "node"),
            ("${sequence}", "watching"),
            ("${shellType}: ${shellCommand}", "pwsh: npm run watch"),
            ("${workspaceFolder}${separator}${cwdFolder}", "app - sub"),
            ("${workspaceFolderName}", "App"),
            ("${task}${separator}${process}", "node"),
            // Nothing is left, so the program is.
            ("${local}${separator}${progress}", "node"),
            ("  ", "node"),
        ] {
            assert_eq!(title(&facts, template), expected, "{template}");
        }
        assert_eq!(title(&facts, "${cwd}"), sub.display().to_string());
        facts.task = true;
        assert_eq!(
            title(&facts, "${task}${separator}${process}"),
            "Task - node"
        );
        facts.local = true;
        assert_eq!(title(&facts, "${local}: ${process}"), "Local: node");
        facts.about = &about;
        facts.folder = Some(("App", &sub));
        assert_eq!(title(&facts, "${cwdFolder}${process}"), "node");
        facts.several = true;
        assert_eq!(title(&facts, "${cwdFolder}"), "sub");
    }

    #[test]
    fn a_chosen_name_stays_and_the_rest_goes_on() {
        let root = std::env::temp_dir().join("app");
        let about = about(Some(&root.join("sub")));
        let facts = Facts {
            about: &about,
            task: false,
            folder: Some(("App", &root)),
            several: false,
            home: None,
            local: false,
        };
        let label = facts.label(Some("My\nserver"), &templates("${process}", "${cwdFolder}"));
        assert_eq!(
            (label.title.as_str(), label.detail.as_str()),
            ("Myserver", "sub")
        );
        assert_eq!(label.whole(" - "), "Myserver - sub");
        assert_eq!(facts.label(Some("My"), &templates("", "")).title, "node");
        let unknown = About::default();
        let facts = Facts {
            about: &unknown,
            ..facts
        };
        assert_eq!(
            facts.label(None, &templates("${process}", "")).title,
            "Terminal"
        );
        assert_eq!(facts.label(Some("Pty"), &templates("", "")).title, "Pty");
    }

    #[test]
    fn folders_are_the_same_in_every_spelling() {
        let dir = std::env::temp_dir().join("app");
        assert!(same(&dir, &dir.join("")) && !same(&dir, &dir.join("sub")));
        if cfg!(windows) {
            assert!(same(Path::new(r"c:\Work\app\"), Path::new("C:/work/app")));
            assert_eq!(
                near(Path::new(r"C:\me\a"), Some(Path::new(r"C:\me"))),
                r"C:\me\a"
            );
        } else {
            let home = Some(Path::new("/home/me"));
            assert_eq!(near(Path::new("/home/me/a"), home), "~/a");
            assert_eq!(near(Path::new("/home/me"), home), "~");
            assert_eq!(near(Path::new("/home/you"), home), "/home/you");
        }
    }
}
