//! Buttons of extensions over the texts of a comparison. Each side has its own.
use super::*;

impl Side {
    /// What the extension host calls it.
    fn name(self) -> &'static str {
        match self {
            Self::Old => "original",
            Self::New => "modified",
        }
    }
}

/// A side of a comparison for extensions.
pub(in crate::workbench) struct Shown<'a> {
    pub name: &'static str,
    /// The address of its text.
    pub text: &'a str,
    pub has_cursor: bool,
}

/// How the place of a side is called in its tab. Only a list has files.
pub(in crate::workbench) fn part(file: &str, side: &str) -> String {
    format!("{file} {side}").trim_start().to_owned()
}

impl DiffEditor {
    fn sides(&self) -> impl Iterator<Item = Side> {
        let is_split = self.state.layout() == Layout::Split;
        let is_ready = !self.is_waiting() && self.cells.is_none();
        let sides = Side::BOTH.into_iter();
        sides.filter(move |side| is_ready && (is_split || *side == Side::New))
    }

    /// The sides that have a part of the screen of their own.
    pub(in crate::workbench) fn shown_sides(&self) -> impl Iterator<Item = Shown<'_>> {
        self.sides().map(|side| Shown {
            name: side.name(),
            text: match side {
                Side::Old => &self.original,
                Side::New => &self.modified,
            },
            has_cursor: self.state.side.get() == side,
        })
    }

    /// `tab` and `file` say where the comparison is.
    pub(super) fn button_layer(
        &self,
        app: &Workbench,
        (tab, file): (&str, &str),
        cx: &mut Context<Workbench>,
    ) -> Vec<gpui::Stateful<Div>> {
        let start = self.state.origin.get().x;
        let layers = self.sides().filter_map(|side| {
            let area = self.state.area(side);
            let buttons = app.buttons_in(tab, &part(file, side.name()));
            // The original has no scroll bar.
            let right = if side == Side::Old { 14. } else { 28. };
            let tools = app.corner_tools(buttons, [right, 18.], cx)?;
            let frame = div().id(side.name()).absolute().top_0().bottom_0();
            let frame = frame.left(area.left() - start).w(area.size.width);
            Some(frame.child(tools))
        });
        layers.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_has_a_place_for_each_side_of_each_file() {
        assert_eq!(part("", Side::Old.name()), "original");
        assert_eq!(part("file:///a.txt", "modified"), "file:///a.txt modified");
    }
}
