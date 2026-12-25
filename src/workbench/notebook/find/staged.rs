//! Searches for the examples from VS Code, without the fields of the box.
use super::*;
use crate::document::Pos;
use gpui_kit::component::input::Rope;

impl Workbench {
    /// Look for something else in the texts of the cells.
    pub(in crate::workbench) fn staged_search(
        &mut self,
        query: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.book().unwrap().finds() {
            self.find_in_notebook(run::SHOW, w, cx);
        }
        let book = self.book().unwrap();
        let cells = book.selection.indices().into_iter();
        let cells = cells.map(|index| book.cells[index].handle).collect();
        self.change_find(cx, |find| {
            if let Some(text) = query["text"].as_str() {
                find.text = text.into();
            }
            let options = &mut find.options;
            for (name, option) in [
                ("case", &mut options.case),
                ("word", &mut options.word),
                ("regex", &mut options.regex),
            ] {
                *option = query[name].as_bool().unwrap_or(*option);
            }
            find.filters = Filters {
                source: query["only"] != "code",
                code: query["only"] != "markup",
                formatted: false,
                outputs: false,
            };
            find.scope = (query["scope"] == true).then_some(Scope::Cells(cells));
        });
    }

    pub(in crate::workbench) fn staged_step(
        &mut self,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_find(back, w, cx);
    }
}

impl Notebook {
    /// How many matches there are, and the cell, lines and columns of the
    /// current one.
    pub(in crate::workbench) fn staged_match(&self) -> Value {
        let find = self.find.as_deref().unwrap();
        let mut found = json!({"count": find.hits.len()});
        if let Some(hit) = find.current() {
            let index = self.cells.iter().position(|cell| cell.handle == hit.cell);
            let index = index.unwrap();
            let text = Rope::from(self.cells[index].sent.as_ref());
            let [from, to] = [hit.range.start, hit.range.end].map(|at| Pos::at(&text, at));
            found["now"] = json!([index, from.line, from.character, to.line, to.character]);
        }
        found
    }
}
