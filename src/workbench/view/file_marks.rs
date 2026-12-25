//! Letters, dots and colors beside the names of files in lists.
use super::*;
use crate::workbench::file_decorations::Face;

/// The lists that show files. Some of them have settings for this.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::workbench) enum In {
    /// The Explorer, and the lists that follow its settings in VS Code: Open
    /// Editors, breadcrumbs, views of extensions and the Timeline.
    Explorer,
    Tabs,
    Search,
    /// Changes of Git. Its letter has a place of its own in these rows.
    Changes,
    /// Changes of an extension that has no pictures for them.
    Provided,
    /// Refactor Preview, where only the names change their color.
    Preview,
}

impl In {
    fn surface(self, cx: &gpui::App) -> u32 {
        let colors = theme::palette(cx);
        if self == Self::Tabs {
            colors.tab
        } else {
            colors.sidebar
        }
    }
}

impl Workbench {
    /// Whether a list colors the names, and whether it shows letters.
    fn shows_marks(&self, place: In, path: &Path) -> [bool; 2] {
        let place = match place {
            In::Explorer => "explorer",
            In::Tabs => "workbench.editor",
            In::Search => "search",
            In::Changes | In::Provided => return [false, true],
            In::Preview => return [true, false],
        };
        let on = |kind| {
            let key = format!("{place}.decorations.{kind}");
            self.settings.at(Some(path), &key, "") != false
        };
        [on("colors"), on("badges")]
    }

    /// Add the marks of a file to its row. A row that is `held` by the
    /// keyboard keeps the color of the selection.
    pub(in crate::workbench) fn mark_file(
        &self,
        row: Stateful<Div>,
        path: &Path,
        (place, held): (In, bool),
        cx: &gpui::App,
    ) -> Stateful<Div> {
        self.file_decorations.draws(path);
        let face = self.file_face(path);
        if face.is_empty() {
            return row;
        }
        let color = face.color(place.surface(cx), cx).filter(|_| !held);
        let [colors, badges] = self.shows_marks(place, path);
        let row = match color {
            Some(color) if colors => row.text_color(rgb(color)),
            _ => row,
        };
        row.children(self.file_badge(&face, place, color, cx).filter(|_| badges))
    }

    fn file_badge(
        &self,
        face: &Face,
        place: In,
        color: Option<u32>,
        cx: &gpui::App,
    ) -> Option<Div> {
        if face.inside() {
            let color = color.unwrap_or(theme::palette(cx).dim);
            let dot = (self.product_icons).get("circle-filled", icons::CIRCLE_FILLED);
            let dot = icon(dot, 14., color);
            return Some(div().flex_shrink_0().opacity(0.4).child(dot));
        }
        let mut letters = face.letters(place != In::Changes).join(", ");
        if letters.is_empty() {
            return None;
        }
        if place == In::Changes {
            letters.push(',');
        }
        Some(
            div()
                .flex_shrink_0()
                .max_w(px(58.))
                .truncate()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .when_some(color, |s, color| s.text_color(rgb(color)))
                .child(letters),
        )
    }

    /// The path of a file, and what its marks say.
    pub(in crate::workbench) fn path_tip(&self, path: &Path) -> String {
        self.tip_with_marks(workspace::full_label(path), path)
    }

    pub(in crate::workbench) fn tip_with_marks(&self, tip: String, path: &Path) -> String {
        let mut parts = vec![tip];
        parts.extend(self.file_face(path).words());
        parts.join(" • ")
    }
}
