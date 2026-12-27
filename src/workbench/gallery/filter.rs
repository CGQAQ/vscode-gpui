//! Lists of extensions on this computer.
use super::query::{Filter, Query, Sort, Source};
use super::*;

fn matches_terms(texts: &[&str], terms: &str) -> bool {
    let texts = texts.iter().map(|text| text.to_lowercase());
    let texts = texts.collect::<Vec<_>>();
    terms
        .split_whitespace()
        .all(|word| texts.iter().any(|text| text.contains(word)))
}

impl Workbench {
    fn passes(&self, id: &str, filter: Filter) -> bool {
        match filter {
            Filter::Installed => self.is_anywhere(id),
            Filter::Outdated => self.newer_version(id).is_some(),
            Filter::RecentlyUpdated => self.recently_updated(id),
            Filter::Deprecated => self.is_anywhere(id) && self.is_deprecated(id),
            Filter::Restart => self.ready_version(id).is_some(),
            Filter::Updates => self.newer_version(id).is_some() || self.recently_updated(id),
            Filter::Disabled => self.disabled_reason(id).is_some(),
            Filter::Enabled => {
                self.is_loaded(id) || self.is_builtin(id) && self.disabled_reason(id).is_none()
            }
            Filter::Builtin => true,
            limit => self.limited(id, limit),
        }
    }

    pub(in crate::workbench) fn filtered_extensions(&self, query: &Query) -> Vec<&str> {
        let terms = query.text.to_lowercase();
        if query.source() == Source::Recommended {
            return self.recommended_extensions(&terms);
        }
        let mut filters = query.filters.as_slice();
        // What adds something can also belong to the editor.
        let all = filters.is_empty() && query.adds.is_some();
        if filters.is_empty() && !all {
            // Only an order was typed.
            filters = &[Filter::Installed];
        }
        let mut ids: Vec<&str> = if filters.contains(&Filter::Builtin) {
            let builtins = self.gallery.builtins.iter();
            builtins.map(|ext| ext.id.as_str()).collect()
        } else {
            let loaded = self.extensions.iter().chain(&self.gallery.inactive);
            let session = loaded.map(|ext| ext.id.as_str());
            // The ones that belong to the editor are only listed when they are off.
            let off = all || filters.contains(&Filter::Disabled);
            let builtins = self.gallery.builtins.iter().filter(|_| off);
            let packages = self.installed.iter();
            // They also stay in the list while the extensions start again.
            let known = |id: &str| self.is_installed(id) || self.local_info(id).is_some();
            let far = self.far_packages().map(|(id, ..)| id);
            packages
                .filter_map(|path| path.file_stem()?.to_str())
                .chain(session.filter(|id| !self.is_installed(id)))
                .chain(far.filter(|id| !known(id)))
                .chain(builtins.map(|ext| ext.id.as_str()))
                .collect()
        };
        ids.retain(|id| {
            let info = self.local_info(id);
            let about = if filters.contains(&Filter::Installed) {
                info.map_or("", |ext| &ext.description)
            } else {
                ""
            };
            filters.iter().all(|filter| self.passes(id, *filter))
                && query.adds.is_none_or(|point| self.adds(id, point))
                && query.category(info.map_or(&[], |ext| &ext.categories))
                && matches_terms(&[id, info.map_or("", |ext| &ext.name), about], &terms)
        });
        let name = |id: &str| {
            self.local_info(id)
                .map_or_else(|| id.to_lowercase(), |ext| ext.name.to_lowercase())
        };
        let by_date =
            query.sort == Some(Sort::UpdateDate) || filters.contains(&Filter::RecentlyUpdated);
        if by_date {
            ids.sort_by_cached_key(|id| (std::cmp::Reverse(self.package_date(id)), name(id)));
        } else if query.sort.is_none() && filters.first() == Some(&Filter::Installed) {
            ids.sort_by_cached_key(|id| (self.installed_place(id), name(id)));
        } else {
            ids.sort_by_cached_key(|id| name(id));
        }
        ids
    }

    /// Enter in the search field. While filters are suggested it takes one.
    pub(super) fn enter_extension_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gallery.suggest.is_some() {
            return self.accept_filter(None, window, cx);
        }
        let row = self.extension_shelves().into_iter().find_map(|shelf| {
            let first = self.shelf_ids(shelf).first().map(|id| (*id).to_owned());
            first.map(|id| (shelf, id))
        });
        if let Some((shelf, id)) = row.filter(|_| !self.gallery.asked.is_plain()) {
            self.open_shelf_row(shelf, &id, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_all_words_across_publisher_identifier_and_display_name() {
        assert!(matches_terms(
            &["Pub.git", "Review Tools"],
            "review pub tools"
        ));
        assert!(matches_terms(&["Pub.git", "工具"], "git 工具"));
        assert!(matches_terms(&["Pub.git", "", "Shows Blame"], "blame"));
        assert!(!matches_terms(&["Pub.git", "Review Tools"], "git other"));
        assert!(matches_terms(&["Pub.git"], ""));
    }
}
