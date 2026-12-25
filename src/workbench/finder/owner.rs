//! What the workbench does for the find widgets of its editors.
use super::*;
use gpui_kit::component::input;

/// The widget of each group of editors, by the number that the group keeps.
pub(in crate::workbench) struct Finders {
    all: Vec<(u64, Entity<Finder>)>,
    memory: Rc<RefCell<Memory>>,
    /// The widget whose match gets asked for, if it is not the one of a group.
    asked: Option<u64>,
    /// The rows above the text of Output.
    pub(super) output_room: Option<(EntityId, usize)>,
}

impl Finders {
    pub fn new(cx: &mut App) -> Self {
        Self {
            all: Vec::new(),
            memory: cx.default_global::<Registry>().memory.clone(),
            asked: None,
            output_room: None,
        }
    }

    pub(super) fn with_id(&self, id: u64) -> Option<&Entity<Finder>> {
        let known = self.all.iter().find(|(own, _)| *own == id);
        known.map(|(_, finder)| finder)
    }

    /// Go on with what an earlier session has kept.
    pub fn restore(&self, memory: Memory) {
        self.memory.replace(Memory {
            options: memory.options,
            history: memory.history.checked(),
        });
    }
}

/// Asks for the number of a match.
pub(in crate::workbench) struct Numbers {
    pub prompt: String,
    count: usize,
}

impl Numbers {
    fn new(count: usize) -> Self {
        Self {
            prompt: format!("Type a number to go to a specific match (between 1 and {count})"),
            count,
        }
    }

    /// The match that a text means. Negative numbers count from the end.
    fn parse(&self, text: &str) -> Option<usize> {
        let number = text.trim().parse::<isize>().ok()?;
        let place = match number {
            1.. => number as usize,
            _ => (self.count + 1).checked_add_signed(number)?,
        };
        (1..=self.count).contains(&place).then_some(place)
    }
}

pub(in crate::workbench) const SLOW: &str =
    "Nothing was replaced, because this regular expression takes too long.";

impl Workbench {
    fn find_rules(&self, ix: usize) -> Option<Rules> {
        let (path, language) = match self.tabs.get(ix)? {
            Tab::Doc(_) | Tab::Linked(_) => {
                let doc = self.tabs[self.model_index(ix)?].doc()?;
                (doc.path.as_deref(), doc.language())
            }
            Tab::Virtual(doc) => (None, doc.language.as_str()),
            Tab::Search(page) => (page.path(), page.doc.language()),
            _ => return None,
        };
        let fit = self.tabs[ix]
            .editor()
            .and_then(|editor| self.fit_of(editor));
        let line = fit.map_or_else(|| self.metrics(path, language).height, |fit| fit.line);
        Some(Rules::read(&self.settings, path, language, line))
    }

    /// The editor that a group shows.
    fn find_place(&self, ix: usize) -> Option<(&Entity<EditorState>, Rules)> {
        if let Some(editor) = self.defaults_in_front(ix) {
            let line = self.metrics(None, "jsonc").height;
            let rules = Rules::read(&self.settings, None, "jsonc", line);
            return Some((editor, rules));
        }
        if let Some((editor, path)) = self.merge_side_used(ix) {
            let language = document::language(path);
            let line = self.metrics(Some(path), language).height;
            let rules = Rules::read(&self.settings, Some(path), language, line);
            return Some((editor, rules));
        }
        // An editor inside of a comparison is one of its sides.
        let outer = self.tabs.get(self.groups.outer(ix));
        let compared = match outer {
            Some(Tab::Diff(diff, _)) => diff.searched_text().map(|doc| (&**diff, doc)),
            Some(Tab::Changes(page)) => page.searched_text(),
            _ => None,
        };
        if let Some((diff, doc)) = compared {
            let path = doc.path.as_deref();
            let rules = Rules::read(&self.settings, path, doc.language(), diff.line_height());
            return Some((&doc.editor, rules));
        }
        if matches!(outer, Some(Tab::Diff(diff, _)) if diff.covered()) {
            return None;
        }
        Some((self.tabs.get(ix)?.editor()?, self.find_rules(ix)?))
    }

    /// The widgets and the groups that show them.
    pub(in crate::workbench) fn find_widgets(
        &self,
    ) -> impl Iterator<Item = (usize, &Entity<Finder>)> {
        let all = self.finders.all.iter();
        all.filter_map(|(id, finder)| Some((self.groups.with_id(*id)?, finder)))
    }

    /// Let each widget follow its group to another editor.
    pub(in crate::workbench) fn sync_finders(&mut self, cx: &mut Context<Self>) {
        let mut all = std::mem::take(&mut self.finders.all);
        all.retain(|(id, finder)| {
            let group = self.groups.with_id(*id);
            let shown = group.and_then(|group| self.groups.showing(group));
            let place = match *id {
                panel::OUTPUT => self.output_place(),
                _ => shown.and_then(|ix| self.find_place(ix)),
            };
            finder.update(cx, |finder, cx| match place {
                Some((editor, rules)) => finder.sync(editor, rules, cx),
                None => finder.leave(cx),
            });
            group.is_some() || *id == panel::OUTPUT
        });
        self.finders.all = all;
        self.fit_output(cx);
    }

    fn finder(
        &mut self,
        in_output: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Finder>> {
        let (id, place) = if in_output {
            (panel::OUTPUT, self.output_place())
        } else {
            let group = self.groups.group_of(self.active)?;
            (self.groups.id(group), self.find_place(self.active))
        };
        let known = self.finders.with_id(id).cloned();
        let (editor, rules) = place?;
        let editor = editor.clone();
        if let Some(finder) = known {
            finder.update(cx, |finder, cx| finder.sync(&editor, rules, cx));
            return Some(finder);
        }
        let finder = cx.new(|cx| Finder::new(&editor, rules, w, cx));
        cx.observe(&finder, |_, _, cx| cx.notify()).detach();
        self.finders.all.push((id, finder.clone()));
        Some(finder)
    }

    /// Run a command in the editor that has or had the keyboard.
    pub(in crate::workbench) fn find_in_editor(
        &mut self,
        id: &str,
        args: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !handles(id) {
            return false;
        }
        let in_output = self.finds_in_output(w, cx);
        if !in_output && self.find_in_notebook(id, w, cx) {
            return true;
        }
        self.follow_merge_focus(w, cx);
        let Some(finder) = self.finder(in_output, w, cx) else {
            return false;
        };
        let editor = finder.read(cx).editor.clone();
        match finder.update(cx, |finder, cx| finder.run(id, args, w, cx)) {
            Outcome::Other => return false,
            Outcome::Done => {}
            Outcome::Ask => {
                self.finders.asked = in_output.then_some(panel::OUTPUT);
                self.ask_match(w, cx);
            }
            Outcome::Slow => self.message("warn", SLOW, cx),
            Outcome::Edit(edit) => {
                if !editor.read(cx).is_composing() {
                    let ranges = edit.ranges.clone();
                    let keep = tracked::Keep::Offset;
                    self.edit_text(&editor, &edit.edits, &edit.text, ranges, keep, w, cx);
                    self.publish_command(true, w, cx);
                    finder.update(cx, |finder, cx| finder.replaced(&edit, cx));
                }
            }
            Outcome::Select(ranges, limit) => {
                editor.update(cx, |state, cx| state.set_selections(ranges, cx));
                w.focus(&editor.focus_handle(cx), cx);
                if !in_output {
                    self.publish_command(false, w, cx);
                }
                if let Some(limit) = limit {
                    self.message("info", selecting::limited(limit), cx);
                }
            }
        }
        cx.notify();
        true
    }

    fn ask_match(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let count = self.asked_finder(cx);
        let count = count.map_or(0, |finder| finder.read(cx).count());
        if count == 0 {
            self.message("warn", "No matches. Try searching for something else.", cx);
            return;
        }
        self.pick(Picker::Match(Numbers::new(count)), w, cx);
    }

    /// Say what the typed number stands for. Returns whether one is asked for.
    pub(in crate::workbench) fn filter_match(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Picker::Match(numbers)) = &self.picker else {
            return false;
        };
        let text = self.query.read(cx).value();
        let place = numbers.parse(&text);
        let title = match place {
            Some(place) => format!("Go to match {place} of {}", numbers.count),
            None => format!("Please type a number between 1 and {}", numbers.count),
        };
        self.choices = vec![Choice {
            title,
            index: place.unwrap_or(0),
            ..Default::default()
        }];
        self.selected = 0;
        self.choice_focused(cx);
        cx.notify();
        true
    }

    /// Where the match is that a row of the list stands for.
    pub(in crate::workbench) fn match_place(&self, number: usize, cx: &App) -> Option<(Pos, Pos)> {
        let finder = self.asked_finder(cx)?.read(cx);
        let (found, _) = finder.found();
        let hit = found.get(number.checked_sub(1)?)?;
        let text = finder.editor.read(cx).text();
        Some((Pos::at(text, hit.start), Pos::at(text, hit.end)))
    }

    pub(in crate::workbench) fn go_to_match(&mut self, number: usize, cx: &mut Context<Self>) {
        if let Some(finder) = self.asked_finder(cx) {
            finder.update(cx, |finder, cx| finder.go_to(number, cx));
        }
    }

    /// The widget that the list with a match belongs to.
    fn asked_finder(&self, cx: &App) -> Option<Entity<Finder>> {
        let finder = match self.finders.asked {
            Some(id) => self.finders.with_id(id).cloned(),
            None => of(self.find_place(self.active)?.0.entity_id(), cx),
        };
        finder.filter(|finder| finder.read(cx).visible)
    }

    /// The menu asks whatever has the keyboard. An editor leaves it to us.
    pub(in crate::workbench) fn find_by_action(
        &mut self,
        _: &input::Search,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_editor = self.binding_focus(w, cx) == 0
            || self.find_has_keys(w, cx)
            || self.in_merge_side(w, cx)
            || self.finds_in_output(w, cx)
            || self
                .notebook_state(w, cx)
                .is_some_and(|s| s.list || s.text || s.in_box)
            || self.focus.is_focused(w);
        if !in_editor || !self.find_in_editor(FIND, &Value::Null, w, cx) {
            cx.propagate();
        }
    }

    /// The field of a widget that has the keyboard.
    pub(in crate::workbench) fn find_field(&self, w: &Window, cx: &App) -> Option<Field> {
        self.focused_finder(w, cx).map(|(_, field)| field)
    }

    /// Whether the keyboard is somewhere in a widget.
    pub(in crate::workbench) fn find_has_keys(&self, w: &Window, cx: &App) -> bool {
        let mut finders = self.finders.all.iter();
        finders.any(|(_, finder)| finder.read(cx).has_keys(w, cx))
    }

    /// Tab goes from the last button of a widget to its text, as in VS Code.
    pub(in crate::workbench) fn finder_tab(
        &self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.key != "tab" || key.modifiers.modified() {
            return false;
        }
        let mut finders = self.finders.all.iter().map(|(_, finder)| finder.read(cx));
        let Some(finder) = finders.find(|finder| finder.at_end(w)) else {
            return false;
        };
        let focus = finder.editor.focus_handle(cx);
        w.focus(&focus, cx);
        true
    }

    pub(in crate::workbench) fn focused_finder(
        &self,
        w: &Window,
        cx: &App,
    ) -> Option<(Entity<Finder>, Field)> {
        let mut finders = self.finders.all.iter();
        finders.find_map(|(_, finder)| Some((finder.clone(), finder.read(cx).focused(w, cx)?)))
    }

    pub(in crate::workbench) fn active_finder<'a>(&self, cx: &'a App) -> Option<&'a Finder> {
        let (editor, _) = self.find_place(self.active)?;
        let finder = of(editor.entity_id(), cx)?;
        let finder = finder.entity_id();
        let mut finders = self.finders.all.iter();
        let (_, finder) = finders.find(|(_, other)| other.entity_id() == finder)?;
        Some(finder.read(cx)).filter(|finder| finder.visible)
    }

    /// What key bindings can ask about the widget. It counts as a part of the
    /// editor.
    pub(in crate::workbench) fn find_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let field = self.find_field(w, cx);
        let has_keys = self.find_has_keys(w, cx);
        let book = match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => book.finds(),
            _ => false,
        };
        [
            (
                "findWidgetVisible",
                book || self.active_finder(cx).is_some(),
            ),
            ("findWidgetFocused", has_keys),
            ("findInputFocussed", field == Some(Field::Query)),
            ("replaceInputFocussed", field == Some(Field::Replacement)),
        ]
        .into_iter()
        .chain(has_keys.then_some(("editorFocus", true)))
    }

    /// What the session keeps of the options and of earlier texts.
    pub(in crate::workbench) fn saved_find(&self) -> Memory {
        let mut memory = self.finders.memory.borrow().clone();
        for (key, field) in [
            ("editor.find.history", Field::Query),
            ("editor.find.replaceHistory", Field::Replacement),
        ] {
            if self.settings.get(key, "") == "never" {
                memory.history.forget(field);
            }
        }
        memory
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_session_knows_the_options_and_earlier_texts() {
        let mut memory = Memory::default();
        memory.options.word = true;
        memory.history.add(Field::Query, "foo");
        memory.history.add(Field::Replacement, "bar");
        let saved = serde_json::to_value(&memory).unwrap();
        let finders = Finders {
            all: Vec::new(),
            memory: Default::default(),
            asked: None,
            output_room: None,
        };
        finders.restore(serde_json::from_value(saved.clone()).unwrap());
        let mut memory = finders.memory.borrow_mut();
        assert_eq!(serde_json::to_value(&*memory).unwrap(), saved);
        assert!(memory.options.word);
        let earlier = memory.history.step(Field::Query, "", true);
        assert_eq!(earlier.as_deref(), Some("foo"));
    }

    #[test]
    fn numbers_count_from_both_ends() {
        let numbers = Numbers::new(5);
        for (text, expected) in [
            ("1", Some(1)),
            (" 5 ", Some(5)),
            ("-1", Some(5)),
            ("-5", Some(1)),
            ("6", None),
            ("-6", None),
            ("0", None),
            ("x", None),
            ("", None),
        ] {
            assert_eq!(numbers.parse(text), expected, "{text}");
        }
    }
}
