//! What the extension host cannot know itself when it describes settings
//! files and shortcuts: the settings, commands and conditions of the editor.
use super::*;
use gpui::App;
use host::Preference;

/// Settings with listed values accept others too if they are numbers or free
/// text. The host has the exact types of the ones that VS Code knows.
fn entry(item: &Preference) -> Value {
    json!({
        "key": item.key, "help": item.help, "scope": item.scope,
        "default": item.default, "choices": item.choices,
    })
}

impl Workbench {
    pub(in crate::workbench) fn schema_parts(
        &self,
        keys: &[String],
        window: &Window,
        cx: &App,
    ) -> Value {
        json!({
            "settings": view::preferences::native().map(|item| entry(&item)).collect::<Vec<_>>(),
            "themes": self.themes.iter().map(|theme| &theme.id).collect::<Vec<_>>(),
            "commands": self.command_names(cx),
            "keys": self.known_keys(keys, window, cx),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_say_what_the_host_needs() {
        let all: Vec<_> = view::preferences::native().map(|i| entry(&i)).collect();
        let find = |key: &str| all.iter().find(|item| item["key"] == key).unwrap();
        let save = find("files.autoSave");
        assert_eq!(save["default"], "off");
        assert_eq!(save["scope"], "language-overridable");
        assert_eq!(save["choices"].as_array().unwrap().len(), 4);
        assert!(!save["help"].as_str().unwrap().is_empty());
        assert_eq!(find("editor.tabSize")["scope"], "language-overridable");
    }
}
