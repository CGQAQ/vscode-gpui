//! Extensions have an editor for each text on the screen, as in VS Code:
//! besides those of the tabs also for the output, the file in a peek, both
//! sides of comparisons, the other half of a split editor and the texts that a
//! merge starts from. The extension host hears about them here, and gets back
//! what extensions do with them.
use super::{decorations::Update, *};
use gpui::{App, EntityId};
use gpui_kit::component::input::Rope;
use halves::Other;
use serde::Serialize;
use source_control::merge::MergeEditor;
use std::{
    collections::HashMap,
    ops::Range,
    time::{Duration, Instant},
};

const PREFIX: &str = "more:";
const OUTPUT: &str = "more:output ";
/// The host has no longer texts of comparisons either.
const MOST: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Output,
    Peek,
    Side {
        version: u64,
        is_new: bool,
    },
    /// The left or right side of a merge, or its base.
    Input(EntityId),
    /// The half without the keyboard in this tab. The one with it is the
    /// editor of the tab.
    Half(u64),
}

/// What an editor has.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
enum Content {
    /// The modified side of a comparison in a tab. The host has an editor for
    /// it and needs only its cursors.
    Tab { tab_id: String, modified: String },
    Text {
        uri: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        side: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        language_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        line_numbers: Option<u8>,
    },
}

impl Content {
    fn text(uri: String, language: Option<&str>) -> Self {
        Self::Text {
            uri,
            side: None,
            language_id: language.map(str::to_owned),
            line_numbers: None,
        }
    }
}

/// An editor as the host knows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Seen {
    id: String,
    version: u64,
    #[serde(flatten)]
    content: Content,
    /// The first one has the cursor.
    selections: Vec<(Pos, Pos)>,
    ranges: Vec<Range<Pos>>,
}

/// What hovers have to know about one of these texts.
pub(super) struct Elsewhere<'a> {
    pub id: &'a str,
    pub version: u64,
    pub path: Option<PathBuf>,
    pub language: &'a str,
    pub doc: Option<&'a Document>,
}

#[derive(Clone, Debug)]
struct More {
    seen: Seen,
    place: Place,
    /// Whether the host has the text or reads the file.
    known: bool,
}

#[derive(Default)]
pub(super) struct MoreEditors {
    /// What the host knows, with the one that has the keyboard.
    told: Vec<More>,
    front: Option<String>,
    /// The version of the comparison with the cursor in a list of files.
    chosen: Option<u64>,
    texts: HashMap<String, (u64, Rope)>,
    /// The output can grow all the time. It is told again after this.
    rest: Option<Instant>,
    waits: bool,
    /// An extension has just moved these cursors.
    moved: Option<String>,
    /// Marks for texts that come to the window in a moment.
    waiting: Vec<Update>,
}

impl MoreEditors {
    fn find(&self, id: &str) -> Option<&More> {
        self.told.iter().find(|more| more.seen.id == id)
    }

    /// What the host calls a text of a merge, and its version. Nothing if the
    /// host doesn't know it yet.
    pub(super) fn input(&self, editor: EntityId) -> Option<(&Path, u64)> {
        let mut told = self.told.iter();
        let more = told.find(|more| more.place == Place::Input(editor))?;
        Some((Path::new(&more.seen.id), more.seen.version))
    }

    pub(super) fn has(&self, id: &Path) -> bool {
        id.to_str().is_some_and(|id| self.find(id).is_some())
    }

    /// Keep the output as it was told last while it changes too often. Returns
    /// how long that is.
    fn hold(&self, list: &mut [More], now: Instant) -> Option<Duration> {
        let rest = self.rest?.checked_duration_since(now)?;
        let output = list.iter_mut().find(|more| more.place == Place::Output)?;
        let last = self.find(&output.seen.id)?;
        if last.seen.version == output.seen.version {
            return None;
        }
        *output = last.clone();
        Some(rest)
    }
}

/// How long nothing is said about another text of the output.
fn rest(length: usize) -> Duration {
    Duration::from_millis(250 + length as u64 / 1024)
}

fn selections(editor: &EditorState) -> Vec<(Pos, Pos)> {
    let at = |offset| Pos::at(editor.text(), offset);
    let ends = |(range, is_reversed): (Range<usize>, bool)| {
        let (start, end) = (at(range.start), at(range.end));
        if is_reversed {
            (end, start)
        } else {
            (start, end)
        }
    };
    editor.selections().into_iter().map(ends).collect()
}

/// The parts of the text on the screen.
fn shown(editor: &EditorState) -> Vec<Range<Pos>> {
    let at = |offset| Pos::at(editor.text(), offset);
    let parts = view::viewport::visible_bytes(editor).into_iter();
    parts.map(|part| at(part.start)..at(part.end)).collect()
}

/// A text for the host. After a text that it has, only what is new.
fn news(id: &str, version: u64, text: &Rope, last: Option<&(u64, Rope)>) -> Value {
    let grown = last.filter(|(_, last)| {
        last.len() != 0
            && last.len() <= text.len()
            && text.is_char_boundary(last.len())
            && *last == text.slice(..last.len())
    });
    match grown {
        Some((after, last)) => json!({"id":id, "version":version, "after":after,
            "text":text.slice(last.len()..).to_string()}),
        None => json!({"id":id, "version":version, "text":text.to_string()}),
    }
}

/// The address of a file or of a text from an extension.
fn address(path: &Path) -> Option<String> {
    match document::scheme(path) {
        Some(_) => path.to_str().map(str::to_owned),
        None => crate::address::of(path),
    }
}

fn side_name(tab: &str, file: Option<&str>, is_new: bool) -> String {
    let side = if is_new { "new" } else { "old" };
    match file {
        Some(file) => format!("{PREFIX}{tab} {side} {file}"),
        None => format!("{PREFIX}{tab} {side}"),
    }
}

/// The texts of a merge. Its result is known when it is saved.
fn shown_inputs(merge: &MergeEditor, cx: &App) -> Vec<More> {
    let language = document::language(merge.path());
    let inputs = merge.inputs().map(|(name, uri, editor)| {
        let (id, state) = (editor.entity_id(), editor.read(cx));
        More {
            place: Place::Input(id),
            known: uri.starts_with("file:"),
            seen: Seen {
                id: format!("{PREFIX}merge {name} {}", id.as_u64()),
                // They never change.
                version: 0,
                content: Content::text(uri, Some(language)),
                selections: selections(state),
                ranges: shown(state),
            },
        }
    });
    inputs.collect()
}

impl Workbench {
    /// Tell the host about these editors when something in them has changed.
    pub(super) fn sync_more_editors(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.host.is_none() {
            self.more = Default::default();
            return;
        }
        // The window with the keyboard knows which one of them is active.
        if !self.leads(w, cx) {
            return;
        }
        self.read_marked_sides(w, cx);
        if !self.more.waiting.is_empty() {
            cx.defer_here(w, Self::draw_waiting);
        }
        let mut list = self.more_editors(cx);
        let now = Instant::now();
        if let Some(rest) = self.more.hold(&mut list, now)
            && !std::mem::replace(&mut self.more.waits, true)
        {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(rest).await;
                let _ = this.update(cx, |app, cx| {
                    app.more.waits = false;
                    cx.notify();
                });
            })
            .detach();
        }
        let front = self.front_more(&list, w, cx);
        // One of its sides can be the editor of a tab.
        let chosen = self.active_multi_diff().and_then(|page| page.list.chosen());
        let chosen = chosen.map(|diff| diff.version);
        let same = |(a, b): (&More, &More)| a.seen == b.seen && a.known == b.known;
        let told = &self.more.told;
        let marks = (&self.more.front, self.more.chosen) == (&front, chosen);
        if told.len() == list.len() && told.iter().zip(&list).all(same) && marks {
            return;
        }
        // They ask for colors as soon as the host can answer.
        let inputs = list.iter().filter(|more| {
            matches!(more.place, Place::Input(_)) && self.more.find(&more.seen.id).is_none()
        });
        let inputs = inputs.filter_map(|more| self.editor_there(more.place).cloned());
        let inputs: Vec<_> = inputs.collect();
        // An editor that comes back is another one, without the old marks.
        for old in std::mem::take(&mut self.more.told) {
            if !list.iter().any(|more| more.seen.id == old.seen.id) {
                self.decorations.leave(Path::new(&old.seen.id), cx);
            }
        }
        let mut texts = vec![];
        let mut kept = HashMap::new();
        for More { seen, place, .. } in list.iter().filter(|more| !more.known) {
            let last = self.more.texts.remove(&seen.id);
            let last = match last {
                Some(last) if last.0 == seen.version => {
                    kept.insert(seen.id.clone(), last);
                    continue;
                }
                last => last,
            };
            let text = self.text_there(*place, cx);
            let Some(text) = text.filter(|text| text.len() <= MOST) else {
                continue;
            };
            texts.push(news(&seen.id, seen.version, &text, last.as_ref()));
            if *place == Place::Output {
                self.more.rest = Some(now + rest(text.len()));
            }
            kept.insert(seen.id.clone(), (seen.version, text));
        }
        self.more.texts = kept;
        let moved = self.more.moved.take();
        let editors: Vec<_> = (list.iter())
            .map(|more| {
                let mut event = json!(more.seen);
                let by = match moved.as_ref() == Some(&more.seen.id) {
                    true => "command",
                    false => self.source_there(more.place, w),
                };
                event["source"] = json!(by);
                event
            })
            .collect();
        self.send(json!({"type":"moreEditors", "active":front, "chosen":chosen, "editors":editors, "texts":texts}));
        self.more.told = list;
        self.more.front = front;
        self.more.chosen = chosen;
        for editor in inputs {
            editor.update(cx, |state, cx| state.refresh(cx));
        }
    }

    fn more_editors(&self, cx: &App) -> Vec<More> {
        let mut list = vec![];
        list.extend(self.shown_output(cx));
        list.extend(self.shown_preview(cx));
        for group in 0..self.groups.len() {
            if self.groups.hides(group) {
                continue;
            }
            let Some(tab) = (self.groups.selected(group)).and_then(|ix| self.tabs.get(ix)) else {
                continue;
            };
            match tab {
                Tab::Doc(doc) => {
                    let merge = self.merge_for(doc);
                    list.extend(merge.into_iter().flat_map(|merge| shown_inputs(merge, cx)));
                    list.extend(self.shown_half(tab, cx));
                }
                Tab::Linked(_) => list.extend(self.shown_half(tab, cx)),
                Tab::Diff(diff, _) => list.extend(self.shown_sides(&tab.tab_id(), None, diff, cx)),
                Tab::Changes(page) => {
                    for (file, diff, _) in page.shown_texts() {
                        let tab = page.id.to_string();
                        list.extend(self.shown_sides(&tab, Some(file), diff, cx));
                    }
                }
                _ => {}
            }
        }
        list
    }

    fn shown_output(&self, cx: &App) -> Option<More> {
        let editor = self.channels.editor.as_ref();
        let editor = editor.filter(|_| self.tab_open(Bottom::Output))?.read(cx);
        // VS Code calls the log of its window that.
        let channel = self.channels.selected.as_deref().unwrap_or("rendererLog");
        let path =
            percent_encoding::utf8_percent_encode(channel, percent_encoding::NON_ALPHANUMERIC);
        Some(More {
            place: Place::Output,
            known: false,
            seen: Seen {
                id: format!("{OUTPUT}{channel}"),
                version: self.channels.version,
                content: Content::Text {
                    uri: format!("output:{path}"),
                    side: None,
                    language_id: Some(self.channels.language().unwrap_or("Log").to_owned()),
                    line_numbers: Some(0),
                },
                selections: selections(editor),
                ranges: shown(editor),
            },
        })
    }

    fn shown_preview(&self, cx: &App) -> Option<More> {
        let preview = self.peek.as_ref()?.preview.as_ref()?;
        let editor = preview.editor.read(cx);
        let open = self.text_at(&preview.path);
        Some(More {
            place: Place::Peek,
            known: open.is_some() || document::scheme(&preview.path).is_none(),
            seen: Seen {
                id: format!("{PREFIX}peek {}", preview.path.display()),
                version: open.map_or(0, |doc| doc.version),
                content: Content::text(address(&preview.path)?, Some(&preview.language)),
                selections: selections(editor),
                ranges: shown(editor),
            },
        })
    }

    fn shown_half(&self, tab: &Tab, cx: &App) -> Option<More> {
        let tab = linked::view_id(tab)?;
        let half = self.halves.iter().find(|half| half.tab == tab)?;
        let (version, content) = match &half.other {
            Other::View(view) => {
                let doc = self.text_in(view.owner.entity_id())?;
                let uri = address(doc.key()?)?;
                (doc.version, Content::text(uri, Some(doc.language())))
            }
            Other::Defaults(defaults) => {
                let uri = settings::defaults::SETTINGS.to_owned();
                (defaults.version, Content::text(uri, Some(halves::JSON)))
            }
        };
        let editor = half.other.editor().read(cx);
        Some(More {
            place: Place::Half(tab),
            known: matches!(half.other, Other::View(_)),
            seen: Seen {
                id: format!("{PREFIX}half {tab}"),
                version,
                content,
                selections: selections(editor),
                ranges: shown(editor),
            },
        })
    }

    /// The sides of a comparison. `file` is the one in a list.
    fn shown_sides(
        &self,
        tab: &str,
        file: Option<&str>,
        diff: &diff::DiffEditor,
        cx: &App,
    ) -> Vec<More> {
        let sides = diff.editors().map(|side| {
            let content = match file {
                None if side.is_new => Content::Tab {
                    tab_id: tab.to_owned(),
                    modified: diff.modified.clone(),
                },
                _ => {
                    let language = file.map(|_| self.comparison_language(side.uri).1.to_owned());
                    Content::Text {
                        uri: side.uri.to_owned(),
                        side: Some(if side.is_new { "new" } else { "old" }),
                        language_id: language,
                        line_numbers: None,
                    }
                }
            };
            let editor = side.editor.map(|editor| selections(editor.read(cx)));
            More {
                place: Place::Side {
                    version: diff.version,
                    is_new: side.is_new,
                },
                known: file.is_none() || side.uri.starts_with("file:") && !self.asks_about_lists(),
                seen: Seen {
                    id: side_name(tab, file, side.is_new),
                    version: diff.version,
                    ranges: match content {
                        // They have a message of their own.
                        Content::Tab { .. } => vec![],
                        _ => side.shown.into_iter().collect(),
                    },
                    content,
                    selections: editor.unwrap_or_else(|| vec![Default::default()]),
                },
            }
        });
        sides.collect()
    }

    /// The editor for commands of extensions, if it is one of these.
    fn front_more(&self, list: &[More], w: &Window, cx: &App) -> Option<String> {
        let at = |place: Place| {
            let mut found = list.iter().filter(|more| more.place == place);
            found.next().map(|more| more.seen.id.clone())
        };
        let has_keyboard = |place: Place| {
            let editor = self.editor_there(place);
            editor.is_some_and(|editor| editor.focus_handle(cx).is_focused(w))
        };
        let inputs = list.iter().map(|more| more.place);
        let inputs = inputs.filter(|place| matches!(place, Place::Input(_)));
        for place in [Place::Output, Place::Peek].into_iter().chain(inputs) {
            if has_keyboard(place) {
                return at(place);
            }
        }
        if self.defaults_in_front(self.active).is_some() {
            return at(Place::Half(self.half_id(self.active)));
        }
        let diff = self.front_comparison()?;
        let version = diff.version;
        if self.compared_side(w, cx) == Some(true) {
            return at(Place::Side {
                version,
                is_new: false,
            });
        }
        // The host knows the modified side of a comparison in a tab.
        self.active_multi_diff()?;
        at(Place::Side {
            version,
            is_new: true,
        })
    }

    /// What changed the cursors there last.
    fn source_there(&self, place: Place, w: &Window) -> &'static str {
        let is_text = matches!(place, Place::Peek | Place::Half(_));
        match self.editor_there(place).filter(|_| is_text) {
            Some(editor) => self.selection_input.source(editor),
            None if w.last_input_was_keyboard() => "keyboard",
            None => "mouse",
        }
    }

    fn editor_there(&self, place: Place) -> Option<&Entity<EditorState>> {
        match place {
            Place::Output => self.channels.editor.as_ref(),
            Place::Peek => Some(&self.peek.as_ref()?.preview.as_ref()?.editor),
            Place::Side { version, is_new } => self.comparison(version)?.editor_of(is_new),
            Place::Input(id) => self.merge_with(id)?.input(id),
            Place::Half(tab) => Some(self.half_in(tab)?.editor()),
        }
    }

    fn half_in(&self, tab: u64) -> Option<&Other> {
        let mut halves = self.halves.iter();
        Some(&halves.find(|half| half.tab == tab)?.other)
    }

    /// The text of this editor, if it is one of these.
    pub(super) fn elsewhere(&self, editor: &Entity<EditorState>) -> Option<Elsewhere<'_>> {
        let mut told = self.more.told.iter();
        let more = told.find(|more| self.editor_there(more.place) == Some(editor))?;
        let Content::Text {
            uri, language_id, ..
        } = &more.seen.content
        else {
            return None;
        };
        let (path, doc) = match more.place {
            Place::Output => (None, None),
            Place::Peek => {
                let path = &self.peek.as_ref()?.preview.as_ref()?.path;
                (Some(path.clone()), self.text_at(path))
            }
            Place::Side { version, is_new } => (
                self.comparison_language(uri).0,
                self.comparison(version)?.document_of(is_new),
            ),
            Place::Input(id) => (Some(self.merge_with(id)?.path().to_owned()), None),
            Place::Half(tab) => match self.half_in(tab)? {
                Other::View(view) => (view.path.clone(), self.text_in(view.owner.entity_id())),
                Other::Defaults(_) => (None, None),
            },
        };
        Some(Elsewhere {
            id: &more.seen.id,
            version: more.seen.version,
            path,
            language: language_id.as_deref().unwrap_or("plaintext"),
            doc,
        })
    }

    /// The one of these editors that has the keyboard, and its cursor.
    pub(super) fn front_elsewhere(&self, cx: &App) -> Option<(Entity<EditorState>, usize)> {
        let more = self.more.find(self.more.front.as_deref()?)?;
        let editor = self.editor_there(more.place)?;
        let (_, cursor) = more.seen.selections.first()?;
        Some((editor.clone(), cursor.byte(editor.read(cx).text())))
    }

    fn text_there(&self, place: Place, cx: &App) -> Option<Rope> {
        if let Place::Side { version, is_new } = place {
            return Some(self.comparison(version)?.text_of(is_new));
        }
        Some(self.editor_there(place)?.read(cx).text().clone())
    }

    /// What the host calls a side of this comparison.
    fn side_id(&self, version: u64, is_new: bool) -> Option<String> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Diff(diff, _) if diff.version == version => {
                Some(side_name(&tab.tab_id(), None, is_new))
            }
            Tab::Changes(page) => {
                let file = page.name_of(version)?;
                Some(side_name(&page.id.to_string(), Some(file), is_new))
            }
            _ => None,
        })
    }

    /// The texts of a comparison were read again. Its sides keep what
    /// extensions have drawn there.
    pub(super) fn inherit_more(&mut self, version: u64, cx: &mut Context<Self>) {
        for is_new in [false, true] {
            let place = Place::Side { version, is_new };
            let editor = self.editor_there(place).cloned();
            if let Some((editor, id)) = editor.zip(self.side_id(version, is_new)) {
                self.decorations.inherit(("", Path::new(&id)), &editor, cx);
            }
        }
    }

    /// A file in a list has no documents until somebody needs them. Marks do.
    fn read_marked_sides(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let marked = self.more.told.iter().filter(|more| {
            let Place::Side { version, is_new } = more.place else {
                return false;
            };
            self.decorations.marks(Path::new(&more.seen.id))
                || self.has_side_reviews(version, is_new)
        });
        let ids: Vec<_> = marked.map(|more| more.seen.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        let list = self.more_editors(cx).into_iter();
        for more in list.filter(|more| ids.contains(&more.seen.id)) {
            if let Place::Side { version, .. } = more.place {
                self.make_compared_texts(version, w, cx);
            }
        }
    }

    /// An extension is about to draw. In one of these editors that has to wait
    /// while the window still shows an earlier text of its file. Then nothing
    /// is returned.
    pub(super) fn ready_more(
        &mut self,
        mut update: Update,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Update> {
        self.more.waiting.retain(|last| !update.replaces(last));
        let Update::Set {
            path,
            version,
            size,
            ranges,
            ..
        } = &mut update
        else {
            return Some(update);
        };
        let more = path.to_str().and_then(|id| self.more.find(id));
        let Some((place, told)) = more.map(|more| (more.place, more.seen.version)) else {
            return Some(update);
        };
        if let Place::Side { version, .. } = place {
            self.make_compared_texts(version, w, cx);
        }
        let Some(size) = size.filter(|_| !ranges.is_empty()) else {
            return Some(update);
        };
        let text = self.text_there(place, cx);
        if text.is_none_or(|text| text.byte_to_utf16_idx(text.len()) != size) {
            self.more.waiting.push(update);
            return None;
        }
        *version = told;
        Some(update)
    }

    fn draw_waiting(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for update in std::mem::take(&mut self.more.waiting) {
            let is_open = matches!(&update, Update::Set { path, .. } if self.more.has(path));
            if is_open && let Some(update) = self.ready_more(update, w, cx) {
                self.decorate(update, cx);
            }
        }
    }

    /// The editor in which an extension draws, and the version of its text.
    /// The lines of another comparison say nothing about this one.
    pub(super) fn more_drawn(&self, id: &Path, version: u64) -> Option<(Entity<EditorState>, u64)> {
        let more = self.more.find(id.to_str()?)?;
        let now = match more.place {
            Place::Output => self.channels.version,
            Place::Peek | Place::Side { .. } | Place::Input(_) | Place::Half(_) => {
                more.seen.version
            }
        };
        if matches!(more.place, Place::Side { .. }) && version != now {
            return None;
        }
        Some((self.editor_there(more.place)?.clone(), now))
    }

    pub(super) fn reveal_more(
        &mut self,
        id: &str,
        version: u64,
        (start, end): (Pos, Pos),
        kind: u8,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = self.more.find(id).map(|more| more.place) else {
            return;
        };
        match place {
            Place::Output | Place::Peek | Place::Input(_) | Place::Half(_) => {
                if let Some(editor) = self.editor_there(place) {
                    Self::reveal_editor(editor, start, end, kind, cx);
                }
            }
            Place::Side {
                version: now,
                is_new,
            } => {
                if let Some(diff) = self.comparison(now).filter(|_| now == version) {
                    diff.reveal_in(is_new, start, end, kind);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn select_more(
        &mut self,
        id: &str,
        version: u64,
        ranges: &[(Pos, Pos)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.more.find(id).map(|more| more.place);
        let (Some(place), Some((first, others))) = (place, ranges.split_first()) else {
            return;
        };
        if let Place::Side { version: now, .. } = place {
            if now != version {
                return;
            }
            self.make_compared_texts(version, w, cx);
        }
        self.more.moved = Some(id.to_owned());
        if let Some(editor) = self.editor_there(place).cloned() {
            self.selection_input.command(&editor);
            multi_cursor::set(&editor, *first, others, cx);
        }
        cx.notify();
    }

    /// The names of the editors, with what is marked there.
    #[cfg(feature = "smoke")]
    pub(super) fn more_marks(&self, cx: &App) -> Vec<(String, Vec<String>)> {
        let words = |more: &More| {
            let Some(editor) = self.editor_there(more.place) else {
                return vec![];
            };
            let text = editor.read(cx).text();
            let ranges = self.decorations.all_ranges(editor).into_iter();
            ranges.map(|range| text.slice(range).to_string()).collect()
        };
        let editors = self.more.told.iter();
        editors
            .map(|more| (more.seen.id.clone(), words(more)))
            .collect()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn more_editor(&self, name: &str) -> Option<&Entity<EditorState>> {
        let mut editors = self.more.told.iter();
        self.editor_there(editors.find(|more| more.seen.id.contains(name))?.place)
    }

    /// The letters of these editors and the height of their lines, for texts
    /// that extensions put between them.
    pub(super) fn more_letters(
        &self,
        editor: EntityId,
        cx: &App,
    ) -> Option<(fonts::Letters, gpui::Pixels)> {
        let is_it = |place| self.editor_there(place).map(Entity::entity_id) == Some(editor);
        if is_it(Place::Output) {
            return Some(output::letters(cx));
        }
        let (path, language) = if let Some(merge) = self.merge_with(editor) {
            (Some(merge.path()), document::language(merge.path()))
        } else if self.tab_beside(editor).is_some() {
            (None, halves::JSON)
        } else {
            let preview = self.peek.as_ref()?.preview.as_ref();
            let preview = preview.filter(|_| is_it(Place::Peek))?;
            (Some(preview.path.as_path()), preview.language.as_str())
        };
        let height = gpui::px(self.metrics(path, language).height);
        Some((self.letters(path, language, cx), height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(version: u64) -> More {
        More {
            place: Place::Output,
            known: false,
            seen: Seen {
                id: format!("{OUTPUT}a"),
                version,
                content: Content::text("output:a".into(), Some("Log")),
                selections: vec![Default::default()],
                ranges: vec![],
            },
        }
    }

    #[test]
    fn the_host_reads_these_names() {
        let mut more = output(3);
        assert_eq!(
            json!(more.seen),
            json!({"id":"more:output a", "version":3, "uri":"output:a", "languageId":"Log",
                "selections":[[{"line":0,"character":0},{"line":0,"character":0}]], "ranges":[]})
        );
        more.seen.content = Content::Tab {
            tab_id: "diff:1".into(),
            modified: "file:///a".into(),
        };
        let event = json!(more.seen);
        assert_eq!(
            (&event["tabId"], &event["modified"]),
            (&json!("diff:1"), &json!("file:///a"))
        );
    }

    #[test]
    fn a_text_that_grows_comes_in_parts() {
        let old = (1, Rope::from("one\n"));
        let parts = |text: &str| news("a", 2, &Rope::from(text), Some(&old));
        let grown = json!({"id":"a", "version":2, "after":1, "text":"é\n"});
        assert_eq!(parts("one\né\n"), grown);
        let whole = |text: &str| json!({"id":"a", "version":2, "text":text});
        assert_eq!(parts("on"), whole("on"));
        assert_eq!(parts("two\none\n"), whole("two\none\n"));
        assert_eq!(news("a", 2, &Rope::from("x"), None), whole("x"));
    }

    #[test]
    fn a_busy_output_is_told_from_time_to_time() {
        let now = Instant::now();
        let mut more = MoreEditors {
            told: vec![output(1)],
            rest: Some(now + rest(0)),
            ..Default::default()
        };
        let mut list = [output(2)];
        assert_eq!(more.hold(&mut list, now), Some(rest(0)));
        assert_eq!(list[0].seen.version, 1);
        // Nothing new needs no time, and neither does another channel.
        assert_eq!(more.hold(&mut [output(1)], now), None);
        more.told[0].seen.id.push('b');
        assert_eq!(more.hold(&mut [output(2)], now), None);
        more.told = vec![output(1)];
        let mut list = [output(2)];
        assert_eq!(more.hold(&mut list, now + rest(1024)), None);
        assert_eq!(list[0].seen.version, 2);
    }
}
