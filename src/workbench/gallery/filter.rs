use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::workbench) enum ExtensionFilter {
    Installed,
    Enabled,
    Disabled,
    Recommended,
    Help,
}

impl ExtensionFilter {
    pub(in crate::workbench) const CHOICES: [(Self, &'static str); 4] = [
        (Self::Installed, "@installed"),
        (Self::Enabled, "@enabled"),
        (Self::Disabled, "@disabled"),
        (Self::Recommended, "@recommended"),
    ];

    pub(in crate::workbench) fn label(self) -> &'static str {
        match self {
            Self::Installed => "INSTALLED FOR WORKSPACE",
            Self::Enabled => "ENABLED",
            Self::Disabled => "DISABLED",
            Self::Recommended => "RECOMMENDED",
            Self::Help => "LOCAL FILTERS",
        }
    }

    // A partial or unknown filter stays local even if typing pauses past
    // the debounce. @id: explicitly requests a registry lookup.
    pub(in crate::workbench) fn parse(term: &str) -> Option<(Self, &str)> {
        let term = term.trim();
        if !term.starts_with('@') || term.starts_with("@id:") {
            return None;
        }
        let (tag, query) = term.split_once(char::is_whitespace).unwrap_or((term, ""));
        let filter = Self::CHOICES
            .iter()
            .find(|(_, name)| tag.eq_ignore_ascii_case(name))
            .map(|(filter, _)| *filter)
            .unwrap_or(Self::Help);
        Some((filter, query.trim()))
    }
}

fn matches_terms(id: &str, name: &str, terms: &str) -> bool {
    if terms.is_empty() {
        return true;
    }
    let id = id.to_ascii_lowercase();
    let name = name.to_lowercase();
    terms
        .split_whitespace()
        .all(|word| id.contains(word) || name.contains(word))
}

impl Workbench {
    pub(in crate::workbench) fn filtered_extensions(
        &self,
        filter: ExtensionFilter,
        query: &str,
    ) -> Vec<&str> {
        let terms = query.to_lowercase();
        let ids: Vec<&str> = match filter {
            ExtensionFilter::Installed => self
                .installed
                .iter()
                .filter_map(|path| path.file_stem()?.to_str())
                .collect(),
            ExtensionFilter::Enabled => self.extensions.iter().map(|ext| ext.id.as_str()).collect(),
            ExtensionFilter::Disabled => self
                .installed
                .iter()
                .filter_map(|path| path.file_stem()?.to_str())
                .filter(|id| self.disabled_reason(id).is_some())
                .chain(
                    self.gallery
                        .inactive
                        .iter()
                        .filter(|ext| !self.is_installed(&ext.id))
                        .map(|ext| ext.id.as_str()),
                )
                .collect(),
            ExtensionFilter::Recommended => return self.recommended_extensions(&terms),
            ExtensionFilter::Help => return vec![],
        };
        ids.into_iter()
            .filter(|id| {
                terms.is_empty()
                    || matches_terms(id, self.local_info(id).map_or("", |ext| &ext.name), &terms)
            })
            .collect()
    }

    pub(super) fn preview_first_extension(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let term = self.gallery.term(cx);
        if let Some((filter, query)) = ExtensionFilter::parse(&term) {
            let Some(id) = self
                .filtered_extensions(filter, query)
                .first()
                .map(|id| id.to_string())
            else {
                return;
            };
            if filter == ExtensionFilter::Recommended {
                if self.trust.trusted {
                    self.lookup_extension(&id, window, cx);
                }
            } else {
                self.preview_local(&id, window, cx);
            }
        } else if let Some(item) = self.gallery.results.first().cloned() {
            self.preview_listing(item, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_search_keeps_prefixes_and_unrecognized_filters_off_the_network() {
        for term in [
            "@",
            "@inst",
            "@insTAllEd",
            " @disabled foo ",
            "@other company.project",
            "@id",
        ] {
            assert!(ExtensionFilter::parse(term).is_some());
        }
        for term in [
            "",
            "rust",
            "publisher.name",
            "@id:publisher.name",
            "https://marketplace.visualstudio.com/items?itemName=p.x",
        ] {
            assert_eq!(ExtensionFilter::parse(term), None);
        }
        assert_eq!(
            ExtensionFilter::parse(" @ENABLED   tools repo "),
            Some((ExtensionFilter::Enabled, "tools repo"))
        );
        assert_eq!(
            ExtensionFilter::parse("@installedMore"),
            Some((ExtensionFilter::Help, ""))
        );
    }

    #[test]
    fn match_all_words_across_publisher_identifier_and_display_name() {
        assert!(matches_terms("Pub.git", "Review Tools", "review pub tools"));
        assert!(matches_terms("Pub.git", "工具", "git 工具"));
        assert!(!matches_terms("Pub.git", "Review Tools", "git other"));
    }
}
