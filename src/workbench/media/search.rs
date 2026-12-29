//! Look for text in a PDF file. The list below the input is for the next and
//! the previous match, and stays open.
use super::{Kind, Player};
use crate::workbench::locale::say;
use crate::workbench::*;
use gpui::WeakEntity;

pub(in crate::workbench) const FIND: &str = "pdfPreview.find";
pub(in crate::workbench) const NEXT: &str = "pdfPreview.findNext";
pub(in crate::workbench) const PREVIOUS: &str = "pdfPreview.findPrevious";
pub(in crate::workbench) const SAVE_AS: &str = "pdfPreview.saveAs";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    id.starts_with("pdfPreview.")
}

pub(in crate::workbench) struct Menu {
    player: WeakEntity<Player>,
    /// What the page looks for.
    asked: String,
}

impl Menu {
    pub const TITLE: &str = "Find in PDF";

    pub fn stop(&self, cx: &mut gpui::App) {
        let _ = (self.player).update(cx, |player, cx| player.stop_find(cx));
    }

    pub fn message(&self, cx: &gpui::App) -> &'static str {
        let player = self.player.upgrade();
        let found = player.is_some_and(|player| player.read(cx).found().is_some());
        match (self.asked.is_empty(), found) {
            (true, _) => "Type text to find it in the PDF file",
            (_, true) => say("No results"),
            _ => "Searching…",
        }
    }
}

/// The rows for the current match and the number of matches. WebKit doesn't
/// know the number.
fn rows((current, total): (i32, i32)) -> Vec<Choice> {
    let row = |index, title: &str, detail| Choice {
        index,
        title: title.to_owned(),
        detail,
        ..Default::default()
    };
    if total < 1 {
        return vec![];
    }
    vec![
        row(
            0,
            "Next Match",
            match current < 0 {
                true => String::new(),
                false => format!("{current} of {total}"),
            },
        ),
        row(1, "Previous Match", String::new()),
    ]
}

impl Workbench {
    fn active_pdf(&self, cx: &gpui::App) -> Option<Entity<Player>> {
        match self.tabs.get(self.active)? {
            tab @ Tab::Image(page) if page.kind == Kind::Pdf => tab.player(cx).cloned(),
            _ => None,
        }
    }

    /// The command palette lists these for a PDF file.
    pub(in crate::workbench) fn pdf_command_listed(&self, id: &str, cx: &gpui::App) -> bool {
        // A browser without a window has no search for its documents.
        let finds = cfg!(target_os = "macos") || cfg!(windows) && !crate::webview::shows_files();
        !handles(id) || self.active_pdf(cx).is_some() && (finds || id == SAVE_AS)
    }

    pub(in crate::workbench) fn pdf_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(player) = self
            .active_pdf(cx)
            .filter(|_| self.pdf_command_listed(id, cx))
        else {
            return;
        };
        let text = self.media.query.clone();
        match id {
            SAVE_AS => self.prompt_image_copy(w, cx),
            NEXT | PREVIOUS if !text.is_empty() => {
                self.find_in_pdf(&player, &text, Some(id == PREVIOUS), cx)
            }
            FIND | NEXT | PREVIOUS => {
                let menu = Menu {
                    player: player.downgrade(),
                    asked: String::new(),
                };
                self.pick_with_query(Picker::Pdf(menu), &text, w, cx);
            }
            _ => {}
        }
    }

    fn find_in_pdf(
        &mut self,
        player: &Entity<Player>,
        text: &str,
        back: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let done = player.update(cx, |player, cx| player.find(text, back, cx));
        if let Err(error) = done {
            let text = format!("The PDF viewer of this system can't find text. {error}");
            self.message("error", text, cx);
        }
    }

    /// Pass on what someone typed, and show the matches so far.
    pub(in crate::workbench) fn filter_pdf(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Picker::Pdf(menu)) = &mut self.picker else {
            return false;
        };
        let text = self.query.read(cx).value().to_string();
        let changed = text != menu.asked;
        if let Some(player) = menu.player.upgrade() {
            if changed {
                menu.asked.clone_from(&text);
                self.media.query.clone_from(&text);
                self.find_in_pdf(&player, &text, None, cx);
            }
            self.choices = player.read(cx).found().map(rows).unwrap_or_default();
        }
        if changed || self.selected >= self.choices.len() {
            self.selected = 0;
        }
        cx.notify();
        true
    }

    pub(in crate::workbench) fn choose_pdf_match(
        &mut self,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Picker::Pdf(menu)) = &self.picker else {
            return false;
        };
        let (player, text) = (menu.player.upgrade(), menu.asked.clone());
        if let Some(player) = player {
            self.selected = ix;
            // Without a match, look again. The file can be another one by now.
            let back = self.choices.get(ix).map(|row| row.index == 1);
            self.find_in_pdf(&player, &text, back, cx);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_are_counted_and_have_two_ways() {
        let shown = rows((2, 3)).into_iter().map(|row| (row.title, row.detail));
        let expected = [("Next Match", "2 of 3"), ("Previous Match", "")];
        assert!(shown.eq(expected.map(|(title, detail)| (title.into(), detail.into()))));
        assert!(rows((0, 0)).is_empty());
        assert_eq!((rows((-1, 1)).len(), &*rows((-1, 1))[0].detail), (2, ""));
    }

    #[test]
    fn only_the_commands_of_pdf_files_are_handled() {
        assert!([FIND, NEXT, PREVIOUS, SAVE_AS].into_iter().all(handles));
        assert!(!handles("imagePreview.zoomIn"));
    }
}
