//! Text that is let go in another editor. A move changes two files in one
//! step, so that Undo asks about the other one too.
use super::*;

/// Views of a file change places with each other, so this names the place.
enum Spot {
    Tab(String),
    Cell(String, PathBuf),
    /// The tab, and whether it is the second half.
    Half(u64, bool),
    /// An editor in a window of its own stays the same.
    Window,
}

struct Load {
    /// The file that it is from, and where it was.
    key: PathBuf,
    range: Range<usize>,
    text: String,
    copies: bool,
}

struct Target {
    editor: Entity<EditorState>,
    window: AnyWindowHandle,
    key: PathBuf,
    spot: Spot,
    to: usize,
}

/// The text with other text in place of a range.
fn replaced(text: &str, range: Range<usize>, with: &str) -> Option<String> {
    let (before, after) = (text.get(..range.start)?, text.get(range.end..)?);
    Some([before, with, after].concat())
}

#[expect(clippy::too_many_arguments, reason = "It has one caller")]
pub(super) fn deliver(
    source: &Entity<EditorState>,
    range: Range<usize>,
    copies: bool,
    from: WeakEntity<Workbench>,
    editor: &Entity<EditorState>,
    to: usize,
    over: Over,
    cx: &mut App,
) {
    let load = from.upgrade().and_then(|app| {
        let text = source.read(cx).text();
        let inside = range.end <= text.len();
        let key = app.read(cx).text_behind(source.entity_id())?.key()?;
        inside.then(|| Load {
            key: key.to_owned(),
            text: text.slice(range.clone()).to_string(),
            range,
            copies,
        })
    });
    let into = over.app.clone();
    let target = into.upgrade().and_then(|app| {
        let app = app.read(cx);
        Some(Target {
            editor: editor.clone(),
            window: over.window,
            key: app.text_behind(editor.entity_id())?.key()?.to_owned(),
            spot: app.spot_of(editor)?,
            to,
        })
    });
    let (Some(load), Some(target)) = (load, target) else {
        return;
    };
    // The workbench is busy with the mouse itself.
    cx.defer(move |cx| {
        let both = from == into;
        let Some(app) = into.upgrade() else { return };
        let took = bound::enter(&app, None, cx, |app, w, cx| {
            app.take_dragged(&load, both, target, w, cx)
        });
        if !both
            && !load.copies
            && matches!(took, Ok(true))
            && let Some(app) = from.upgrade()
        {
            let _ = bound::enter(&app, None, cx, |app, w, cx| {
                let change = app.dragged_change(&load.key, load.range, "");
                change.is_some_and(|change| app.workspace_edit(vec![change], w, cx))
            });
        }
    });
}

impl Workbench {
    /// Whether text can be dragged into this editor.
    pub(super) fn takes_dragged(&self, editor: &Entity<EditorState>, cx: &App) -> bool {
        let doc = self.text_behind(editor.entity_id());
        doc.is_some_and(|doc| doc.key().is_some() && self.can_edit(doc, cx))
            && !editor.read(cx).is_composing()
    }

    /// Whether two editors show one text.
    pub(super) fn shares_text(&self, a: &Entity<EditorState>, b: &Entity<EditorState>) -> bool {
        let text = |editor: &Entity<EditorState>| {
            let doc = self.text_behind(editor.entity_id());
            doc.map(|doc| doc.editor.entity_id())
        };
        text(a).is_some() && text(a) == text(b)
    }

    fn spot_of(&self, editor: &Entity<EditorState>) -> Option<Spot> {
        if self.detached.source_of(editor).is_some() {
            return Some(Spot::Window);
        }
        if let Some((tab, second)) = self.half_of(editor) {
            return Some(Spot::Half(tab, second));
        }
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Linked(view) => (view.editor == *editor).then(|| Spot::Tab(tab.tab_id())),
            Tab::Notebook(book) => {
                let mut texts = book.texts();
                let doc = texts.find(|doc| doc.editor == *editor)?;
                Some(Spot::Cell(tab.tab_id(), doc.key()?.to_owned()))
            }
            tab => (tab.editor() == Some(editor)).then(|| Spot::Tab(tab.tab_id())),
        })
    }

    /// Give the keyboard to an editor. Returns the one that is there then.
    fn enter_spot(
        &mut self,
        spot: &Spot,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<EditorState>> {
        let (id, cell) = match spot {
            Spot::Window => return None,
            Spot::Half(tab, second) => {
                self.enter_half(*tab, *second, w, cx);
                return self.tabs.get(self.active)?.editor().cloned();
            }
            Spot::Tab(id) => (id, None),
            Spot::Cell(id, key) => (id, Some(key)),
        };
        let ix = self.tabs.iter().position(|tab| tab.tab_id() == *id)?;
        self.activate(ix, w, cx);
        let tab = self.tabs.get(self.active)?;
        match cell {
            None => tab.editor().cloned(),
            Some(key) => {
                let doc = tab.texts().find(|doc| doc.key() == Some(key))?;
                Some(doc.editor.clone())
            }
        }
    }

    /// What dragged text does to one file.
    fn dragged_change(&self, key: &Path, range: Range<usize>, text: &str) -> Option<host::Change> {
        let doc = self.text_at(key)?;
        Some(host::Change {
            path: key.to_owned(),
            version: Some(doc.version),
            text: replaced(&doc.text, range, text)?,
            original: None,
            encoding: Default::default(),
            crlf: None,
            tab_id: None,
            tabstops: Vec::new(),
            selection: None,
            spans: Vec::new(),
            format: None,
        })
    }

    /// Put dragged text into an editor. `both` says that it is from this
    /// workbench too.
    fn take_dragged(
        &mut self,
        load: &Load,
        both: bool,
        target: Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Target {
            editor,
            window,
            key,
            spot,
            to,
        } = target;
        let same = both && load.key == key;
        if !same {
            let Some(change) = self.dragged_change(&key, to..to, &load.text) else {
                return false;
            };
            let mut changes = vec![change];
            if both && !load.copies {
                changes.extend(self.dragged_change(&load.key, load.range.clone(), ""));
            }
            let title = if load.copies {
                "Copy Text"
            } else {
                "Move Text"
            };
            if !self.titled(Some(title.into()), |app| app.workspace_edit(changes, w, cx)) {
                return false;
            }
        }
        let editor = self.enter_spot(&spot, w, cx).unwrap_or(editor);
        let has_keys = !matches!(spot, Spot::Tab(_) | Spot::Half(..));
        let (range, text, copies) = (load.range.clone(), load.text.clone(), load.copies);
        // A window of its own gets the new text after this.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| {
                if same {
                    put(&editor, range, to, copies, w, cx);
                } else {
                    let end = to + text.len();
                    editor.update(cx, |state, cx| {
                        let all = state.text();
                        if end <= all.len() && all.slice(to..end) == *text {
                            state.set_selections(vec![(to..end, false)], cx);
                        }
                    });
                }
                if has_keys {
                    w.focus(&editor.focus_handle(cx), cx);
                }
                if !w.is_window_active() {
                    front::bring(w, cx);
                }
            });
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_goes_into_one_file_and_out_of_another() {
        assert_eq!(
            replaced("one three", 4..4, "two "),
            Some("one two three".into())
        );
        assert_eq!(replaced("one two", 3..7, ""), Some("one".into()));
        // The file has changed since then.
        assert_eq!(replaced("one", 2..7, ""), None);
        assert_eq!(replaced("é", 1..1, "x"), None);
    }
}
