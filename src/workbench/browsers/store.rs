//! The pages that were open, the favorites and what the user decided about
//! sites. All of it stays in the data folder of the profile, where the
//! windows share it.
use crate::webview::{Certificate, Right};
use anyhow::{Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const FILE: &str = "browser.json";
const MAX_BYTES: u64 = 32 * 1024 * 1024;
/// A larger icon is only for its tab.
const MOST_ICON_BYTES: usize = 16 * 1024;
const MOST_FAVORITES: usize = 1_000;
/// How long a change waits for others before all of them are written.
pub(super) const WAIT: Duration = Duration::from_secs(2);
/// The history that all folders share.
pub(super) const GLOBAL: &str = "global";
/// Names of storages that start like this are never written.
pub(super) const PRIVATE: &str = "private:";

/// A visit to a page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Visit {
    pub id: u64,
    pub url: String,
    pub title: String,
    /// Milliseconds since 1970.
    pub time: i64,
    /// Names a picture in `Stored::icons`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The user typed or chose the address. Nothing else led there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,
}

/// A certificate that is wrong, but that the user accepts for a while.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Accepted {
    pub certificate: Certificate,
    /// Seconds since 1970.
    pub until: i64,
}

type Rights = BTreeMap<String, BTreeMap<Right, bool>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Stored {
    /// Oldest first, for each kind of storage.
    history: BTreeMap<String, Vec<Visit>>,
    /// PNG files in Base64 by their hash.
    icons: BTreeMap<String, String>,
    /// Addresses by workspace, in the order they were added.
    favorites: BTreeMap<String, Vec<String>>,
    /// Sites that have a size of their own, in percent.
    zoom: BTreeMap<String, u32>,
    /// What sites may use, for each kind of storage.
    rights: BTreeMap<String, Rights>,
    certificates: BTreeMap<String, Vec<Accepted>>,
}

#[derive(Clone, Debug)]
pub(super) enum Edit {
    /// A new visit, or more about a known one.
    Visit {
        scope: String,
        visit: Visit,
        most: usize,
    },
    Icon(String, String),
    Forget {
        scope: String,
        ids: BTreeSet<u64>,
    },
    Clear {
        scope: String,
    },
    Favorite {
        place: String,
        url: String,
        on: bool,
    },
    Zoom {
        scope: String,
        site: String,
        percent: Option<u32>,
    },
    Right {
        scope: String,
        origin: String,
        right: Right,
        decision: Option<bool>,
    },
    Certificate {
        scope: String,
        certificate: Certificate,
        /// Until when it is accepted.
        until: Option<i64>,
    },
    /// Forget everything about a storage.
    Wipe {
        scope: String,
    },
}

impl Edit {
    fn is_private(&self) -> bool {
        match self {
            Self::Icon(..) | Self::Favorite { .. } => false,
            Self::Visit { scope, .. }
            | Self::Forget { scope, .. }
            | Self::Clear { scope }
            | Self::Zoom { scope, .. }
            | Self::Right { scope, .. }
            | Self::Certificate { scope, .. }
            | Self::Wipe { scope } => scope.starts_with(PRIVATE),
        }
    }
}

impl Stored {
    fn apply(&mut self, edit: &Edit) {
        match edit {
            Edit::Visit { scope, visit, most } => {
                let visits = self.history.entry(scope.clone()).or_default();
                match visits.iter_mut().find(|old| old.id == visit.id) {
                    Some(old) => old.clone_from(visit),
                    None => visits.push(visit.clone()),
                }
                visits.drain(..visits.len().saturating_sub(*most));
            }
            Edit::Icon(name, data) => {
                self.icons.insert(name.clone(), data.clone());
            }
            Edit::Forget { scope, ids } => {
                if let Some(visits) = self.history.get_mut(scope) {
                    visits.retain(|visit| !ids.contains(&visit.id));
                }
            }
            Edit::Clear { scope } => {
                self.history.remove(scope);
            }
            Edit::Favorite { place, url, on } => {
                let urls = self.favorites.entry(place.clone()).or_default();
                urls.retain(|old| old != url);
                if *on && urls.len() < MOST_FAVORITES {
                    urls.push(url.clone());
                }
            }
            Edit::Zoom { site, percent, .. } => {
                match percent {
                    Some(percent) => self.zoom.insert(site.clone(), *percent),
                    None => self.zoom.remove(site),
                };
            }
            Edit::Right {
                scope,
                origin,
                right,
                decision,
            } => {
                let sites = self.rights.entry(scope.clone()).or_default();
                let rights = sites.entry(origin.clone()).or_default();
                match decision {
                    Some(yes) => rights.insert(*right, *yes),
                    None => rights.remove(right),
                };
            }
            Edit::Certificate {
                scope,
                certificate,
                until,
            } => {
                let accepted = self.certificates.entry(scope.clone()).or_default();
                accepted.retain(|old| old.certificate.host != certificate.host);
                accepted.extend(until.map(|until| Accepted {
                    certificate: certificate.clone(),
                    until,
                }));
            }
            Edit::Wipe { scope } => {
                self.history.remove(scope);
                self.rights.remove(scope);
                self.certificates.remove(scope);
            }
        }
    }

    /// Leave out what nothing refers to.
    fn tidy(&mut self) {
        self.history.retain(|_, visits| !visits.is_empty());
        self.favorites.retain(|_, urls| !urls.is_empty());
        for sites in self.rights.values_mut() {
            sites.retain(|_, rights| !rights.is_empty());
        }
        self.rights.retain(|_, sites| !sites.is_empty());
        let now = crate::webview::now();
        for accepted in self.certificates.values_mut() {
            accepted.retain(|accepted| accepted.until >= now);
        }
        self.certificates.retain(|_, all| !all.is_empty());
        let used: BTreeSet<_> = (self.history.values().flatten())
            .filter_map(|visit| visit.icon.as_ref())
            .collect();
        self.icons.retain(|name, _| used.contains(name));
    }

    fn read(dir: &Path) -> Result<Self> {
        match File::open(dir.join(FILE)) {
            Ok(file) => {
                let size = file.metadata()?.len();
                ensure!(size <= MAX_BYTES, "The history of the browser is too large");
                Ok(crate::small_file::read(file)?)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }
}

/// Add changes to what other windows wrote in the meantime.
pub(super) fn write(dir: &Path, edits: &[Edit]) -> Result<Stored> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("browser.lock"),
        "The history of the browser is busy",
    )?;
    // A broken file starts anew.
    let mut state = Stored::read(dir).unwrap_or_default();
    for edit in edits {
        state.apply(edit);
    }
    state.tidy();
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &state)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(state)
}

/// What a window knows, with changes that are not written yet.
#[derive(Default)]
pub(super) struct Store {
    state: Stored,
    /// The storages that go away with their tabs.
    private: Stored,
    edits: Vec<Edit>,
    /// So many of them are being written now.
    leaving: usize,
    /// The size and age of the file that was read.
    seen: Option<(u64, SystemTime)>,
    last: u64,
}

fn stamp(dir: &Path) -> Option<(u64, SystemTime)> {
    let data = fs::metadata(dir.join(FILE)).ok()?;
    Some((data.len(), data.modified().ok()?))
}

impl Store {
    /// Read what other windows changed.
    pub fn refresh(&mut self, dir: &Path) {
        let now = stamp(dir);
        if now.is_some() && now != self.seen {
            self.seen = now;
            self.settle(Stored::read(dir).unwrap_or_default());
        }
    }

    fn settle(&mut self, mut state: Stored) {
        for edit in &self.edits {
            state.apply(edit);
        }
        self.state = state;
    }

    pub fn change(&mut self, edit: Edit) {
        if edit.is_private() {
            return self.private.apply(&edit);
        }
        if let Edit::Zoom { site, .. } = &edit {
            // A change elsewhere counts for these too.
            self.private.zoom.remove(site);
        }
        self.state.apply(&edit);
        if let (Edit::Visit { visit: new, .. }, Some(Edit::Visit { visit: old, .. })) =
            (&edit, self.edits.last())
            && new.id == old.id
            && self.edits.len() > self.leaving
        {
            self.edits.pop();
        }
        self.edits.push(edit);
    }

    /// The changes to write now.
    pub fn waiting(&mut self) -> Vec<Edit> {
        self.leaving = self.edits.len();
        self.edits.clone()
    }

    /// The first `count` changes are in the file.
    pub fn written(&mut self, count: usize, state: Stored, dir: &Path) {
        self.edits.drain(..count.min(self.edits.len()));
        self.leaving = 0;
        self.seen = stamp(dir);
        self.settle(state);
    }

    /// A number that no other visit has, not even one of another window.
    pub fn number(&mut self) -> u64 {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = since.map_or(0, |since| since.as_micros() as u64);
        self.last = now.max(self.last + 1);
        self.last
    }

    /// Forget the storages whose tabs are closed.
    pub fn keep_private(&mut self, open: &BTreeSet<String>) {
        self.private.history.retain(|scope, _| open.contains(scope));
        self.private.rights.retain(|scope, _| open.contains(scope));
        let certificates = &mut self.private.certificates;
        certificates.retain(|scope, _| open.contains(scope));
        self.private.tidy();
    }

    fn part(&self, scope: &str) -> &Stored {
        match scope.starts_with(PRIVATE) {
            true => &self.private,
            false => &self.state,
        }
    }

    /// The size of a site in percent. Private tabs start with what others use.
    pub fn zoom(&self, scope: &str, site: &str) -> Option<u32> {
        let own = self.part(scope).zoom.get(site);
        own.or_else(|| self.state.zoom.get(site)).copied()
    }

    pub fn right(&self, scope: &str, origin: &str, right: Right) -> Option<bool> {
        let sites = self.part(scope).rights.get(scope)?;
        sites.get(origin)?.get(&right).copied()
    }

    /// All that sites may or may not use.
    pub fn rights(&self, scope: &str) -> Vec<((String, Right), bool)> {
        let sites = self.part(scope).rights.get(scope).into_iter().flatten();
        let all = sites.flat_map(|(site, rights)| {
            (rights.iter()).map(|(right, yes)| ((site.clone(), *right), *yes))
        });
        all.collect()
    }

    pub fn accepted(&self, scope: &str) -> &[Accepted] {
        let accepted = self.part(scope).certificates.get(scope);
        accepted.map_or(&[], |accepted| accepted)
    }

    /// Keep a picture and return its name.
    pub fn keep_icon(&mut self, scope: &str, png: &[u8]) -> Option<String> {
        if png.len() > MOST_ICON_BYTES {
            return None;
        }
        let digest = Sha256::digest(png);
        let name: String = digest[..12].iter().map(|b| format!("{b:02x}")).collect();
        if !self.part(scope).icons.contains_key(&name) {
            let edit = Edit::Icon(name.clone(), STANDARD.encode(png));
            match scope.starts_with(PRIVATE) {
                true => self.private.apply(&edit),
                false => self.change(edit),
            }
        }
        Some(name)
    }

    pub fn icon(&self, visit: &Visit) -> Option<Vec<u8>> {
        let name = visit.icon.as_ref()?;
        let data = (self.state.icons.get(name)).or_else(|| self.private.icons.get(name))?;
        STANDARD.decode(data).ok()
    }

    /// Oldest first.
    pub fn visits(&self, scope: &str) -> &[Visit] {
        let visits = self.part(scope).history.get(scope);
        visits.map_or(&[], |visits| visits)
    }

    pub fn favorites(&self, place: &str) -> &[String] {
        self.state.favorites.get(place).map_or(&[], |urls| urls)
    }

    pub fn is_favorite(&self, place: &str, url: &str) -> bool {
        self.favorites(place).iter().any(|old| old == url)
    }
}

/// Pages that differ only in their query are one suggestion.
fn page(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(url) => {
            let host = url.host_str().unwrap_or_default();
            let port = url.port().map(|port| format!(":{port}"));
            format!("{host}{}{}", port.unwrap_or_default(), url.path())
        }
        Err(_) => url.to_owned(),
    }
}

const MOST_RECENT: usize = 3;
const MOST_FOUND: usize = 6;

/// The visits to suggest, newest first. Without any text these are the last
/// ones that the user asked for.
/// Newest first. Each window adds its visits when it writes them.
pub(super) fn newest(visits: &[Visit]) -> Vec<&Visit> {
    let mut visits: Vec<_> = visits.iter().collect();
    visits.sort_by_key(|visit| std::cmp::Reverse((visit.time, visit.id)));
    visits
}

pub(super) fn suggested<'a>(visits: &'a [Visit], text: &str, current: &str) -> Vec<&'a Visit> {
    let text = text.trim().to_lowercase();
    let most = if text.is_empty() {
        MOST_RECENT
    } else {
        MOST_FOUND
    };
    let fits = |visit: &Visit| match text.is_empty() {
        true => visit.explicit,
        false => {
            visit.url.to_lowercase().contains(&text) || visit.title.to_lowercase().contains(&text)
        }
    };
    let mut seen = BTreeSet::from([page(current)]);
    let visits = newest(visits).into_iter();
    visits
        .filter(|visit| fits(visit))
        .filter(|visit| seen.insert(page(&visit.url)))
        .take(most)
        .collect()
}

pub(super) fn dir() -> Option<PathBuf> {
    crate::workbench::settings::profile().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(id: u64, url: &str, title: &str) -> Visit {
        Visit {
            id,
            url: url.into(),
            title: title.into(),
            time: id as i64,
            ..Default::default()
        }
    }

    fn add(visit: Visit, most: usize) -> Edit {
        let scope = GLOBAL.to_owned();
        Edit::Visit { scope, visit, most }
    }

    fn ids(visits: &[Visit]) -> Vec<u64> {
        visits.iter().map(|visit| visit.id).collect()
    }

    #[test]
    fn a_title_that_comes_during_a_write_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::default();
        store.change(add(visit(1, "http://a/", ""), 3));
        let edits = store.waiting();
        store.change(add(visit(1, "http://a/", "A"), 3));
        let state = write(dir.path(), &edits).unwrap();
        store.written(edits.len(), state, dir.path());
        assert_eq!(store.visits(GLOBAL)[0].title, "A");
        let state = write(dir.path(), &store.waiting()).unwrap();
        assert_eq!(state.history[GLOBAL][0].title, "A");
    }

    #[test]
    fn the_newest_visit_comes_first() {
        let at = |id, time| Visit {
            time,
            ..visit(id, "http://a/", "")
        };
        let visits = [at(3, 2), at(4, 2), at(2, 1), at(1, 3)];
        let order: Vec<_> = newest(&visits).iter().map(|visit| visit.id).collect();
        assert_eq!(order, [1, 4, 3, 2]);
    }

    #[test]
    fn windows_add_to_one_history() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let (mut one, mut two) = (Store::default(), Store::default());
        one.change(add(visit(1, "http://a/", ""), 3));
        one.change(add(visit(1, "http://a/", "A"), 3));
        assert_eq!(one.waiting().len(), 1);
        let edits = one.waiting();
        one.change(add(visit(2, "http://b/", "B"), 3));
        one.written(edits.len(), write(dir, &edits).unwrap(), dir);
        assert_eq!(ids(one.visits(GLOBAL)), [1, 2]);

        two.refresh(dir);
        assert_eq!(two.visits(GLOBAL)[0].title, "A");
        two.change(add(visit(3, "http://c/", "C"), 3));
        two.change(add(visit(4, "http://d/", "D"), 3));
        let edits = two.waiting();
        two.written(edits.len(), write(dir, &edits).unwrap(), dir);
        assert!(two.waiting().is_empty());

        let edits = one.waiting();
        one.written(edits.len(), write(dir, &edits).unwrap(), dir);
        assert_eq!(ids(one.visits(GLOBAL)), [3, 4, 2]);
        let ids = BTreeSet::from([3]);
        let scope = GLOBAL.to_owned();
        let state = write(dir, &[Edit::Forget { scope, ids }]).unwrap();
        assert_eq!(state.history[GLOBAL].len(), 2);
        let scope = GLOBAL.to_owned();
        let state = write(dir, &[Edit::Clear { scope }]).unwrap();
        assert_eq!(state, Stored::default());
        // Nothing is kept if the setting says so.
        assert_eq!(
            write(dir, &[add(visit(5, "http://e/", ""), 0)]).unwrap(),
            state
        );
        fs::write(dir.join(FILE), "{").unwrap();
        assert!(Stored::read(dir).is_err());
        assert!(write(dir, &[add(visit(6, "http://f/", ""), 9)]).is_ok());
    }

    #[test]
    fn icons_leave_with_the_last_page_that_had_them() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut store = Store::default();
        let icon = store.keep_icon(GLOBAL, b"png");
        assert_eq!(store.keep_icon(GLOBAL, b"png"), icon);
        assert_eq!(store.keep_icon(GLOBAL, &[0; MOST_ICON_BYTES + 1]), None);
        let mut page = visit(1, "http://a/", "A");
        page.icon = icon;
        store.change(add(page.clone(), 9));
        assert_eq!(store.icon(&page).unwrap(), b"png");
        let state = write(dir, &store.waiting()).unwrap();
        assert_eq!(state.icons.len(), 1);
        let scope = GLOBAL.to_owned();
        assert!(
            write(dir, &[Edit::Clear { scope }])
                .unwrap()
                .icons
                .is_empty()
        );
    }

    #[test]
    fn favorites_belong_to_a_workspace() {
        let mut store = Store::default();
        let mut set = |place: &str, url: &str, on| {
            let (place, url) = (place.to_owned(), url.to_owned());
            store.change(Edit::Favorite { place, url, on });
        };
        set("one", "http://a/", true);
        set("one", "http://b/", true);
        set("one", "http://a/", true);
        set("two", "http://c/", true);
        set("two", "http://c/", false);
        assert_eq!(store.favorites("one"), ["http://b/", "http://a/"]);
        assert!(store.is_favorite("one", "http://a/"));
        assert!(store.favorites("two").is_empty() && store.favorites("other").is_empty());
    }

    #[test]
    fn suggestions_are_new_different_pages() {
        let mut visits = vec![
            visit(1, "http://a.test/one?x=1", "First"),
            visit(2, "http://a.test/one?x=2", "First again"),
            visit(3, "http://b.test/", "Second"),
            visit(4, "http://a.test:80/two", "Third"),
        ];
        visits[1].explicit = true;
        let found = |text, current| {
            let found = suggested(&visits, text, current);
            found.iter().map(|visit| visit.id).collect::<Vec<_>>()
        };
        assert_eq!(found("", ""), [2]);
        assert_eq!(found("", "http://a.test/one"), [0; 0]);
        assert_eq!(found("A.TEST", ""), [4, 2]);
        assert_eq!(found("second", ""), [3]);
        assert_eq!(found("first", "http://a.test/one?x=9"), [0; 0]);
        let many: Vec<_> = (0..20)
            .map(|id| visit(id, &format!("http://a/{id}"), ""))
            .collect();
        assert_eq!(suggested(&many, "a", "").len(), 6);
    }

    #[test]
    fn numbers_never_repeat() {
        let mut store = Store::default();
        let first = store.number();
        assert!(store.number() > first && first > 1_000_000);
    }

    #[test]
    fn decisions_about_sites_belong_to_their_storage() {
        let dir = tempfile::tempdir().unwrap();
        let (mut one, mut two) = (Store::default(), Store::default());
        let right = |scope: &str, decision| Edit::Right {
            scope: scope.into(),
            origin: "https://a".into(),
            right: Right::Camera,
            decision,
        };
        let certificate = Certificate {
            host: "a".into(),
            ..Default::default()
        };
        let accept = |scope: &str, until| Edit::Certificate {
            scope: scope.into(),
            certificate: certificate.clone(),
            until,
        };
        one.change(right(GLOBAL, Some(true)));
        one.change(right("workspace:a", Some(false)));
        one.change(right("private:1", Some(true)));
        one.change(accept(GLOBAL, Some(i64::MAX)));
        one.change(accept("workspace:a", Some(1)));
        assert_eq!(
            one.right("private:1", "https://a", Right::Camera),
            Some(true)
        );
        assert_eq!(one.right("private:2", "https://a", Right::Camera), None);
        two.settle(write(dir.path(), &one.waiting()).unwrap());
        let camera = |scope| two.right(scope, "https://a", Right::Camera);
        assert_eq!(camera(GLOBAL), Some(true));
        assert_eq!(camera("workspace:a"), Some(false));
        assert_eq!(camera("private:1"), None);
        assert_eq!(two.accepted(GLOBAL).len(), 1);
        assert!(
            two.accepted("workspace:a").is_empty(),
            "that was too long ago"
        );

        let scope = GLOBAL.to_owned();
        two.change(Edit::Wipe { scope });
        two.change(right("workspace:a", None));
        let text = serde_json::to_string(&write(dir.path(), &two.waiting()).unwrap()).unwrap();
        assert!(!text.contains("https://a"), "{text}");
        one.keep_private(&BTreeSet::new());
        assert_eq!(one.right("private:1", "https://a", Right::Camera), None);
    }

    #[test]
    fn private_tabs_do_not_change_the_size_for_others() {
        let mut store = Store::default();
        let size = |scope: &str, percent| Edit::Zoom {
            scope: scope.into(),
            site: "a".into(),
            percent,
        };
        store.change(size(GLOBAL, Some(150)));
        assert_eq!(store.zoom("private:1", "a"), Some(150));
        store.change(size("private:1", Some(80)));
        assert_eq!(store.zoom("private:1", "a"), Some(80));
        assert_eq!(store.zoom("workspace:a", "a"), Some(150));
        store.change(size(GLOBAL, None));
        assert_eq!(store.zoom("private:1", "a"), None);
        assert_eq!(store.waiting().len(), 2);
    }
}
