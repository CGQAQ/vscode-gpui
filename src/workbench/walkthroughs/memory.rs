//! What the profile keeps of walkthroughs: finished steps, hidden ones, and
//! which are new.
use super::*;
use crate::workbench::locale::say;
use anyhow::Result;
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

const FILE: &str = "walkthroughs.json";
/// How long the walkthrough of an extension counts as new.
const NEW: u64 = 7 * 24 * 60 * 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Memory {
    done: BTreeSet<String>,
    hidden: BTreeSet<String>,
    seen: BTreeMap<String, Seen>,
    /// The folder that somebody opened from a walkthrough, and which one it was.
    resume: Option<(PathBuf, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    first: u64,
    opened: bool,
    steps: Vec<String>,
}

/// What a walkthrough in the list says beside its name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum News {
    New,
    Updated,
}

impl News {
    pub fn label(self) -> &'static str {
        match self {
            Self::New => say("New"),
            Self::Updated => say("Updated"),
        }
    }
}

pub(super) fn now() -> u64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |time| time.as_secs())
}

impl Memory {
    fn read(dir: &Path) -> Self {
        let text = fs::read_to_string(dir.join(FILE));
        text.ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        crate::small_file::write(file.as_file_mut(), self)?;
        Ok(document::replace(file, &dir.join(FILE))?)
    }

    pub fn load() -> Self {
        settings::profile().map_or_else(|_| Self::default(), |dir| Self::read(&dir))
    }

    /// Change what is kept now, because other windows change it too.
    pub fn change(&mut self, change: impl FnOnce(&mut Self)) -> Result<()> {
        let dir = settings::profile()?;
        let old = Self::read(&dir);
        *self = old.clone();
        change(self);
        if *self == old {
            return Ok(());
        }
        self.write(&dir)
    }

    pub fn is_done(&self, step: &str) -> bool {
        self.done.contains(step)
    }

    pub fn set_done(&mut self, step: &str, done: bool) {
        if done {
            self.done.insert(step.to_owned());
        } else {
            self.done.remove(step);
        }
    }

    pub fn is_hidden(&self, guide: &str) -> bool {
        self.hidden.contains(guide)
    }

    pub fn hide(&mut self, guide: &str) {
        self.hidden.insert(guide.to_owned());
    }

    /// The walkthrough is there, with these steps.
    pub fn note(&mut self, guide: &str, steps: Vec<String>, first: u64) {
        let opened = false;
        (self.seen.entry(guide.to_owned())).or_insert(Seen {
            first,
            opened,
            steps,
        });
    }

    pub fn opened(&mut self, guide: &str, steps: Vec<String>, time: u64) {
        let seen = self.seen.entry(guide.to_owned()).or_default();
        let first = if seen.first == 0 { time } else { seen.first };
        *seen = Seen {
            first,
            opened: true,
            steps,
        };
    }

    pub fn has_opened(&self, guide: &str) -> bool {
        self.seen.get(guide).is_some_and(|seen| seen.opened)
    }

    pub fn news(&self, guide: &Guide, time: u64) -> Option<News> {
        let seen = self.seen.get(&guide.id)?;
        if !seen.opened && time.saturating_sub(seen.first) < NEW {
            return Some(News::New);
        }
        (seen.steps != guide.outline()).then_some(News::Updated)
    }

    /// One for a walkthrough that just came, and nothing after some days.
    pub fn recency(&self, guide: &str, time: u64) -> f32 {
        let Some(seen) = self.seen.get(guide) else {
            return 0.;
        };
        NEW.saturating_sub(time.saturating_sub(seen.first)) as f32 / NEW as f32
    }

    pub fn resume_in(&mut self, folder: PathBuf, guide: &str) {
        self.resume = Some((folder, guide.to_owned()));
    }

    pub fn resumes_in(&self, folder: &Path) -> bool {
        (self.resume.as_ref()).is_some_and(|(place, _)| place == folder)
    }

    pub fn take_resume(&mut self) -> Option<String> {
        self.resume.take().map(|(_, guide)| guide)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide(steps: &[&str]) -> Guide {
        let steps = steps.iter().map(|id| Step {
            id: (*id).into(),
            ..Default::default()
        });
        Guide {
            id: "a.b#c".into(),
            steps: steps.collect(),
            ..Default::default()
        }
    }

    fn note(memory: &mut Memory, guide: &Guide, time: u64) {
        memory.note(&guide.id, guide.outline(), time);
    }

    fn open(memory: &mut Memory, guide: &Guide, time: u64) {
        memory.opened(&guide.id, guide.outline(), time);
    }

    #[test]
    fn a_walkthrough_is_new_for_some_days_until_it_is_opened() {
        let mut memory = Memory::default();
        let one = guide(&["1"]);
        assert_eq!(memory.news(&one, 5), None);
        note(&mut memory, &one, 1000);
        assert_eq!(memory.news(&one, 1000), Some(News::New));
        assert_eq!(memory.recency(&one.id, 1000), 1.);
        assert_eq!(memory.recency(&one.id, 1000 + NEW / 2), 0.5);
        assert_eq!(memory.news(&one, 1000 + NEW), None);
        assert_eq!(memory.recency(&one.id, 1000 + 2 * NEW), 0.);
        note(&mut memory, &one, 9000);
        assert_eq!(memory.recency(&one.id, 1000), 1., "the first time counts");
        assert!(!memory.has_opened(&one.id));
        open(&mut memory, &one, 2000);
        assert!(memory.has_opened(&one.id));
        assert_eq!(memory.news(&one, 2000), None);
        let more = guide(&["1", "2"]);
        assert_eq!(memory.news(&more, 2000), Some(News::Updated));
        open(&mut memory, &more, 2000);
        assert_eq!(memory.news(&more, 2000), None);
    }

    #[test]
    fn the_file_keeps_everything() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Memory::read(dir.path()), Memory::default());
        let mut memory = Memory::default();
        memory.set_done("x", true);
        memory.set_done("y", true);
        memory.set_done("y", false);
        memory.hide("Setup");
        note(&mut memory, &guide(&["1"]), 7);
        memory.resume_in("a/b".into(), "Setup");
        memory.write(dir.path()).unwrap();
        let mut read = Memory::read(dir.path());
        assert_eq!(read, memory);
        assert!(read.is_done("x") && !read.is_done("y") && read.is_hidden("Setup"));
        assert!(read.resumes_in(Path::new("a/b")) && !read.resumes_in(Path::new("a")));
        assert_eq!(read.take_resume().unwrap(), "Setup");
        assert!(!read.resumes_in(Path::new("a/b")));
        fs::write(dir.path().join(FILE), "{").unwrap();
        assert_eq!(Memory::read(dir.path()), Memory::default());
    }
}
