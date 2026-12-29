//! Several extensions at once go from one computer to the other one, if they
//! are missing there.
use super::{there::Aim, *};
use crate::{
    installed::allowed::Candidate,
    workbench::{
        distant::extensions::Door,
        gallery::recommend::MOST,
        notices::{
            model::{Act, Button, Level, Notice},
            text::Text,
        },
    },
};

/// From this computer to the one that has the folder.
pub(in crate::workbench) const THERE: &str = "workbench.extensions.installLocalExtensions";
/// The other way. The name comes from Code - OSS.
pub(in crate::workbench) const HERE: &str =
    "workbench.extensions.actions.installLocalExtensionsInRemote";
const DEFAULTS: &str = "remote.defaultExtensionsIfInstalledLocally";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, THERE | HERE)
}

struct Row {
    id: String,
    name: String,
    version: String,
}

/// The extensions that are on one computer only. The user checks some.
pub(in crate::workbench) struct Menu {
    aim: Aim,
    title: String,
    rows: Vec<Row>,
    pub checked: BTreeSet<usize>,
}

impl Menu {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (index, row) in self.rows.iter().enumerate() {
            add(index, &row.name, &row.version);
        }
    }

    pub fn toggle(&mut self, index: usize) {
        if !self.checked.remove(&index) {
            self.checked.insert(index);
        }
    }

    fn chosen(self) -> (Aim, Vec<String>) {
        let rows = self.rows.into_iter().enumerate();
        let chosen = rows.filter(|(index, _)| self.checked.contains(index));
        (self.aim, chosen.map(|(_, row)| row.id).collect())
    }
}

impl Workbench {
    fn missing_on(&self, aim: Aim) -> Vec<Row> {
        let ids: Vec<String> = match aim {
            Aim::Here => {
                let there = self.far_versions().into_keys();
                there.filter(|id| !self.is_installed(id)).collect()
            }
            _ => {
                let own = self.installed.iter();
                let ids = own.filter_map(|path| path.file_stem()?.to_str());
                ids.filter(|id| matches!(self.other_side(id), Some((_, Aim::There))))
                    .map(str::to_owned)
                    .collect()
            }
        };
        let allowed = &installed::policy::current().allowed;
        let mut rows: Vec<Row> = ids
            .into_iter()
            .filter(|id| allowed.refusal(Candidate::any(id)).is_none())
            .map(|id| {
                let info = self.local_info(&id);
                let version = match aim {
                    Aim::Here => self.far_version(&id),
                    _ => info.map(|info| info.version.as_str()),
                };
                Row {
                    name: info.map_or(&id, |info| &info.name).clone(),
                    version: version.unwrap_or_default().to_owned(),
                    id,
                }
            })
            .collect();
        rows.sort_by_key(|row| row.name.to_lowercase());
        rows
    }

    /// Ask which extensions the other computer gets, or this one.
    pub(in crate::workbench) fn choose_for_side(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.authority().is_none() {
            return;
        }
        if let Door::Closed(reason) = self.far_door() {
            return self.message("info", reason, cx);
        }
        let (aim, title) = match id {
            HERE => (Aim::Here, "Install Remote Extensions Locally".to_owned()),
            _ => {
                let place = self.far_place();
                (Aim::There, format!("Install Local Extensions in '{place}'"))
            }
        };
        let rows = self.missing_on(aim);
        if rows.is_empty() {
            return self.message("info", "There are no extensions to install.", cx);
        }
        let menu = Menu {
            aim,
            title,
            rows,
            checked: BTreeSet::new(),
        };
        self.pick(Picker::OtherSide(menu), w, cx);
    }

    pub(in crate::workbench) fn install_checked(
        &mut self,
        menu: Menu,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (aim, ids) = menu.chosen();
        self.copy_extensions(aim, ids, w, cx);
    }

    /// Install extensions of one computer on the other one, too.
    pub(in crate::workbench) fn copy_extensions(
        &mut self,
        aim: Aim,
        mut ids: Vec<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let all = ids.len();
        ids.truncate(MOST);
        if ids.is_empty() {
            return;
        }
        let rest = match all > ids.len() {
            true => format!(
                "These are the first {} of {all}. Run the command again for the others.\n\n",
                ids.len()
            ),
            false => String::new(),
        };
        let place = self.side_name(aim);
        let detail = format!(
            "Code GPUI will send these extension IDs to Open VSX and download the newest \
             versions for {place} for review. Nothing is installed until you approve the \
             complete list.\n\n{rest}{}",
            ids.join("\n")
        );
        let question = Question {
            ask: Some(("Look up these extensions?", detail)),
            nothing: format!("Open VSX has no version of these extensions for {place}."),
            aim,
            ..Default::default()
        };
        let originals: Vec<_> = ids.iter().map(|id| self.original(id)).collect();
        self.prepare_install(
            format!("extensions for {place}"),
            question,
            move |dir, installed, session| {
                Plan::chosen_with(dir, installed, session, &ids, |id, dir| {
                    let own = originals.iter().find(|own| own.id == id);
                    own.context("Unknown extension")?.fetch(dir)
                })
            },
            w,
            cx,
        );
    }

    /// The user can name extensions that belong on every computer. The window
    /// offers those that are missing, once.
    pub(in crate::workbench) fn offer_defaults_there(&mut self, cx: &mut Context<Self>) {
        let wanted = self.settings.get(DEFAULTS, "").as_array();
        let ids = wanted.into_iter().flatten().filter_map(Value::as_str);
        let mut missing: Vec<String> = vec![];
        for id in ids {
            let known = missing.iter().any(|other| other.eq_ignore_ascii_case(id));
            if !known && self.is_installed(id) && self.far_version(id).is_none() {
                missing.push(id.to_owned());
            }
        }
        if missing.is_empty() || !matches!(self.far_door(), Door::Open(_)) {
            return;
        }
        let name = |id: &String| self.local_info(id).map_or(id, |ext| &ext.name).clone();
        let names: Vec<_> = missing.iter().map(name).collect();
        let text = format!(
            "Your settings name extensions for other computers. {} doesn't have: {}.",
            self.far_place(),
            names.join(", ")
        );
        let buttons = vec![Button {
            label: "Install…".to_owned(),
            act: Act::SendThere(missing),
        }];
        let notice = Notice::new(Level::Info, Text::plain(phrase(&text))).with_buttons(buttons);
        self.post(notice, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_checked_extensions_are_chosen() {
        let row = |name: &str| Row {
            id: format!("test.{name}"),
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
        };
        let mut menu = Menu {
            aim: Aim::There,
            title: "Install".to_owned(),
            rows: ["one", "two", "three"].map(row).into(),
            checked: BTreeSet::new(),
        };
        for index in [2, 1, 0, 1] {
            menu.toggle(index);
        }
        let mut shown = vec![];
        menu.choices(|index, name, version| shown.push(format!("{index} {name} {version}")));
        assert_eq!(shown, ["0 one 1.0.0", "1 two 1.0.0", "2 three 1.0.0"]);
        let (aim, ids) = menu.chosen();
        assert_eq!(aim, Aim::There);
        assert_eq!(ids, ["test.one", "test.three"]);
    }
}
