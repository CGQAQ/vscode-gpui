//! The same places by the names that VS Code has for them in a profile.
use super::*;
use crate::workbench::{explorer::sections::Section, profiles::Look};

const MOVED: &str = "views.customizations";
/// Each part with the number and the bar that VS Code has for it.
const PARTS: [(Side, u64, &str); 3] = [
    (Side::Primary, 0, "workbench.activity.pinnedViewlets2"),
    (Side::Panel, 1, "workbench.panel.pinnedPanels"),
    (Side::Secondary, 2, "workbench.auxiliarybar.pinnedPanels"),
];
/// Containers whose views are under another name than the usual one.
const VIEWS: [(&str, &str); 8] = [
    ("workbench.view.explorer", "workbench.explorer.views.state"),
    ("workbench.view.scm", "workbench.scm.views.state"),
    ("workbench.panel.markers", "workbench.panel.markers"),
    ("workbench.panel.output", "workbench.panel.output"),
    ("workbench.panel.repl", "workbench.panel.repl"),
    ("workbench.panel.comments", "workbench.panel.comments"),
    ("terminal", "terminal"),
    ("refactorPreview", "refactorPreview"),
];

fn views_key(container: &str) -> String {
    let special = VIEWS.iter().find(|(id, _)| *id == container);
    match special {
        Some((_, key)) => format!("{key}.hidden"),
        None => format!("{container}.state.hidden"),
    }
}

fn container_of(key: &str) -> Option<String> {
    let key = key.strip_suffix(".hidden")?;
    let special = VIEWS.iter().find(|(_, name)| *name == key);
    match special {
        Some((id, _)) => Some((*id).to_owned()),
        None => Some(key.strip_suffix(".state")?.to_owned()),
    }
}

/// A container in a bar, or a view in a container.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Entry {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pinned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    order: Option<f64>,
}

fn entries(look: &Look, key: &str) -> Option<Vec<Entry>> {
    let mut all: Vec<Entry> = serde_json::from_str(look.get(key)?).ok()?;
    all.retain(|entry| !entry.id.is_empty());
    // Those without a number come last, as they are.
    let last = |entry: &Entry| entry.order.unwrap_or(f64::MAX);
    all.sort_by(|a, b| last(a).total_cmp(&last(b)));
    Some(all)
}

fn names(all: &[Entry]) -> Vec<String> {
    all.iter().map(|entry| entry.id.clone()).collect()
}

/// Views that are hidden, and those that someone brought back.
fn hidden(look: &Look) -> BTreeMap<String, bool> {
    let lists = look.keys().filter(|key| container_of(key).is_some());
    let all = lists.filter_map(|key| entries(look, key)).flatten();
    all.filter_map(|entry| Some((entry.id, entry.is_hidden?)))
        .collect()
}

impl Places {
    /// `bars` has the containers of each part, and `views` those of a container.
    fn write(&self, bars: &BTreeMap<Side, Vec<String>>, look: &mut Look) {
        let moved = PARTS.iter().flat_map(|(side, number, _)| {
            let here = self.containers.iter().filter(move |(_, to)| *to == side);
            here.map(move |(id, _)| (id.clone(), json!(number)))
        });
        let moved: serde_json::Map<_, _> = moved.collect();
        let quiet: BTreeMap<_, _> = self.quiet.iter().map(|id| (id, false)).collect();
        let value = json!({"viewContainerLocations": moved, "viewLocations": self.views,
            "viewContainerBadgeEnablementStates": quiet});
        look.insert(MOVED.into(), value.to_string());
        for (side, _, key) in PARTS {
            let all = bars.get(&side).into_iter().flatten().enumerate();
            let all = all.map(|(ix, id)| Entry {
                id: id.clone(),
                pinned: Some(self.pinned(id)),
                visible: Some(false),
                order: Some(ix as f64),
                ..Default::default()
            });
            look.insert(key.into(), json!(all.collect::<Vec<_>>()).to_string());
        }
    }

    /// Nothing if the profile says nothing about places.
    fn read(look: &Look) -> Option<Self> {
        let mut places = Self::default();
        let mut any = false;
        if let Some(moved) = look.get(MOVED)
            && let Ok(moved) = serde_json::from_str::<Value>(moved)
        {
            any = true;
            let map = |key: &str| moved[key].as_object().into_iter().flatten();
            for (id, number) in map("viewContainerLocations") {
                let part = PARTS.iter().find(|part| number.as_u64() == Some(part.1));
                if let Some((side, ..)) = part {
                    places.containers.insert(id.clone(), *side);
                }
            }
            for (view, container) in map("viewLocations") {
                if let Some(container) = container.as_str() {
                    places.views.insert(view.clone(), container.to_owned());
                }
            }
            let quiet = map("viewContainerBadgeEnablementStates").filter(|(_, on)| **on == false);
            places.quiet.extend(quiet.map(|(id, _)| id.clone()));
        }
        for (side, _, key) in PARTS {
            if let Some(all) = entries(look, key) {
                any = true;
                let unpinned = all.iter().filter(|entry| entry.pinned == Some(false));
                places
                    .unpinned
                    .extend(unpinned.map(|entry| entry.id.clone()));
                places.order.insert(side, names(&all));
            }
        }
        for key in look.keys() {
            let Some(container) = container_of(key) else {
                continue;
            };
            let Some(all) = entries(look, key) else {
                continue;
            };
            if all.iter().any(|entry| entry.order.is_some()) {
                any = true;
                places.sorted.insert(container, names(&all));
            }
        }
        any.then_some(places)
    }
}

impl Workbench {
    /// Where views are in this window, and which ones someone has hidden.
    pub(in crate::workbench) fn add_places(&self, look: &mut Look) {
        let layout = &self.view_locations;
        let bars = Side::ALL.map(|side| (side, self.places(side)));
        layout.places.write(&bars.into(), look);
        let mut lists: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
        let mut add = |id: &str, is_hidden: bool, order: Option<f64>| {
            let container = layout.place(id);
            let list = lists.entry(container).or_default();
            if let Some(entry) = list.iter_mut().find(|entry| entry.id == id) {
                entry.is_hidden = Some(is_hidden);
                return;
            }
            list.push(Entry {
                id: id.to_owned(),
                is_hidden: Some(is_hidden),
                order,
                ..Default::default()
            });
        };
        for views in layout.places.sorted.values() {
            for (ix, view) in views.iter().enumerate() {
                add(view, layout.hidden(view), Some(ix as f64));
            }
        }
        for (view, hidden) in &layout.hidden {
            add(view, *hidden, None);
        }
        for section in Section::ALL {
            let shown = self.sections.shown(section);
            add(Inner::from(section).view(), !shown, None);
        }
        for (container, list) in lists {
            look.insert(views_key(&container), json!(list).to_string());
        }
    }

    /// Put the views where a profile has them, here and in the other windows.
    pub(in crate::workbench) fn take_places(
        &mut self,
        look: &Look,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(places) = Places::read(look) {
            self.change_places(|all| *all = places.clone(), w, cx);
        }
        for (view, hidden) in hidden(look) {
            match Inner::of_view(&view).and_then(Inner::section) {
                Some(section) if self.sections.shown(section) == hidden => {
                    self.show_section(section, !hidden, cx);
                }
                Some(_) => {}
                None if self.view_locations.hidden(&view) != hidden => {
                    self.hide_view(&view, hidden, cx);
                }
                None => {}
            }
        }
        self.load_views();
        self.sync_panels();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list<const N: usize>(names: [&str; N]) -> Vec<String> {
        names.map(str::to_owned).to_vec()
    }

    #[test]
    fn places_go_to_vs_code_and_back() {
        let mut places = Places::default();
        places.move_container("workbench.view.scm", Side::Panel, Side::Primary);
        let made = places.make(Side::Secondary);
        places.move_view("outline", &made, "workbench.view.explorer");
        places.toggle_count("workbench.view.scm");
        places.pin("workbench.view.search", false);
        let bars = [
            (Side::Primary, list(["workbench.view.search", "box"])),
            (Side::Panel, list(["workbench.view.scm"])),
            (Side::Secondary, vec![made.clone()]),
        ];
        let mut look = Look::new();
        places.write(&bars.clone().into(), &mut look);
        let moved: Value = serde_json::from_str(&look[MOVED]).unwrap();
        assert_eq!(
            moved["viewContainerLocations"],
            json!({"workbench.view.scm": 1, made.clone(): 2})
        );
        let bar: Value = serde_json::from_str(&look[PARTS[0].2]).unwrap();
        assert_eq!(
            bar,
            json!([
                {"id": "workbench.view.search", "pinned": false, "visible": false, "order": 0.0},
                {"id": "box", "pinned": true, "visible": false, "order": 1.0},
            ])
        );
        places.order = bars.into();
        assert_eq!(Places::read(&look), Some(places));
        assert_eq!(Places::read(&Look::new()), None);
    }

    #[test]
    fn a_profile_of_vs_code_says_what_is_hidden() {
        let look = |key: &str, value: Value| (key.to_owned(), value.to_string());
        let look = Look::from([
            look(
                "workbench.explorer.views.state.hidden",
                json!([{"id": "outline", "isHidden": true, "order": 3}, {"id": "timeline",
                "isHidden": false, "order": 1}, {"id": "npm", "isHidden": false}]),
            ),
            look(
                "workbench.view.debug.state.hidden",
                json!([{"id": "a", "isHidden": true}]),
            ),
            look("workbench.statusbar.hidden", json!(["status.problems"])),
            look("other.hidden", json!({"id": 1})),
            look(MOVED, json!([])),
        ]);
        assert_eq!(
            hidden(&look),
            BTreeMap::from([
                ("a".into(), true),
                ("npm".into(), false),
                ("outline".into(), true),
                ("timeline".into(), false),
            ])
        );
        let places = Places::read(&look).unwrap();
        let sorted = &places.sorted["workbench.view.explorer"];
        assert_eq!(*sorted, ["timeline", "outline", "npm"]);
        assert!(places.is_empty() && !places.sorted.contains_key("workbench.view.debug"));
    }

    #[test]
    fn views_have_the_names_of_vs_code() {
        for container in [
            "workbench.view.scm",
            "terminal",
            "workbench.view.extension.a",
        ] {
            assert_eq!(
                container_of(&views_key(container)).as_deref(),
                Some(container)
            );
        }
        assert_eq!(views_key("a"), "a.state.hidden");
        assert_eq!(container_of("workbench.statusbar.hidden"), None);
    }
}
