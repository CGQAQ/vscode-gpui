//! Buttons of extensions in an editor: over the lower right of it, in the
//! header of each file where a tab compares several, and beside changes. The
//! host reads their conditions for what is on the screen.
use super::title::{self, TitleArt};
use super::*;
use toolbars::Bar;

const TEXT: &str = "editor/content";
const FILE: &str = "multiDiffEditor/resource/title";
const FILES: &str = "multiDiffEditor/content";
/// Beside a change, and beside selected text in one.
const GUTTER: [&str; 2] = ["diffEditor/gutter/hunk", "diffEditor/gutter/selection"];
/// VS Code has room for three there, with the one that takes a change back.
const MOST: usize = 2;
/// The host knows only this one state of them.
const STATE: u32 = 1;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct PlaceCommand {
    key: String,
    command: String,
    at: Option<Beside>,
}

/// A change with a button beside it.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Beside {
    /// The comparison.
    pub version: u64,
    pub change: usize,
    pub selected: bool,
}

pub(in crate::workbench) struct PlaceButton {
    pub name: String,
    pub title: String,
    /// Without a picture the button has a text.
    pub art: Option<TitleArt>,
    pub tooltip: String,
    pub enabled: bool,
    pub press: Press,
}

#[derive(Clone)]
pub(in crate::workbench) enum Press {
    Run(Choice<PlaceCommand>),
    /// Opens the menu with this number.
    Open(String, usize),
    /// Opens everything that has no button.
    More(String),
}

/// `part` is a file or a side in the tab.
fn key(tab: &str, part: &str) -> String {
    format!("{tab} {part}")
}

/// A place for each side of a comparison. `file` is its file in a list.
fn sides(
    id: &str,
    tab: &Value,
    file: Option<&str>,
    is_front: bool,
    diff: &diff::DiffEditor,
) -> Vec<Value> {
    let place = |side: diff::buttons::Shown| {
        let part = diff::buttons::part(file.unwrap_or_default(), side.name);
        json!({
            "key":key(id, &part), "name":TEXT, "tab":tab, "uri":file, "side":side.name,
            "text":side.text, "focused":is_front && side.has_cursor
        })
    };
    diff.shown_sides().map(place).collect()
}

fn gutter_key(tab: &str, uri: &str, selected: bool) -> String {
    format!("{} {tab} {uri}", GUTTER[usize::from(selected)])
}

impl Workbench {
    /// Tell the host what is on the screen, when that changes.
    pub(in crate::workbench) fn sync_places(&mut self, cx: &App) {
        if self.host.is_none() {
            self.contributions.places = None;
            return;
        }
        let fills = |name: &str| self.fills(name);
        let (texts, files, whole) = (fills(TEXT), fills(FILE), fills(FILES));
        let beside = GUTTER.map(fills);
        let gutter = |tab: &str, uri: &str, diff: &diff::DiffEditor, about: &Value| {
            let selected = [false, true].into_iter();
            let shown = selected.filter(|&selected| beside[usize::from(selected)]);
            let place = |selected| {
                json!({
                    "key":gutter_key(tab, uri, selected), "name":GUTTER[usize::from(selected)],
                    "tab":about, "gutter":diff.about()
                })
            };
            Vec::from_iter(shown.map(place))
        };
        let mut places = vec![];
        let any = texts || files || whole || beside != [false, false];
        let shown = (0..self.groups.len()).filter(|_| any);
        for group in shown {
            let Some(ix) = self.groups.selected(group) else {
                continue;
            };
            let (tab, context) = (&self.tabs[ix], || self.tab_context(ix, cx));
            let id = tab.tab_id();
            let is_front = group == self.groups.focused();
            match tab {
                Tab::Doc(_) | Tab::Linked(_) | Tab::Virtual(_) | Tab::Search(_) if texts => {
                    places.extend(context().map(|tab| {
                        json!({
                            "key":key(&id, ""), "name":TEXT, "tab":tab,
                            "focused":is_front
                        })
                    }));
                }
                Tab::Diff(diff, _) if texts || beside != [false, false] => {
                    let Some(tab) = context() else {
                        continue;
                    };
                    if texts {
                        places.extend(sides(&id, &tab, None, is_front, diff));
                    }
                    if diff.cells.is_none() {
                        places.extend(gutter(&id, "", diff, &tab));
                    }
                }
                Tab::Changes(page) => {
                    let Some(tab) = context() else {
                        continue;
                    };
                    if whole {
                        places.push(json!({"key":key(&id, ""), "name":FILES, "tab":tab}));
                    }
                    let id = page.id.to_string();
                    for (uri, diff) in page.shown_files() {
                        if files {
                            places.push(json!({
                                "key":key(&id, uri), "name":FILE, "tab":tab, "uri":uri
                            }));
                        }
                        places.extend(
                            diff.into_iter()
                                .flat_map(|diff| gutter(&id, uri, diff, &tab)),
                        );
                    }
                    for (uri, diff, is_active) in page.shown_texts().filter(|_| texts) {
                        let is_front = is_front && is_active;
                        places.extend(sides(&id, &tab, Some(uri), is_front, diff));
                    }
                }
                _ => {}
            }
        }
        let places = Value::Array(places);
        let last = self.contributions.places.as_ref();
        if last.map_or(places == json!([]), |last| *last == places) {
            return;
        }
        self.send(json!({"type":"menuPlaces", "places":places}));
        self.contributions.places = Some(places);
    }

    fn fills(&self, name: &str) -> bool {
        let menus = self.contributions.menus();
        menus.is_some_and(|menus| menus.fills.iter().any(|menu| menu == name))
    }

    pub(in crate::workbench) fn fills_gutter(&self) -> bool {
        GUTTER.iter().any(|name| self.fills(name))
    }

    /// The buttons beside a change or selected text, and whether there is more
    /// in a menu.
    pub(in crate::workbench) fn beside_buttons(
        &self,
        tab: &str,
        uri: &str,
        selected: bool,
    ) -> (Vec<PlaceButton>, Option<Press>) {
        let key = gutter_key(tab, uri, selected);
        let (shown, more) = self.beside_split(&key);
        let more = (!more.is_empty()).then(|| Press::More(key.clone()));
        let button = |(item, art)| self.place_button(&key, 0, item, Some(art));
        (shown.into_iter().map(button).collect(), more)
    }

    fn beside_split(&self, key: &str) -> (Vec<(&MenuEntry, TitleArt)>, Vec<&MenuEntry>) {
        let (mut shown, mut more) = (vec![], vec![]);
        let entries = self.place_entries(key).iter();
        for item in entries.filter(|item| title::visible(item, STATE)) {
            let is_button = item.id.is_some() && item.group.starts_with("primary");
            let art = title::art(item.shown(self.alt_held(), STATE), &self.product_icons);
            match art.filter(|_| is_button && shown.len() < MOST) {
                Some(art) => shown.push((item, art)),
                None => more.push(item),
            }
        }
        (shown, more)
    }

    fn place_entries(&self, key: &str) -> &[MenuEntry] {
        let places = self.contributions.menus().map(|menus| &menus.places);
        let place = places.and_then(|places| places.iter().find(|place| place.key == key));
        place.map_or(&[], |place| place.items.as_slice())
    }

    /// The buttons over a text. All groups of the menu have some.
    pub(in crate::workbench) fn text_buttons(&self, ix: usize) -> Vec<PlaceButton> {
        self.buttons_in(&self.tabs[ix].tab_id(), "")
    }

    /// The same for one part of a tab, like a side of a comparison.
    pub(in crate::workbench) fn buttons_in(&self, tab: &str, part: &str) -> Vec<PlaceButton> {
        let key = key(tab, part);
        let entries = self.place_entries(&key).iter().enumerate();
        let entries = entries.filter(|(_, item)| title::visible(item, STATE));
        let button = |(at, item)| {
            let art = title::art(
                MenuEntry::shown(item, self.alt_held(), STATE),
                &self.product_icons,
            );
            self.place_button(&key, at, item, art)
        };
        entries.map(button).collect()
    }

    fn place_button(
        &self,
        key: &str,
        at: usize,
        item: &MenuEntry,
        art: Option<TitleArt>,
    ) -> PlaceButton {
        let held = self.alt_held();
        let keys = |id: &str| self.contributions.shortcut(id, u32::MAX);
        let press = match &item.id {
            Some(_) => Press::Run(Choice::new(item, STATE, |id| PlaceCommand {
                key: key.into(),
                command: id.into(),
                at: None,
            })),
            None => Press::Open(key.into(), at),
        };
        PlaceButton {
            name: title::name(item).to_owned(),
            // The text of a button is that of its second command, too.
            title: (item.other(STATE).filter(|_| held))
                .unwrap_or(item)
                .title
                .clone(),
            art,
            tooltip: item.hint(STATE, item.id.as_deref().and_then(keys)),
            enabled: match &press {
                Press::Run(command) => command.enabled(held),
                _ => title::enabled(item, STATE),
            },
            press,
        }
    }

    /// The buttons for one file of a comparison of several, and whether there
    /// is more in a menu. The toolbar learns about the hidden ones too.
    pub(in crate::workbench) fn file_buttons(
        &self,
        page: u64,
        uri: &str,
        bar: &Bar,
    ) -> (Vec<PlaceButton>, Option<Press>) {
        let key = key(&page.to_string(), uri);
        let sections = self.file_sections(&key, bar);
        for (item, _) in sections.hidden {
            bar.note(title::name(item), item.title.clone(), None);
        }
        let more = (!sections.overflow.is_empty()).then(|| Press::More(key.clone()));
        let buttons = sections.primary.into_iter().map(|(item, art, action)| {
            let at = match action {
                title::Action::Submenu(at, _) => at,
                _ => 0,
            };
            self.place_button(&key, at, item, Some(art))
        });
        (buttons.collect(), more)
    }

    fn file_sections(&self, key: &str, bar: &Bar) -> title::Sections<'_> {
        let (hides, held) = (|name: &str| bar.hides(name), self.alt_held());
        let entries = self.place_entries(key);
        title::sections(entries, STATE, 9, &self.product_icons, held, hides)
    }

    pub(in crate::workbench) fn press_place(
        &mut self,
        press: &Press,
        at: Option<&Beside>,
        held: gpui::Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let build = |key: &str, entries: &mut dyn Iterator<Item = &MenuEntry>| {
            Contributions::build_menu(entries, STATE, &|item, id| {
                let command = PlaceCommand {
                    key: key.into(),
                    command: id.into(),
                    at: at.cloned(),
                };
                (item.title.clone(), Box::new(command))
            })
        };
        let menu = match press {
            Press::Run(command) => {
                if let Some(command) = command.pick(held).cloned() {
                    let at = at.cloned();
                    self.run_place_command(&PlaceCommand { at, ..command }, w, cx);
                }
                return;
            }
            Press::Open(key, at) => {
                let Some(entry) = self.place_entries(key).get(*at) else {
                    return;
                };
                build(key, &mut entry.children.iter())
            }
            Press::More(key) if at.is_some() => {
                build(key, &mut self.beside_split(key).1.into_iter())
            }
            Press::More(key) => {
                let sections = self.file_sections(key, &self.toolbar(toolbars::FILES, cx));
                build(key, &mut sections.overflow.into_iter())
            }
        };
        menu.show(w.mouse_position(), w, cx);
    }

    pub(in crate::workbench) fn run_place_command(
        &mut self,
        action: &PlaceCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let about = action.at.as_ref().map(|at| {
            let diff = self.comparison(at.version);
            diff.and_then(|diff| diff.beside(at, cx))
        });
        if about == Some(None) {
            return;
        }
        // A menu can outlive the editor.
        let places = self.contributions.places.as_ref().and_then(Value::as_array);
        let mut places = places.into_iter().flatten();
        if let Some(place) = places.find(|place| place["key"] == action.key.as_str()) {
            self.send(json!({
                "type":"placeCommand", "command":action.command, "place":place,
                "change":about
            }));
        }
    }
}
