//! What the text of the search field asks for. The words are those of
//! VS Code. A filter that isn't finished never leaves this computer.
use crate::{
    installed::features::TABLES,
    registry::search::{Search, Sort as Order},
};

/// The categories that an extension can name, as Code - OSS lists them.
pub const CATEGORIES: [&str; 20] = [
    "AI",
    "Azure",
    "Chat",
    "Data Science",
    "Debuggers",
    "Extension Packs",
    "Education",
    "Formatters",
    "Keymaps",
    "Language Packs",
    "Linters",
    "Machine Learning",
    "Notebooks",
    "Programming Languages",
    "SCM Providers",
    "Snippets",
    "Testing",
    "Themes",
    "Visualization",
    "Other",
];

/// Lists of what is on this computer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum Filter {
    Installed,
    Outdated,
    Updates,
    RecentlyUpdated,
    Deprecated,
    /// Extensions that wait for a restart. Here none ever does.
    Restart,
    Disabled,
    Enabled,
    /// Extensions that Restricted Mode turns off, or limits.
    Unsupported,
    Untrusted,
    UntrustedPartly,
    /// The same for workspaces without files on a disk.
    Virtual,
    VirtualPartly,
    Builtin,
}

impl Filter {
    fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "installed" => Self::Installed,
            "outdated" => Self::Outdated,
            "updates" => Self::Updates,
            "recentlyupdated" => Self::RecentlyUpdated,
            "deprecated" => Self::Deprecated,
            "restartrequired" => Self::Restart,
            "disabled" => Self::Disabled,
            "enabled" => Self::Enabled,
            "workspaceunsupported" => Self::Unsupported,
            "workspaceunsupported:untrusted" => Self::Untrusted,
            "workspaceunsupported:untrustedpartial" => Self::UntrustedPartly,
            "workspaceunsupported:virtual" => Self::Virtual,
            "workspaceunsupported:virtualpartial" => Self::VirtualPartly,
            "builtin" => Self::Builtin,
            _ => return None,
        })
    }

    /// Whether the manifests say who passes.
    pub fn is_limit(self) -> bool {
        matches!(
            self,
            Self::Unsupported
                | Self::Untrusted
                | Self::UntrustedPartly
                | Self::Virtual
                | Self::VirtualPartly
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sort {
    Installs,
    Rating,
    Name,
    PublishedDate,
    UpdateDate,
}

impl Sort {
    pub const ALL: [(Self, &str); 5] = [
        (Self::Installs, "installs"),
        (Self::Rating, "rating"),
        (Self::Name, "name"),
        (Self::PublishedDate, "publishedDate"),
        (Self::UpdateDate, "updateDate"),
    ];

    fn parse(name: &str) -> Option<Self> {
        let found = |(_, own): &&(Self, &str)| own.eq_ignore_ascii_case(name);
        Self::ALL.iter().find(found).map(|(sort, _)| *sort)
    }
}

/// Where the rows come from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Local,
    Recommended,
    Registry,
    /// The text names no filter yet. Show which there are.
    Help,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// In the order in which they decide the title of the list.
    pub filters: Vec<Filter>,
    /// What is left without the filters, in lower case for local lists.
    pub text: String,
    pub sort: Option<Sort>,
    included: Vec<String>,
    excluded: Vec<String>,
    ids: Vec<String>,
    tags: Vec<String>,
    recommended: bool,
    /// Only what the files of the workspace recommend.
    pub by_workspace: bool,
    popular: bool,
    published: bool,
    /// Only extensions that add this, such as "themes".
    pub adds: Option<&'static str>,
    unfinished: bool,
}

/// Words, where quotes keep blanks together.
fn words(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut from = None;
    let mut quoted = false;
    for (at, c) in text.char_indices() {
        if c == '"' {
            quoted = !quoted;
        }
        if c.is_whitespace() && !quoted {
            found.extend(from.take().map(|from| &text[from..at]));
        } else {
            from.get_or_insert(at);
        }
    }
    found.extend(from.map(|from| &text[from..]));
    found
}

/// The value after `name:`, with or without quotes.
fn value(word: &str) -> Option<String> {
    let (_, value) = word.split_once(':')?;
    let value = match value.strip_prefix('"') {
        Some(rest) => rest.strip_suffix('"')?,
        None => value,
    };
    (!value.trim().is_empty()).then(|| value.trim().to_owned())
}

impl Query {
    pub fn parse(term: &str) -> Self {
        let mut query = Self::default();
        let mut text = Vec::new();
        for word in words(term) {
            let low = word.to_lowercase();
            let name = low.trim_start_matches('-').trim_start_matches('@');
            if name.starts_with("category:") {
                match value(name) {
                    Some(category) if low.starts_with('-') => query.excluded.push(category),
                    Some(category) => query.included.push(category),
                    None => query.unfinished = true,
                }
            } else if name.starts_with("tag:") {
                match value(word) {
                    Some(tag) => query.tags.push(tag),
                    None => query.unfinished = true,
                }
            } else if name.starts_with("ext:") {
                // Packages carry this tag for every file name extension.
                match value(word) {
                    Some(ext) => {
                        let ext = ext.trim_start_matches('.').to_lowercase();
                        query.tags.push(format!("__ext_{ext}"));
                    }
                    None => query.unfinished = true,
                }
            } else if let Some(name) = low.strip_prefix('@') {
                if let Some(filter) = Filter::parse(name) {
                    query.filters.push(filter);
                } else if let Some(sort) = name.strip_prefix("sort:") {
                    // An order after the name, such as `-desc`, changes nothing.
                    query.sort = Sort::parse(sort.split('-').next().unwrap_or(sort));
                    query.unfinished |= query.sort.is_none();
                } else if let Some(point) = name.strip_prefix("contribute:") {
                    let mut tables = TABLES.iter().map(|(id, _)| *id);
                    query.adds = tables.find(|id| id.eq_ignore_ascii_case(point));
                    query.unfinished |= query.adds.is_none();
                } else if name.starts_with("id:") {
                    query.ids.push(word[4..].to_owned());
                } else {
                    match name {
                        "recommended" | "recommended:all" => query.recommended = true,
                        "recommended:workspace" => {
                            query.recommended = true;
                            query.by_workspace = true;
                        }
                        // Microsoft has lists for these. Open VSX has categories.
                        "recommended:keymaps" => {
                            query.included.push("keymaps".to_owned());
                            query.popular = true;
                        }
                        "recommended:languages" => {
                            query.included.push("programming languages".to_owned());
                            query.popular = true;
                        }
                        "popular" => query.popular = true,
                        "recentlypublished" => query.published = true,
                        _ => query.unfinished = true,
                    }
                }
            } else {
                text.push(word);
            }
        }
        query.filters.sort();
        query.filters.dedup();
        query.text = text.join(" ");
        query
    }

    pub fn source(&self) -> Source {
        let known = |name: &String| CATEGORIES.iter().any(|c| c.eq_ignore_ascii_case(name));
        let nothing = self.text.is_empty()
            && self.tags.is_empty()
            && self.included.is_empty()
            && self.excluded.is_empty()
            && !self.popular
            && !self.published;
        if self.unfinished {
            Source::Help
        } else if !self.ids.is_empty() {
            Source::Registry
        } else if !self.filters.is_empty() || self.adds.is_some() {
            Source::Local
        } else if self.recommended {
            Source::Recommended
        } else if nothing && self.sort.is_some() {
            // Only an order arranges what is installed.
            Source::Local
        } else if self.included.iter().chain(&self.excluded).all(known) {
            Source::Registry
        } else {
            Source::Help
        }
    }

    /// Whether nothing was typed, or only an order.
    pub fn is_plain(&self) -> bool {
        let sort = self.sort;
        *self
            == Self {
                sort,
                ..Self::default()
            }
    }

    /// Whether this filter and perhaps an order is all.
    pub fn is_only(&self, filter: Filter) -> bool {
        let sort = self.sort;
        let filters = vec![filter];
        *self
            == Self {
                filters,
                sort,
                ..Self::default()
            }
    }

    pub fn has(&self, filter: Filter) -> bool {
        self.filters.contains(&filter)
    }

    /// Whether an extension with these categories passes.
    pub fn category(&self, own: &[String]) -> bool {
        let any = |names: &[String]| {
            names.iter().any(|name| {
                own.iter().any(|own| own.eq_ignore_ascii_case(name))
                    || (own.is_empty() && name == "none")
            })
        };
        !any(&self.excluded) && (self.included.is_empty() || any(&self.included))
    }

    /// The request to the registry.
    pub fn search(&self) -> Search {
        let mut text = Vec::from([self.text.as_str()]);
        text.extend(self.tags.iter().map(String::as_str));
        text.retain(|part| !part.is_empty());
        let category = self.included.first().and_then(|name| {
            let mut known = CATEGORIES.iter();
            known.find(|c| c.eq_ignore_ascii_case(name))
        });
        Search {
            text: text.join(" "),
            category: category.map(|name| (*name).to_owned()),
            sort: match self.sort {
                Some(Sort::Installs) => Order::Downloads,
                Some(Sort::Rating) => Order::Rating,
                Some(Sort::PublishedDate) => Order::Date,
                Some(Sort::Name | Sort::UpdateDate) => Order::Relevance,
                None if self.popular => Order::Downloads,
                None if self.published => Order::Date,
                None => Order::Relevance,
            },
            ids: self.ids.clone(),
        }
    }

    /// What Open VSX can't do with this query.
    pub fn limits(&self) -> Option<&'static str> {
        if !self.ids.is_empty() {
            None
        } else if self.included.len() > 1 {
            Some("Open VSX searches one category at a time. Only the first one counts.")
        } else if !self.excluded.is_empty() {
            Some("Open VSX can't leave out a category.")
        } else {
            match self.sort? {
                Sort::Name => Some("Open VSX can't sort by name."),
                Sort::UpdateDate => Some("Only installed extensions have an update date."),
                _ => None,
            }
        }
    }
}

/// The same text with another order.
pub fn sorted(term: &str, name: &str) -> String {
    let mut words = words(term.trim());
    words.retain(|word| !word.to_lowercase().starts_with("@sort:"));
    let mut text = words.join(" ");
    if !text.is_empty() {
        text.push(' ');
    }
    text + "@sort:" + name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_extension_adds_is_a_filter_of_its_own() {
        let query = Query::parse("@contribute:VIEWSContainers  box");
        assert_eq!(query.adds, Some("viewsContainers"));
        assert_eq!(
            (query.source(), query.text.as_str()),
            (Source::Local, "box")
        );
        assert!(!query.is_plain() && query.filters.is_empty());
    }

    #[test]
    fn unfinished_and_unknown_filters_stay_on_this_computer() {
        for term in [
            "@",
            "@inst",
            "@installedMore",
            "@other company.project",
            "@id",
            "rust @pop",
            "@sort:",
            "@sort:inst",
            "@sort:size theme",
            "@category:",
            "@category:them",
            "@category:\"programming lang",
            "-category:them",
            "@tag:",
            "@ext:",
            "@contribute:",
            "@contribute:color",
        ] {
            assert_eq!(Query::parse(term).source(), Source::Help, "{term}");
        }
        for term in [
            "rust",
            "publisher.name",
            "@id:publisher.name",
            "@popular",
            "@popular rust",
            "@recentlyPublished",
            "@category:themes",
            "category:\"SCM Providers\" git",
            "@tag:theme",
            "ext:.PY",
            "@sort:installs rust",
            "https://marketplace.visualstudio.com/items?itemName=p.x",
        ] {
            assert_eq!(Query::parse(term).source(), Source::Registry, "{term}");
        }
    }

    #[test]
    fn local_filters_can_stand_anywhere_and_together() {
        let query = Query::parse(" @ENABLED   tools @builtin repo ");
        assert_eq!(query.source(), Source::Local);
        assert_eq!(query.filters, [Filter::Enabled, Filter::Builtin]);
        assert_eq!(query.text, "tools repo");
        let query = Query::parse("clang @disabled @installed @popular @sort:updateDate-desc");
        assert_eq!(query.source(), Source::Local);
        assert_eq!(query.filters[0], Filter::Installed);
        assert_eq!(query.sort, Some(Sort::UpdateDate));
        assert_eq!(Query::parse("@sort:name").source(), Source::Local);
        assert_eq!(
            Query::parse("@recommended ab").source(),
            Source::Recommended
        );
        assert!(Query::parse("@workspaceUnsupported:untrusted").has(Filter::Untrusted));
        assert!(Query::parse("").is_plain() && Query::parse(" @sort:name").is_plain());
        assert!(!Query::parse("git").is_plain() && !Query::parse("@inst").is_plain());
        assert!(Query::parse("@builtin @sort:name").is_only(Filter::Builtin));
        assert!(!Query::parse("@builtin git").is_only(Filter::Builtin));
    }

    #[test]
    fn categories_include_exclude_and_stand_for_none() {
        let own = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let pass = |term: &str, names: &[&str]| Query::parse(term).category(&own(names));
        let term = "@installed @category:\"scm providers\" category:themes";
        assert!(pass(term, &["SCM Providers"]) && pass(term, &["Other", "Themes"]));
        assert!(!pass(term, &["Other"]) && !pass(term, &[]));
        assert!(pass("@builtin category:none", &[]));
        assert!(!pass("@builtin -category:themes", &["Themes"]));
        assert!(pass("@builtin -category:themes", &[]) && pass("@builtin", &["AI"]));
    }

    #[test]
    fn the_registry_gets_one_category_an_order_and_tags_as_text() {
        let search = Query::parse("@category:\"programming languages\" zig @tag:Build").search();
        assert_eq!(search.text, "zig Build");
        assert_eq!(search.category.as_deref(), Some("Programming Languages"));
        assert_eq!(search.sort, Order::Relevance);
        assert_eq!(Query::parse("@popular").search().sort, Order::Downloads);
        let search = Query::parse("@popular @sort:rating ext:.PY").search();
        assert_eq!((search.sort, &*search.text), (Order::Rating, "__ext_py"));
        assert_eq!(
            Query::parse("@recentlyPublished").search().sort,
            Order::Date
        );
        let search = Query::parse("@recommended:keymaps vim").search();
        assert_eq!((search.sort, &*search.text), (Order::Downloads, "vim"));
        assert_eq!(search.category.as_deref(), Some("Keymaps"));
        let search = Query::parse("@id:One.a @id:two.b").search();
        assert_eq!(search.ids, ["One.a", "two.b"]);
        assert!(Query::parse("rust @sort:name").limits().is_some());
        assert_eq!(Query::parse("rust @sort:installs").limits(), None);
    }

    #[test]
    fn a_new_order_replaces_the_old_one() {
        assert_eq!(sorted("", "name"), "@sort:name");
        assert_eq!(
            sorted("git @sort:rating tool ", "installs"),
            "git tool @sort:installs"
        );
        assert_eq!(
            sorted("@category:\"data science\"", "name"),
            "@category:\"data science\" @sort:name"
        );
    }
}
