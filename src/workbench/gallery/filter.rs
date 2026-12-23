//! Lists of extensions on this computer.
use super::query::{Filter, Query, Sort, Source};
use super::*;

/// A title and the IDs below it.
pub(in crate::workbench) type Section<'a> = (&'static str, Vec<&'a str>);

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
            Filter::Installed => self.is_installed(id),
            Filter::Outdated => self.newer_version(id).is_some(),
            Filter::RecentlyUpdated => self.recently_updated(id),
            Filter::Updates => self.newer_version(id).is_some() || self.recently_updated(id),
            Filter::Disabled => self.disabled_reason(id).is_some(),
            Filter::Enabled => {
                self.is_loaded(id) || self.is_builtin(id) && !self.explicitly_disabled(id)
            }
            // Nothing of an extension runs in Restricted Mode.
            Filter::Unsupported | Filter::Builtin => true,
        }
    }

    pub(in crate::workbench) fn filtered_extensions(&self, query: &Query) -> Vec<&str> {
        let terms = query.text.to_lowercase();
        if query.source() == Source::Recommended {
            return self.recommended_extensions(&terms);
        }
        let mut filters = query.filters.as_slice();
        if filters.is_empty() {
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
            let off = filters.contains(&Filter::Disabled);
            let builtins = self.gallery.builtins.iter().filter(|_| off);
            let packages = self.installed.iter();
            packages
                .filter_map(|path| path.file_stem()?.to_str())
                .chain(session.filter(|id| !self.is_installed(id)))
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
        } else if query.sort.is_none() && filters[0] == Filter::Installed {
            // What needs attention comes first, then what runs.
            ids.sort_by_cached_key(|id| {
                let current = self.newer_version(id).is_none();
                (current, !self.is_loaded(id), name(id))
            });
        } else {
            ids.sort_by_cached_key(|id| name(id));
        }
        ids
    }

    /// The lists that a local query shows.
    pub(in crate::workbench) fn extension_sections(&self, query: &Query) -> Vec<Section<'_>> {
        let first = query.filters.first().copied();
        if query.source() == Source::Local && first == Some(Filter::Updates) {
            let part = |filter| {
                let mut query = query.clone();
                query.filters[0] = filter;
                self.filtered_extensions(&query)
            };
            let mut sections = vec![("AVAILABLE UPDATES", part(Filter::Outdated))];
            let recent = part(Filter::RecentlyUpdated);
            if !recent.is_empty() {
                sections.push(("RECENTLY UPDATED", recent));
            }
            return sections;
        }
        let title = match first {
            _ if query.source() == Source::Recommended => "RECOMMENDED",
            None | Some(Filter::Installed) if self.gallery.profile.name().is_some() => {
                "INSTALLED IN PROFILE"
            }
            None | Some(Filter::Installed) => "INSTALLED FOR WORKSPACE",
            Some(Filter::Outdated | Filter::Updates) => "AVAILABLE UPDATES",
            Some(Filter::RecentlyUpdated) => "RECENTLY UPDATED",
            Some(Filter::Disabled) => "DISABLED",
            Some(Filter::Enabled) => "ENABLED",
            Some(Filter::Unsupported) => "DISABLED IN RESTRICTED MODE",
            Some(Filter::Builtin) => "BUILT-IN",
        };
        vec![(title, self.filtered_extensions(query))]
    }

    /// Enter in the search field. While filters are suggested it takes one.
    pub(super) fn enter_extension_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gallery.suggest.is_some() {
            return self.accept_filter(None, window, cx);
        }
        let query = Query::parse(&self.gallery.term(cx));
        match query.source() {
            Source::Help => {}
            Source::Registry => {
                if let Some(item) = self.gallery.results.first().cloned() {
                    self.preview_listing(item, window, cx);
                }
            }
            source => {
                let sections = self.extension_sections(&query);
                let first = sections.iter().find_map(|(_, ids)| ids.first());
                let Some(id) = first.map(|id| (*id).to_owned()) else {
                    return;
                };
                if source == Source::Local {
                    self.preview_local(&id, window, cx);
                } else if self.trust.trusted {
                    self.lookup_extension(&id, window, cx);
                }
            }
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
