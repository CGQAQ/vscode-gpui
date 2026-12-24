//! The text that apps on macOS search for together. Other systems have none.
use super::*;

/// A longer text is not one that somebody searched for.
#[cfg(any(test, target_os = "macos"))]
const MOST_SHARED: usize = 4_096;

impl Finder {
    /// What another app searched for last.
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub(super) fn shared(&self, cx: &App) -> Option<String> {
        #[cfg(target_os = "macos")]
        if self.rules.shares {
            let text = cx.read_from_find_pasteboard()?.text()?;
            return usable(&text, &self.text).then_some(text);
        }
        None
    }

    /// Other apps can search for this text now.
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub(super) fn share(&self, cx: &App) {
        #[cfg(target_os = "macos")]
        if self.rules.shares && usable(&self.text, "") {
            cx.write_to_find_pasteboard(gpui::ClipboardItem::new_string(self.text.clone()));
        }
    }

    /// Somebody can have searched in another app before the window is active.
    pub(super) fn follow_apps(w: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(target_os = "macos") {
            return;
        }
        cx.observe_window_activation(w, |finder, w, cx| {
            if !finder.visible || !w.is_window_active() {
                return;
            }
            if let Some(text) = finder.shared(cx) {
                finder.set_query(text, w, cx);
                finder.research(false, cx);
            }
        })
        .detach();
    }
}

#[cfg(any(test, target_os = "macos"))]
fn usable(text: &str, known: &str) -> bool {
    (1..=MOST_SHARED).contains(&text.len()) && text != known
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_and_short_text_replaces_the_one_in_the_box() {
        assert!(usable("word", ""));
        assert!(!usable("word", "word"));
        assert!(!usable("", "word"));
        assert!(usable(&"a".repeat(MOST_SHARED), ""));
        assert!(!usable(&"a".repeat(MOST_SHARED + 1), ""));
    }
}
