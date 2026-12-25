//! What a screen reader hears after a search for extensions: how many are in
//! which section.
use super::{query::Source, *};

/// VS Code waits as long after the last key.
const PAUSE: Duration = Duration::from_millis(500);

fn sentence(count: usize, section: &str) -> Option<String> {
    let section = say(section);
    match count {
        0 => None,
        1 => Some(format!("1 extension found in the {section} section.")),
        _ => Some(format!(
            "{count} extensions found in the {section} section."
        )),
    }
}

impl Workbench {
    /// Tell it once the user stops typing. Another search starts over.
    pub(super) fn tell_found_later(&mut self, cx: &mut Context<Self>) {
        self.gallery.found = self.reader_optimized().then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                let _ = this.update(cx, |app, cx| app.tell_found(cx));
            })
        });
    }

    pub(super) fn tell_found(&mut self, cx: &mut Context<Self>) {
        self.gallery.found = None;
        if self.gallery.asked.source() == Source::Help {
            return;
        }
        for shelf in self.extension_shelves() {
            if let Some(text) = sentence(self.shelf_ids(shelf).len(), &self.shelf_title(shelf)) {
                self.announce(phrase(&text).into_owned(), cx);
            }
        }
    }
}

#[cfg(feature = "smoke")]
impl Gallery {
    pub fn found_was_told(&self) -> bool {
        self.found.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_without_extensions_says_nothing() {
        assert_eq!(sentence(0, "Installed"), None);
        let one = sentence(1, "Installed").unwrap();
        assert_eq!(one, "1 extension found in the Installed section.");
        let more = sentence(12, "Features").unwrap();
        assert_eq!(more, "12 extensions found in the Features section.");
    }
}
