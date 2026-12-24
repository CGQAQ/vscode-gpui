//! Extensions that wait for the user: those with an update, and those that
//! wait for a restart.
use super::*;

/// "1 requires update, 2 require restart"
fn words(updates: usize, restarts: usize) -> String {
    let updates = match updates {
        0 => None,
        1 => Some("1 requires update".to_owned()),
        _ => Some(format!("{updates} require update")),
    };
    let restarts = match restarts {
        0 => None,
        1 => Some("1 requires restart".to_owned()),
        _ => Some(format!("{restarts} require restart")),
    };
    let both = updates.into_iter().chain(restarts);
    both.map(|text| phrase(&text).into_owned())
        .collect::<Vec<_>>()
        .join(", ")
}

impl Workbench {
    /// Nobody has to update what is off.
    fn needs_update(&self, id: &str) -> bool {
        self.ready_version(id).is_none()
            && self.newer_version(id).is_some()
            && self.disabled_reason(id).is_none()
    }

    /// What the icon of the view counts, and what that number means. An update
    /// that comes by itself in some hours is not among them.
    pub(in crate::workbench) fn extension_badge(&self) -> (u64, String) {
        let ids = || {
            let all = self.installed.iter();
            all.filter_map(|path| path.file_stem()?.to_str())
        };
        let updates = ids().filter(|id| self.needs_update(id) && self.hours_to_wait(id).is_none());
        let updates = updates.count();
        let restarts = ids().filter(|id| self.ready_version(id).is_some());
        let restarts = restarts.count();
        ((updates + restarts) as u64, words(updates, restarts))
    }

    /// Where an installed extension stands in its list: what needs attention
    /// comes first, then what runs. Language packs count as running.
    pub(super) fn installed_place(&self, id: &str) -> (u8, bool) {
        let group = if self.is_deprecated(id) {
            0
        } else if self.needs_update(id) {
            1
        } else if self.ready_version(id).is_some() {
            2
        } else {
            3
        };
        let runs = self.is_loaded(id) || self.contributes(id, "localizations");
        (group, !runs)
    }

    fn contributes(&self, id: &str, point: &str) -> bool {
        let info = self.local_info(id);
        info.is_some_and(|ext| ext.contributes.iter().any(|own| own == point))
    }

    /// Whether the page of an extension would have this table.
    pub(super) fn adds(&self, id: &str, table: &str) -> bool {
        self.contributes(id, table)
            || table == "themes"
                && ["iconThemes", "productIconThemes"]
                    .iter()
                    .any(|kind| self.contributes(id, kind))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_says_what_it_counts() {
        assert_eq!(words(1, 0), "1 requires update");
        assert_eq!(words(3, 0), "3 require update");
        assert_eq!(words(0, 1), "1 requires restart");
        assert_eq!(words(2, 4), "2 require update, 4 require restart");
        assert_eq!(words(0, 0), "");
    }
}
