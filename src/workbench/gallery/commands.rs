//! Commands that fill in the search field of the Extensions view.
use super::*;

pub(in crate::workbench) const FOCUS: &str = "workbench.extensions.action.focusExtensionsView";
pub(in crate::workbench) const CLEAR: &str =
    "workbench.extensions.action.clearExtensionsSearchResults";
pub(in crate::workbench) const REFRESH: &str = "workbench.extensions.action.refreshExtension";
pub(in crate::workbench) const POPULAR: &str = "workbench.extensions.action.showPopularExtensions";
pub(in crate::workbench) const RECOMMENDED: &str =
    "workbench.extensions.action.showRecommendedExtensions";
pub(in crate::workbench) const PUBLISHED: &str =
    "workbench.extensions.action.recentlyPublishedExtensions";
pub(in crate::workbench) const INSTALLED: &str = "workbench.extensions.action.installedExtensions";
pub(in crate::workbench) const UPDATES: &str = "workbench.extensions.action.extensionUpdates";
pub(in crate::workbench) const BUILTIN: &str = "workbench.extensions.action.listBuiltInExtensions";
pub(in crate::workbench) const ENABLED: &str = "workbench.extensions.action.showEnabledExtensions";
pub(in crate::workbench) const DISABLED: &str =
    "workbench.extensions.action.showDisabledExtensions";
pub(in crate::workbench) const UNSUPPORTED: &str =
    "workbench.extensions.action.listWorkspaceUnsupportedExtensions";
pub(in crate::workbench) const SORT: [&str; 5] = [
    "extensions.sort.installs",
    "extensions.sort.rating",
    "extensions.sort.name",
    "extensions.sort.publishedDate",
    "extensions.sort.updateDate",
];

pub(in crate::workbench) const INSTALL: &str = "workbench.extensions.action.installExtensions";
pub(in crate::workbench) const KEYMAPS: &str =
    "workbench.extensions.action.showRecommendedKeymapExtensions";
pub(in crate::workbench) const LANGUAGES: &str =
    "workbench.extensions.action.showLanguageExtensions";

/// These take a text from an extension and have no place in the palette.
pub(in crate::workbench) const SEARCH: &str = "workbench.extensions.search";
const FOR_LANGUAGE: &str = "workbench.extensions.action.showExtensionsForLanguage";
const WITH_IDS: &str = "workbench.extensions.action.showExtensionsWithIds";

/// The search that a command fills in.
const SEARCHES: [(&str, &str); 11] = [
    (POPULAR, "@popular "),
    (RECOMMENDED, "@recommended "),
    (PUBLISHED, "@recentlyPublished "),
    (KEYMAPS, "@recommended:keymaps "),
    (LANGUAGES, "@recommended:languages "),
    (INSTALLED, "@installed "),
    (UPDATES, "@updates"),
    (BUILTIN, "@builtin "),
    (ENABLED, "@enabled "),
    (DISABLED, "@disabled "),
    (UNSUPPORTED, "@workspaceUnsupported"),
];

#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct SearchCategory(pub &'static str);

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, FOCUS | CLEAR | REFRESH | INSTALL | updates::CHECK)
        || shelves::keys::command(id).is_some()
        || manage::handles(id)
        || recommend::handles(id)
        || SEARCHES.iter().any(|(own, _)| *own == id)
        || SORT.contains(&id)
}

pub(in crate::workbench) fn takes_argument(id: &str) -> bool {
    matches!(id, SEARCH | FOR_LANGUAGE | WITH_IDS)
        || manage::takes_argument(id)
        || recommend::takes_argument(id)
        || by_id::handles(id)
}

/// The search that an extension asked for.
fn asked(id: &str, arg: &Value) -> Option<String> {
    match id {
        SEARCH => Some(arg.as_str().unwrap_or_default().to_owned()),
        FOR_LANGUAGE => {
            let ext = arg.as_str()?;
            Some(format!("ext:{}", ext.strip_prefix('.').unwrap_or(ext)))
        }
        WITH_IDS => {
            let ids = arg.as_array()?.iter().filter_map(Value::as_str);
            let ids = ids.filter(|id| registry::split(id).is_some());
            Some(
                ids.map(|id| format!("@id:{id}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        }
        _ => None,
    }
}

impl Workbench {
    pub(in crate::workbench) fn search_for_extensions(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_side(Sidebar::Extensions, window, cx);
        if !self.disable_extensions {
            self.set_extension_query(text.to_owned(), window, cx);
        }
    }

    pub(in crate::workbench) fn gallery_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, text)) = SEARCHES.iter().find(|(own, _)| *own == id) {
            return self.search_for_extensions(text, window, cx);
        }
        if let Some(name) = id.strip_prefix("extensions.sort.") {
            let text = query::sorted(&self.gallery.term(cx), name);
            return self.search_for_extensions(&text, window, cx);
        }
        if let Some((shelf, op)) = shelves::keys::command(id) {
            return self.shelf_command(shelf, op, window, cx);
        }
        match id {
            id if manage::handles(id) => self.manage_extensions(id, window, cx),
            id if recommend::handles(id) => self.recommend_command(id, window, cx),
            updates::CHECK => self.check_extension_updates(window, cx),
            REFRESH => {
                self.refresh_recommendations(cx);
                if self.gallery.shelves.popular.loaded {
                    self.load_popular(true, cx);
                }
                self.search_extensions(cx);
            }
            _ => self.search_for_extensions("", window, cx),
        }
    }

    /// Commands that extensions run with a text. True if it was one.
    pub(in crate::workbench) fn gallery_request(
        &mut self,
        id: &str,
        arg: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if manage::takes_argument(id) {
            return self.manage_request(id, arg, window, cx);
        }
        if recommend::takes_argument(id) || by_id::handles(id) {
            let extension = arg.as_str().filter(|id| registry::split(id).is_some());
            return extension.is_some_and(|name| {
                self.recommend_request(id, name, window, cx)
                    || self.named_request(id, name, window, cx)
            });
        }
        let Some(text) = asked(id, arg) else {
            return false;
        };
        self.search_for_extensions(&text, window, cx);
        true
    }

    pub(in crate::workbench) fn search_category(
        &mut self,
        category: &SearchCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = format!("@category:\"{}\"", category.0.to_lowercase());
        self.search_for_extensions(&text, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::query::{CATEGORIES, Query, Sort, Source},
        *,
    };

    #[test]
    fn every_search_of_a_command_is_a_known_filter() {
        for (id, text) in SEARCHES {
            assert_ne!(Query::parse(text).source(), Source::Help, "{id}");
            assert!(
                handles(id) && COMMANDS.iter().any(|entry| entry.0 == id),
                "{id}"
            );
        }
        for name in CATEGORIES {
            let text = format!("@category:\"{}\"", name.to_lowercase());
            assert_eq!(Query::parse(&text).source(), Source::Registry);
        }
        for (id, (sort, name)) in SORT.iter().zip(Sort::ALL) {
            assert_eq!(id.strip_prefix("extensions.sort."), Some(name));
            assert_eq!(Query::parse(&query::sorted("x", name)).sort, Some(sort));
        }
    }

    #[test]
    fn extensions_ask_for_a_text_a_file_type_or_ids() {
        let text = |id, arg| asked(id, &arg);
        assert_eq!(text(SEARCH, json!("@popular")).unwrap(), "@popular");
        assert_eq!(text(SEARCH, Value::Null).unwrap(), "");
        assert_eq!(text(FOR_LANGUAGE, json!(".py")).unwrap(), "ext:py");
        let ids = json!(["a.b", "../x", 1, "c.d"]);
        assert_eq!(text(WITH_IDS, ids).unwrap(), "@id:a.b @id:c.d");
        assert_eq!(text(WITH_IDS, json!("a.b")), None);
        assert_eq!(text(FOCUS, json!("x")), None);
    }
}
