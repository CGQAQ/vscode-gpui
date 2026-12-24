//! The message about updates that wait for a restart of the extensions.
use super::*;

const LISTED: usize = 4;

/// Names and versions, without letting many of them fill the window.
fn text(updates: &[(String, String, String)]) -> String {
    let count = match updates.len() {
        1 => "An update is".to_owned(),
        count => format!("{count} updates are"),
    };
    let rows = updates.iter().take(LISTED);
    let rows: Vec<_> = rows.map(|(id, _, new)| format!("{id} {new}")).collect();
    let more = match updates.len().saturating_sub(LISTED) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!(
        "{count} ready. Restart the extensions to use {}{more}. This closes their panels and terminals.",
        rows.join(", ")
    )
}

impl Workbench {
    pub(in crate::workbench) fn ready_notice(&self) -> Option<String> {
        let updates = self.ready_updates();
        let quiet = self.gallery.auto.closed || self.restarts_itself();
        (!updates.is_empty() && !quiet).then(|| text(&updates))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_names_a_few_updates() {
        let update = |at: usize| (format!("a.b{at}"), "1.0.0".to_owned(), format!("{at}.0.0"));
        let one = text(&[update(2)]);
        assert!(one.starts_with("An update is ready."), "{one}");
        assert!(one.contains("to use a.b2 2.0.0. "), "{one}");
        let many = text(&(1..8).map(update).collect::<Vec<_>>());
        assert!(many.starts_with("7 updates are ready."), "{many}");
        assert!(many.contains("a.b4 4.0.0 and 3 more. "), "{many}");
        assert!(!many.contains("a.b5"), "{many}");
    }
}
