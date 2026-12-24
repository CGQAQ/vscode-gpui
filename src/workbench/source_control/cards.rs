//! Cards for commits: what the pointer brings up on a row of the graph or of
//! the Timeline. Extensions can add pictures of the authors, links in the
//! message, and commands.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use gpui::RenderImage;
use graph::lanes::{Color, Node};
use image::{Frame, ImageReader, imageops::FilterType};
use repository::graph::{Commit, Ref};
use serde::Deserialize;
use std::{io::Cursor, sync::Arc};

mod text;

pub(in crate::workbench) use repository::facts::Facts;

/// Pictures are 20 px wide. This is enough for screens with a high density.
const FACE: u32 = 60;
/// How much to remember.
const MOST: usize = 4000;

/// A commit in one of the repositories.
type Place = (PathBuf, String);

/// What a card is about, and what its row knows already.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Subject {
    pub root: PathBuf,
    pub id: String,
    pub facts: Facts,
    pub names: Vec<(Ref, Option<Color>)>,
}

/// A command of an extension for a commit.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(in crate::workbench) struct Link {
    pub text: String,
    pub icon: Option<char>,
    pub tooltip: Option<String>,
    command: String,
    arguments: Vec<Value>,
}

/// What extensions say about one commit.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(in crate::workbench) struct Extra {
    /// The message with links.
    pub message: Option<String>,
    pub commands: Vec<Link>,
}

/// Something to ask extensions about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Topic {
    Extra(Place),
    Avatar(Place),
    /// By its address.
    Picture(String),
}

/// Closes when an answer is there.
pub(in crate::workbench) type Wait = async_channel::Receiver<()>;

/// What is known about commits, so that a second look needs no questions.
#[derive(Default)]
pub(in crate::workbench) struct Cards {
    facts: BTreeMap<String, Facts>,
    extras: BTreeMap<Place, Extra>,
    /// The address of a picture, or nothing if nobody knows one.
    avatars: BTreeMap<Place, Option<String>>,
    pictures: BTreeMap<String, Option<Arc<RenderImage>>>,
    /// Cards that need the same answer wait together.
    asked: BTreeMap<Topic, Wait>,
    pub pointing: crate::workbench::view::Pointing,
    #[cfg(feature = "smoke")]
    pub shown: Option<gpui::WeakEntity<crate::workbench::view::CommitCard>>,
}

impl Cards {
    pub fn facts(&self, id: &str) -> Option<&Facts> {
        self.facts.get(id)
    }

    pub fn keep_facts(&mut self, id: &str, facts: Facts) {
        if self.facts.len() >= MOST {
            self.facts.clear();
        }
        self.facts.insert(id.to_owned(), facts);
    }

    /// Other extensions can know something else.
    pub(super) fn forget_extensions(&mut self) {
        self.extras.clear();
        self.avatars.clear();
        self.pictures.clear();
        self.asked.clear();
    }

    /// The graph is new. What nobody knew before can be there now.
    pub(super) fn ask_again(&mut self) {
        self.extras.clear();
        self.avatars.retain(|_, address| address.is_some());
        self.pictures.retain(|_, picture| picture.is_some());
    }

    /// The questions that an answer is for, unless the extensions have changed.
    fn answered(&mut self, topics: &[Topic]) -> bool {
        let known = topics.iter().filter_map(|topic| self.asked.remove(topic));
        known.count() == topics.len()
    }

    fn keep_avatars(&mut self, asked: Vec<Topic>, mut found: BTreeMap<String, String>) {
        if self.avatars.len() >= MOST {
            self.avatars.clear();
            self.pictures.clear();
        }
        for topic in asked {
            if let Topic::Avatar(place) = topic {
                let address = found.remove(&place.1);
                self.avatars.insert(place, address);
            }
        }
    }
}

/// A picture of an author in the size of the card.
fn face(data: &str) -> Option<Arc<RenderImage>> {
    let data = BASE64.decode(data).ok()?;
    let mut reader = ImageReader::new(Cursor::new(data));
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(4096), Some(4096));
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.with_guessed_format().ok()?.decode().ok()?;
    let picture = picture.resize_to_fill(FACE, FACE, FilterType::Triangle);
    let mut pixels = picture.into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

impl Subject {
    pub fn of_commit(root: &Path, commit: &Commit, names: Vec<(Ref, Option<Color>)>) -> Self {
        Self {
            root: root.to_owned(),
            id: commit.id.to_string(),
            facts: Facts {
                author: commit.author.clone(),
                email: commit.email.clone(),
                time: commit.time / 1000,
                message: commit.message.clone(),
                counts: None,
            },
            names,
        }
    }

    /// The message as Markdown.
    pub fn text(facts: &Facts, extra: Option<&Extra>) -> String {
        let linked = extra.and_then(|extra| extra.message.as_deref());
        text::markdown(linked.unwrap_or(&facts.message))
    }
}

/// The other people who made a commit.
pub(in crate::workbench) fn others(facts: &Facts) -> Vec<(String, String)> {
    text::others(&facts.message)
}

impl Workbench {
    /// The commit in the graph that a card is about.
    pub(in crate::workbench) fn graph_subject(&self, id: &str) -> Option<Subject> {
        let root = self.graph.root.as_ref()?;
        let mut nodes = self.graph.nodes.iter();
        let node = nodes.find(|node| node.real() && *node.commit.id == *id)?;
        Some(Subject::of_commit(root, &node.commit, node.names.clone()))
    }

    /// The commit in the Timeline that a card is about.
    pub(in crate::workbench) fn timeline_subject(&self, row: usize) -> Option<Subject> {
        let timeline::Row::Commit(commit) = self.timeline.rows.get(row)? else {
            return None;
        };
        let root = self.repository_of(self.timeline.path()?)?;
        Some(Subject {
            root: root.to_owned(),
            id: commit.hash.clone(),
            facts: Facts {
                author: commit.author.clone(),
                time: commit.timestamp / 1000,
                message: commit.message.clone(),
                ..Default::default()
            },
            names: vec![],
        })
    }

    /// What is known already about a commit that extensions can say more
    /// about.
    pub(in crate::workbench) fn known_extra(
        &self,
        root: &Path,
        id: &str,
    ) -> (Option<Extra>, Option<Arc<RenderImage>>) {
        let cards = &self.git_api.cards;
        let place = (root.to_owned(), id.to_owned());
        let address = cards.avatars.get(&place).and_then(Option::as_ref);
        let picture = address.and_then(|address| cards.pictures.get(address));
        (
            cards.extras.get(&place).cloned(),
            picture.cloned().flatten(),
        )
    }

    /// Commits whose authors nobody has asked about. All of the graph go into
    /// one question, which is less work for a server than one for each.
    fn without_avatar(&self, root: &Path, id: &str, facts: &Facts) -> Vec<Value> {
        let cards = &self.git_api.cards;
        let is_new = |id: &str| {
            let place = (root.to_owned(), id.to_owned());
            !cards.avatars.contains_key(&place) && !cards.asked.contains_key(&Topic::Avatar(place))
        };
        let row = |id: &str, name: &str, email: &str| json!({"hash": id, "authorName": name, "authorEmail": email});
        let mut all = vec![];
        if is_new(id) {
            all.push(row(id, &facts.author, &facts.email));
        }
        if self.graph.root.as_deref() == Some(root) && !all.is_empty() {
            let others = self.graph.nodes.iter().filter(|node: &&Node| node.real());
            let others = others.map(|node| &node.commit);
            let others = others.filter(|commit| *commit.id != *id && is_new(&commit.id));
            all.extend(others.map(|commit| row(&commit.id, &commit.author, &commit.email)));
        }
        all
    }

    /// Ask the extensions, and keep what they say, also if the pointer has left
    /// by then.
    fn ask_for<T: Send + 'static>(
        &mut self,
        topics: Vec<Topic>,
        (what, question): (&'static str, Value),
        read: impl FnOnce(Value) -> T + Send + 'static,
        keep: impl FnOnce(&mut Cards, Vec<Topic>, T) + 'static,
        cx: &mut Context<Self>,
    ) -> Wait {
        let (done, wait) = async_channel::bounded(1);
        let asked = &mut self.git_api.cards.asked;
        asked.extend(topics.iter().map(|topic| (topic.clone(), wait.clone())));
        let answer = self.ask_extensions(what, question);
        cx.spawn(async move |this, cx| {
            let answer = answer.recv().await.unwrap_or_default();
            let answer = cx.background_spawn(async move { read(answer) }).await;
            let _ = this.update(cx, |app, _| {
                let cards = &mut app.git_api.cards;
                if cards.answered(&topics) {
                    keep(cards, topics, answer);
                }
            });
            drop(done);
        })
        .detach();
        wait
    }

    /// Ask for links and commands. Nothing means that there is nothing to wait
    /// for.
    pub(in crate::workbench) fn ask_about(
        &mut self,
        root: &Path,
        id: &str,
        facts: &Facts,
        cx: &mut Context<Self>,
    ) -> Option<Wait> {
        let place = (root.to_owned(), id.to_owned());
        let cards = &self.git_api.cards;
        if !self.git_api.offer.details || cards.extras.contains_key(&place) {
            return None;
        }
        let topic = Topic::Extra(place.clone());
        if let Some(wait) = cards.asked.get(&topic) {
            return Some(wait.clone());
        }
        let question = json!({"root": root, "hash": id, "message": facts.message});
        let read = |answer| serde_json::from_value::<Extra>(answer).unwrap_or_default();
        let keep = |cards: &mut Cards, _, extra| {
            cards.extras.insert(place, extra);
        };
        Some(self.ask_for(vec![topic], ("commitDetails", question), read, keep, cx))
    }

    /// Ask for the address of a picture of the author.
    pub(in crate::workbench) fn ask_for_avatar(
        &mut self,
        root: &Path,
        id: &str,
        facts: &Facts,
        cx: &mut Context<Self>,
    ) -> Option<Wait> {
        if !self.git_api.offer.details {
            return None;
        }
        let commits = self.without_avatar(root, id, facts);
        if commits.is_empty() {
            let topic = Topic::Avatar((root.to_owned(), id.to_owned()));
            return self.git_api.cards.asked.get(&topic).cloned();
        }
        let ids = commits.iter().filter_map(|row| row["hash"].as_str());
        let topics = ids.map(|id| Topic::Avatar((root.to_owned(), id.to_owned())));
        let topics = topics.collect();
        let question = json!({"root": root, "commits": commits});
        let read = |answer| serde_json::from_value(answer).unwrap_or_default();
        Some(self.ask_for(topics, ("avatars", question), read, Cards::keep_avatars, cx))
    }

    /// Get the picture, if an extension has given an address.
    pub(in crate::workbench) fn ask_for_picture(
        &mut self,
        root: &Path,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Option<Wait> {
        let cards = &self.git_api.cards;
        let address = cards.avatars.get(&(root.to_owned(), id.to_owned()))?;
        let address = address.clone()?;
        if cards.pictures.contains_key(&address) {
            return None;
        }
        let topic = Topic::Picture(address.clone());
        if let Some(wait) = cards.asked.get(&topic) {
            return Some(wait.clone());
        }
        let question = json!({"address": address});
        let read = |answer: Value| face(answer.as_str()?);
        let keep = |cards: &mut Cards, _, picture| {
            cards.pictures.insert(address, picture);
        };
        Some(self.ask_for(vec![topic], ("picture", question), read, keep, cx))
    }

    pub(in crate::workbench) fn run_card_command(&self, link: &Link) {
        self.send(json!({"type": "command", "id": link.command, "args": link.arguments}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_gets_the_size_of_the_card() {
        let mut data = Cursor::new(vec![]);
        let picture = image::RgbaImage::from_pixel(90, 30, image::Rgba([10, 20, 30, 255]));
        (picture.write_to(&mut data, image::ImageFormat::Png)).unwrap();
        let picture = face(&BASE64.encode(data.into_inner())).unwrap();
        assert_eq!(picture.size(0).width.0 as u32, FACE);
        assert_eq!(picture.size(0).height.0 as u32, FACE);
        assert_eq!(picture.as_bytes(0).unwrap()[..4], [30, 20, 10, 255]);
        assert!(face("no picture").is_none());
        assert!(face(&BASE64.encode("no picture")).is_none());
    }

    #[test]
    fn what_nobody_knew_is_asked_again() {
        let place = |id: &str| (PathBuf::from("/work"), id.to_owned());
        let mut cards = Cards::default();
        let answer = json!({
            "message": "Fix [#1](x)",
            "commands": [{"command": "open", "text": "Open", "icon": "\u{ea84}", "arguments": ["a"]}],
        });
        let extra: Extra = serde_json::from_value(answer).unwrap();
        assert_eq!(extra.commands[0].icon, Some('\u{ea84}'));
        let facts = Facts {
            message: "Fix #1".into(),
            ..Default::default()
        };
        assert_eq!(Subject::text(&facts, None), "Fix #1");
        assert_eq!(Subject::text(&facts, Some(&extra)), "Fix [#1](x)");
        cards.extras.insert(place("a"), extra);
        let topics = ["a", "b"].map(|id| Topic::Avatar(place(id))).to_vec();
        let ask = |cards: &mut Cards| {
            let wait = async_channel::bounded(1).1;
            let all = topics.iter().map(|topic| (topic.clone(), wait.clone()));
            cards.asked.extend(all);
        };
        ask(&mut cards);
        assert!(cards.answered(&topics) && cards.asked.is_empty());
        let found = BTreeMap::from([("a".to_owned(), "https://example.invalid/a".to_owned())]);
        cards.keep_avatars(topics.clone(), found);
        let count = |cards: &Cards| (cards.extras.len(), cards.avatars.len());
        assert_eq!(count(&cards), (1, 2));
        cards.ask_again();
        assert_eq!(count(&cards), (0, 1));
        // An answer from before the extensions changed is about nothing.
        ask(&mut cards);
        cards.forget_extensions();
        assert_eq!(count(&cards), (0, 0));
        assert!(!cards.answered(&topics));
        let nothing: Extra = serde_json::from_value(Value::Null).unwrap_or_default();
        assert_eq!(nothing, Extra::default());
    }
}
