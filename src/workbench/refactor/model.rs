//! What a refactoring would change, and which of it is checked.
use crate::host::refactor::{Edit, Kind, Place, Source};
use gpui_kit::component::input::{Rope, RopeExt};
use std::collections::HashMap;

/// What a file has in one group: all of its edits, or those of one type.
#[derive(Debug, PartialEq)]
pub struct Part {
    pub file: usize,
    pub edits: Vec<usize>,
}

pub struct File {
    pub place: Place,
    pub target: Option<Place>,
    /// Sorted by where they begin.
    pub edits: Vec<usize>,
    /// What the edits are about: the old text, or what a new file begins with.
    text: Rope,
}

pub struct Category {
    /// The first edit says how the group looks.
    pub label: String,
    pub sample: usize,
    pub parts: Vec<Part>,
}

pub struct Model {
    pub edits: Vec<Edit>,
    pub checked: Vec<bool>,
    pub files: Vec<File>,
    pub categories: Vec<Category>,
}

/// A row of the tree. Its key stays the same while the grouping does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    Category(usize),
    /// A category, or `None` for groups by file, and a file.
    File(Option<usize>, usize),
    Text(Option<usize>, usize, usize),
}

/// One line that shows what a text edit does.
#[derive(Debug, PartialEq)]
pub struct Snippet {
    pub prefix: String,
    pub removed: String,
    pub inserted: String,
    pub suffix: String,
}

fn category_of(edit: &Edit) -> &str {
    edit.label.as_deref().unwrap_or_default()
}

/// The end of a line that is about this long, without half a word.
fn tail(text: &str) -> &str {
    let mut found = 0;
    for (count, (at, letter)) in text.char_indices().rev().enumerate() {
        if count >= 50 || count >= 23 && !(letter.is_alphanumeric() || letter == '_') {
            break;
        }
        found = text.len() - at;
    }
    text[text.len() - found..].trim_start()
}

fn head(text: &str) -> &str {
    let end = text.char_indices().nth(80).map_or(text.len(), |(at, _)| at);
    &text[..end]
}

fn one_line(text: &str) -> String {
    const LIMIT: usize = 400;
    let mut line: String = text
        .chars()
        .take(LIMIT)
        .map(|letter| if letter == '\n' { '⏎' } else { letter })
        .filter(|letter| *letter != '\r')
        .collect();
    if text.chars().nth(LIMIT).is_some() {
        line.push('…');
    }
    line
}

impl Model {
    pub fn new(edits: Vec<Edit>, sources: Vec<Source>) -> Self {
        let mut texts: HashMap<String, Rope> = sources
            .into_iter()
            .filter_map(|file| Some((file.uri, Rope::from(file.text?.as_str()))))
            .collect();
        // Edits after a rename name the new file. They belong to the old one.
        let mut old = HashMap::new();
        let mut files: Vec<File> = vec![];
        let mut categories: Vec<Category> = vec![];
        for (ix, edit) in edits.iter().enumerate() {
            if let Some(target) = &edit.target {
                old.insert(target.uri.clone(), edit.place.uri.clone());
            }
            let known = |uri: &str| files.iter().position(|file| file.place.uri == *uri);
            let file = known(&edit.place.uri)
                .or_else(|| known(old.get(&edit.place.uri)?))
                .unwrap_or(files.len());
            if file == files.len() {
                files.push(File {
                    place: edit.place.clone(),
                    target: None,
                    edits: vec![],
                    text: texts.remove(&edit.place.uri).unwrap_or_default(),
                });
            }
            if edit.kind == Kind::Create {
                files[file].text = Rope::from(edit.text.as_str());
            }
            files[file].edits.push(ix);
            if edit.target.is_some() {
                files[file].target = edit.target.clone();
            }
            let label = category_of(edit);
            let named = categories
                .iter()
                .position(|category| category.label == label);
            let category = named.unwrap_or(categories.len());
            if named.is_none() {
                categories.push(Category {
                    label: label.to_owned(),
                    sample: ix,
                    parts: vec![],
                });
            }
            let parts = &mut categories[category].parts;
            match parts.iter_mut().find(|part| part.file == file) {
                Some(part) => part.edits.push(ix),
                None => parts.push(Part {
                    file,
                    edits: vec![ix],
                }),
            }
        }
        let order = |edits: &mut Vec<usize>, all: &[Edit]| edits.sort_by_key(|ix| all[*ix].start);
        for file in &mut files {
            order(&mut file.edits, &edits);
        }
        for category in &mut categories {
            for part in &mut category.parts {
                order(&mut part.edits, &edits);
            }
            category
                .parts
                .sort_by(|a, b| files[a.file].place.uri.cmp(&files[b.file].place.uri));
        }
        categories.sort_by_key(|category| {
            let confirm = edits[category.sample].confirm;
            let label = Self::title(&category.label).to_lowercase();
            (!confirm, label)
        });
        let checked = edits.iter().map(|edit| !edit.confirm).collect();
        let mut model = Self {
            edits,
            checked,
            files,
            categories,
        };
        // No change of the text without the new name of its file.
        for file in 0..model.files.len() {
            if !model.operations_checked(file) {
                for ix in model.files[file].edits.clone() {
                    model.checked[ix] = false;
                }
            }
        }
        model
    }

    /// Changes without a type are together.
    pub fn title(label: &str) -> &str {
        if label.is_empty() { "Other" } else { label }
    }

    /// The files in the order of the tree.
    pub fn sorted(&self) -> Vec<usize> {
        let mut files: Vec<_> = (0..self.files.len()).collect();
        files.sort_by(|a, b| self.files[*a].place.uri.cmp(&self.files[*b].place.uri));
        files
    }

    pub fn grouped(&self) -> bool {
        self.categories.len() > 1
    }

    pub fn any_checked(&self) -> bool {
        self.checked.contains(&true)
    }

    fn is_operation(&self, ix: usize) -> bool {
        self.edits[ix].kind != Kind::Text
    }

    /// Whether the file is created, renamed or deleted as planned.
    fn operations_checked(&self, file: usize) -> bool {
        let mut edits = self.files[file].edits.iter();
        edits.all(|ix| !self.is_operation(*ix) || self.checked[*ix])
    }

    pub fn edits_of(&self, category: Option<usize>, file: usize) -> &[usize] {
        match category {
            None => &self.files[file].edits,
            Some(category) => (self.categories[category].parts.iter())
                .find(|part| part.file == file)
                .map_or(&[], |part| &part.edits),
        }
    }

    pub fn texts_of(&self, category: Option<usize>, file: usize) -> Vec<usize> {
        let edits = self.edits_of(category, file).iter().copied();
        edits.filter(|ix| !self.is_operation(*ix)).collect()
    }

    /// What happens to the file itself in this group.
    pub fn operation(&self, category: Option<usize>, file: usize) -> Option<Kind> {
        let kinds: Vec<_> = (self.edits_of(category, file).iter())
            .map(|ix| self.edits[*ix].kind)
            .collect();
        let order = [Kind::Rename, Kind::Create, Kind::Delete];
        order.into_iter().find(|kind| kinds.contains(kind))
    }

    pub fn is_checked(&self, row: Row) -> bool {
        match row {
            Row::Text(_, _, ix) => self.checked[ix],
            Row::Category(category) => {
                let parts = self.categories[category].parts.iter();
                parts
                    .flat_map(|part| &part.edits)
                    .all(|ix| self.checked[*ix])
            }
            Row::File(category, file) if self.operation(category, file).is_none() => {
                let mut edits = self.edits_of(category, file).iter();
                edits.any(|ix| self.checked[*ix]) && self.operations_checked(file)
            }
            Row::File(category, file) => {
                let mut edits = self.edits_of(category, file).iter();
                edits.all(|ix| !self.is_operation(*ix) || self.checked[*ix])
            }
        }
    }

    /// A text can't change on its own if another type has its file and that
    /// change isn't wanted.
    pub fn is_disabled(&self, row: Row) -> bool {
        match row {
            Row::Category(_) => false,
            Row::File(category, file) | Row::Text(category, file, _) => {
                category.is_some()
                    && self.operation(category, file).is_none()
                    && !self.operations_checked(file)
            }
        }
    }

    pub fn toggle(&mut self, row: Row) {
        if self.is_disabled(row) {
            return;
        }
        let value = !self.is_checked(row);
        let changed: Vec<usize> = match row {
            Row::Category(category) => {
                let parts = self.categories[category].parts.iter();
                parts.flat_map(|part| part.edits.clone()).collect()
            }
            Row::File(category, file) if self.operation(category, file).is_some() => {
                self.files[file].edits.clone()
            }
            Row::File(category, file) => self.edits_of(category, file).to_vec(),
            Row::Text(category, file, ix) => {
                let edits = self.edits_of(category, file).iter().copied();
                let with = edits.filter(|other| value && self.is_operation(*other));
                with.chain([ix]).collect()
            }
        };
        for ix in changed {
            self.checked[ix] = value;
        }
    }

    pub fn snippet(&self, file: usize, ix: usize) -> Snippet {
        let edit = &self.edits[ix];
        let text = &self.files[file].text;
        let line = |line: usize| match line < text.lines_len() {
            true => text.slice_line(line).to_string(),
            false => String::new(),
        };
        let (start, end) = (edit.start.byte(text), edit.end.byte(text));
        let first = line(edit.start.line);
        let last = line(edit.end.line);
        let cut = |line: &str, character: usize| {
            let mut units = 0;
            let place = line.char_indices().find(|(_, letter)| {
                let here = units >= character;
                units += letter.len_utf16();
                here
            });
            place.map_or(line.len(), |(at, _)| at)
        };
        Snippet {
            prefix: tail(&first[..cut(&first, edit.start.character)]).to_owned(),
            removed: one_line(&text.slice(start..end.max(start)).to_string()),
            inserted: one_line(&edit.text),
            suffix: head(&last[cut(&last, edit.end.character)..]).to_owned(),
        }
    }

    /// The file before and after the checked changes.
    pub fn texts(&self, file: usize) -> (String, String) {
        let File { text, edits, .. } = &self.files[file];
        let source = text.to_string();
        let wanted = self.operations_checked(file);
        let old = match self.operation(None, file) {
            Some(Kind::Delete) if wanted => return (source, String::new()),
            Some(Kind::Create) if !wanted => return Default::default(),
            Some(Kind::Create) => String::new(),
            _ => source.clone(),
        };
        let mut after = String::new();
        let mut at = 0;
        for ix in edits.iter().filter(|ix| self.checked[**ix]) {
            let edit = &self.edits[*ix];
            if edit.kind != Kind::Text {
                continue;
            }
            let (start, end) = (edit.start.byte(text), edit.end.byte(text));
            // Extensions can write twice in one place, but not over a change.
            if start < at {
                continue;
            }
            after.push_str(&source[at..start]);
            after.push_str(&edit.text);
            at = end.max(start);
        }
        after.push_str(&source[at..]);
        (old, after)
    }

    /// Where a change begins in the new text.
    pub fn line_after(&self, file: usize, ix: usize) -> usize {
        let start = self.edits[ix].start;
        let before = self.files[file]
            .edits
            .iter()
            .map(|ix| (*ix, &self.edits[*ix]));
        let before = before.filter(|(other, edit)| {
            *other != ix && self.checked[*other] && edit.kind == Kind::Text && edit.start < start
        });
        before.fold(start.line, |line, (_, edit)| {
            let removed = edit.end.line - edit.start.line;
            (line + edit.text.matches('\n').count()).saturating_sub(removed)
        })
    }

    /// The numbers of what stays, for the extension host.
    pub fn accepted(&self) -> Vec<usize> {
        let edits = self.edits.iter().zip(&self.checked);
        edits
            .filter(|(_, checked)| **checked)
            .map(|(edit, _)| edit.index)
            .collect()
    }

    /// The rows of the tree, with what is open.
    pub fn rows(&self, by_file: bool, open: impl Fn(Row) -> bool) -> Vec<Row> {
        let mut rows = vec![];
        let add = |rows: &mut Vec<Row>, category: Option<usize>, file: usize| {
            let row = Row::File(category, file);
            rows.push(row);
            if open(row) {
                let texts = self.texts_of(category, file).into_iter();
                rows.extend(texts.map(|ix| Row::Text(category, file, ix)));
            }
        };
        if by_file {
            for file in self.sorted() {
                add(&mut rows, None, file);
            }
            return rows;
        }
        for (ix, category) in self.categories.iter().enumerate() {
            rows.push(Row::Category(ix));
            if open(Row::Category(ix)) {
                for part in &category.parts {
                    add(&mut rows, Some(ix), part.file);
                }
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Pos;
    use serde_json::json;

    fn uri(name: &str) -> String {
        format!("file:///{name}")
    }

    fn text(index: usize, file: &str, line: usize, span: [usize; 2], new: &str) -> Edit {
        serde_json::from_value(json!({
            "index": index, "kind": "text", "uri": uri(file), "path": file, "confirm": false,
            "start": {"line": line, "character": span[0]},
            "end": {"line": line, "character": span[1]}, "text": new,
        }))
        .unwrap()
    }

    fn on_file(index: usize, kind: &str, file: &str, target: Option<&str>) -> Edit {
        let target = target.map(|name| json!({"uri": uri(name), "path": name}));
        serde_json::from_value(json!({
            "index": index, "kind": kind, "uri": uri(file), "path": file, "confirm": false,
            "target": target,
        }))
        .unwrap()
    }

    fn labeled(mut edit: Edit, label: &str, confirm: bool) -> Edit {
        edit.label = Some(label.to_owned());
        edit.confirm = confirm;
        edit
    }

    fn model(edits: Vec<Edit>, sources: &[(&str, &str)]) -> Model {
        let source = |(name, text): &(&str, &str)| Source {
            uri: uri(name),
            text: Some((*text).to_owned()),
        };
        Model::new(edits, sources.iter().map(source).collect())
    }

    fn all(model: &Model, by_file: bool) -> Vec<Row> {
        model.rows(by_file, |_| true)
    }

    #[test]
    fn files_are_sorted_by_name_and_changes_by_place() {
        let edits = vec![
            text(4, "b", 1, [0, 1], "x"),
            text(5, "a", 0, [0, 1], "x"),
            text(6, "b", 0, [0, 1], "x"),
        ];
        let model = model(edits, &[("a", "one"), ("b", "one\ntwo")]);
        let (a, b) = (1, 0);
        assert_eq!(
            all(&model, true),
            [
                Row::File(None, a),
                Row::Text(None, a, 1),
                Row::File(None, b),
                Row::Text(None, b, 2),
                Row::Text(None, b, 0),
            ]
        );
        assert!(!model.grouped());
        assert_eq!(model.accepted(), [4, 5, 6]);
        assert_eq!(model.texts(b), ("one\ntwo".into(), "xne\nxwo".into()));
    }

    #[test]
    fn a_file_is_checked_with_any_of_its_changes_and_changes_all_of_them() {
        let edits = vec![text(0, "a", 0, [0, 1], "x"), text(1, "a", 0, [2, 3], "y")];
        let mut model = model(edits, &[("a", "one")]);
        let file = Row::File(None, 0);
        model.toggle(Row::Text(None, 0, 0));
        assert!(model.is_checked(file));
        assert_eq!(model.accepted(), [1]);
        assert_eq!(model.texts(0).1, "ony");
        model.toggle(file);
        assert!(!model.any_checked());
        assert_eq!(model.texts(0).1, "one");
        model.toggle(file);
        assert_eq!(model.accepted(), [0, 1]);
    }

    #[test]
    fn text_after_a_rename_belongs_to_the_old_file_and_needs_the_new_name() {
        let edits = vec![
            text(0, "old", 0, [0, 0], "a"),
            on_file(1, "rename", "old", Some("new")),
            text(2, "new", 0, [3, 3], "b"),
        ];
        let mut model = model(edits, &[("old", "one")]);
        assert_eq!(model.files.len(), 1);
        assert_eq!(model.operation(None, 0), Some(Kind::Rename));
        assert_eq!(model.texts(0).1, "aoneb");
        model.toggle(Row::File(None, 0));
        assert!(!model.any_checked());
        // One text brings the rename back, but not the other text.
        model.toggle(Row::Text(None, 0, 2));
        assert_eq!(model.accepted(), [1, 2]);
        assert!(model.is_checked(Row::File(None, 0)));
        // Without a text the file still gets its name.
        model.toggle(Row::Text(None, 0, 2));
        assert_eq!(model.accepted(), [1]);
        assert!(model.is_checked(Row::File(None, 0)));
    }

    #[test]
    fn types_that_need_an_answer_come_first_and_begin_without_a_check() {
        let edits = vec![
            labeled(text(0, "a", 0, [0, 1], "x"), "Names", false),
            text(1, "b", 0, [0, 1], "x"),
            labeled(text(2, "a", 0, [2, 3], "y"), "Strings", true),
        ];
        let mut model = model(edits, &[("a", "one"), ("b", "one")]);
        let titles: Vec<_> = (model.categories.iter())
            .map(|category| Model::title(&category.label).to_owned())
            .collect();
        assert_eq!(titles, ["Strings", "Names", "Other"]);
        assert_eq!(model.accepted(), [0, 1]);
        assert!(!model.is_checked(Row::Category(0)));
        // In its own type only the unchecked change counts.
        assert!(!model.is_checked(Row::File(Some(0), 0)));
        assert!(model.is_checked(Row::File(Some(1), 0)));
        assert!(model.is_checked(Row::File(None, 0)));
        model.toggle(Row::Category(0));
        assert_eq!(model.accepted(), [0, 1, 2]);
        assert_eq!(all(&model, false).len(), 9);
        let closed = model.rows(false, |_| false);
        assert_eq!(closed, [0, 1, 2].map(Row::Category));
    }

    #[test]
    fn a_text_waits_for_the_file_of_another_type() {
        let edits = vec![
            labeled(on_file(0, "delete", "a", None), "Files", false),
            labeled(text(1, "a", 0, [0, 1], "x"), "Names", false),
        ];
        let mut model = model(edits, &[("a", "one")]);
        let (files, names) = (Row::File(Some(0), 0), Row::File(Some(1), 0));
        assert_eq!(model.operation(Some(1), 0), None);
        assert_eq!(model.texts(0), ("one".into(), String::new()));
        model.toggle(files);
        assert!(!model.any_checked());
        assert!(model.is_disabled(names) && model.is_disabled(Row::Text(Some(1), 0, 1)));
        model.toggle(names);
        assert!(!model.any_checked());
        model.toggle(files);
        assert_eq!(model.accepted(), [0, 1]);
        assert!(!model.is_disabled(names));
    }

    #[test]
    fn an_unchecked_new_name_leaves_the_text_alone_from_the_start() {
        let edits = vec![
            text(0, "old", 0, [0, 0], "a"),
            labeled(on_file(1, "rename", "old", Some("new")), "Files", true),
        ];
        assert!(!model(edits, &[("old", "one")]).any_checked());
    }

    #[test]
    fn a_line_shows_what_goes_and_what_comes_with_the_text_around_it() {
        let line = "    let 😀 = some_function_with_a_long_name(argument) + first;";
        let start = "    let 😀 = some_function_with_a_long_name(argument) + ".encode_utf16();
        let start = start.count();
        let edit = text(0, "a", 1, [start, start + 5], "second\nthird");
        let model = model(vec![edit], &[("a", &format!("top\n{line}\nend"))]);
        assert_eq!(
            model.snippet(0, 0),
            Snippet {
                prefix: "some_function_with_a_long_name(argument) + ".into(),
                removed: "first".into(),
                inserted: "second⏎third".into(),
                suffix: ";".into(),
            }
        );
    }

    #[test]
    fn a_change_is_found_in_the_new_text() {
        let mut long = text(0, "a", 0, [0, 0], "1\n2\n");
        let mut gone = text(1, "a", 1, [0, 0], "");
        gone.end = Pos {
            line: 2,
            character: 0,
        };
        long.index = 7;
        let last = text(2, "a", 3, [0, 1], "x");
        let mut model = model(vec![long, gone, last], &[("a", "a\nb\nc\nd")]);
        assert_eq!(model.texts(0).1, "1\n2\na\nc\nx");
        assert_eq!(model.line_after(0, 2), 4);
        model.toggle(Row::Text(None, 0, 0));
        assert_eq!(model.line_after(0, 2), 2);
    }

    #[test]
    fn a_new_file_shows_its_contents_and_changes() {
        let mut create = on_file(0, "create", "new", None);
        create.text = "made\n".into();
        let mut model = model(vec![create, text(1, "new", 0, [0, 2], "top\nma")], &[]);
        assert_eq!(model.operation(None, 0), Some(Kind::Create));
        assert_eq!(model.snippet(0, 1).removed, "ma");
        assert_eq!(model.texts(0), (String::new(), "top\nmade\n".into()));
        model.toggle(Row::File(None, 0));
        assert_eq!(model.texts(0), Default::default());
    }
}
