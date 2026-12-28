//! Fonts from settings. A setting lists families as CSS does, and the first
//! one that is installed is used. The others fill in characters it lacks.
use super::*;
use crate::system::letters;
use gpui::{App, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, px};
use std::{collections::HashMap, sync::Arc};

mod preferences;
pub(super) use preferences::{Row, preferences, typed};

/// Those that are always behind the chosen ones.
const DEFAULT: &[&str] = if cfg!(target_os = "macos") {
    &["Menlo", "Monaco", "Courier New"]
} else if cfg!(windows) {
    &["Consolas", "Courier New"]
} else {
    &["Droid Sans Mono", "monospace"]
};
/// The height of a row in terminals, in heights of the font.
const ROW: f64 = if cfg!(target_os = "linux") { 1.1 } else { 1. };
/// For a computer that has none of them.
const OTHERS: &[&str] = &[
    "Cascadia Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Ubuntu Mono",
];
const SYSTEM: &str = ".SystemUIFont";
// Nothing has this name, so it shows what a missing family turns into.
const MISSING: &str = "code-gpui-font-that-is-not-installed";

/// The families of a CSS list, without quotes. A comma can be quoted.
fn families(list: &str) -> Vec<String> {
    let mut names = vec![String::new()];
    let mut quote = None;
    for c in list.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == ',' => names.push(String::new()),
            _ => names.last_mut().unwrap().push(c),
        }
    }
    names
        .into_iter()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

/// The features of a CSS `font-feature-settings` value.
fn features(value: &Value) -> FontFeatures {
    let ligatures = |on: u32| vec![("liga".to_owned(), on), ("calt".to_owned(), on)];
    let list = match value {
        Value::Bool(on) => ligatures((*on).into()),
        Value::String(text) if text == "true" => ligatures(1),
        Value::String(text) if !text.is_empty() && text != "false" => text
            .split(',')
            .filter_map(|item| {
                let item = item.trim();
                let quote = item.chars().next().filter(|c| matches!(c, '"' | '\''))?;
                let (tag, value) = item[1..].split_once(quote)?;
                if tag.len() != 4 || !tag.chars().all(|c| (' '..='~').contains(&c)) {
                    return None;
                }
                let value = match value.trim() {
                    "" | "on" => 1,
                    "off" => 0,
                    number => number.parse().ok()?,
                };
                Some((tag.to_owned(), value))
            })
            .collect(),
        _ => ligatures(0),
    };
    FontFeatures(Arc::new(list))
}

/// A weight between 1 and 1000, by name or number.
fn weight(value: &Value) -> Option<FontWeight> {
    let number = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => match text.as_str() {
            "normal" => 400.,
            "bold" => 700.,
            number => number.parse().ok()?,
        },
        _ => return None,
    };
    Some(FontWeight(number.clamp(1., 1000.) as f32))
}

/// The weight in a CSS `font-variation-settings` value. GPUI has no other axes.
fn variation(value: &Value) -> Option<FontWeight> {
    value.as_str()?.split(',').find_map(|item| {
        let item = item.trim().trim_matches(['"', '\'']);
        let number = item.strip_prefix("wght")?.trim_start_matches(['"', '\'']);
        weight(&json!(number.trim()))
    })
}

fn is_installed(family: &str, cx: &App) -> bool {
    let system = cx.text_system();
    let id = system.resolve_font(&gpui::font(family.to_owned()));
    // A missing family becomes the same font as any other missing one. That
    // font can be the one asked for. Windows reads all fonts again for each
    // missing one, so the name comes first.
    system
        .get_font_for_id(id)
        .is_some_and(|font| font.family.eq_ignore_ascii_case(family))
        || id != system.resolve_font(&gpui::font(MISSING))
}

/// The font to use for a list of families, with the usual ones at its end.
fn pick(list: &str, installed: impl Fn(&str) -> bool) -> (SharedString, Vec<String>) {
    let mut found: Vec<String> = vec![];
    let mut add = |name: &str| {
        if !found.iter().any(|known| known.eq_ignore_ascii_case(name)) && installed(name) {
            found.push(name.to_owned());
        }
    };
    for name in families(list) {
        match name.to_ascii_lowercase().as_str() {
            "monospace" | "ui-monospace" => DEFAULT.iter().for_each(|name| add(name)),
            "sans-serif" | "system-ui" | "ui-sans-serif" | "-apple-system"
            | "blinkmacsystemfont" => add(SYSTEM),
            "serif" | "ui-serif" => ["Times New Roman", "Georgia", "Noto Serif", "DejaVu Serif"]
                .iter()
                .for_each(|name| add(name)),
            _ => add(&name),
        }
    }
    DEFAULT.iter().for_each(|name| add(name));
    if found.is_empty() {
        found.extend(
            OTHERS
                .iter()
                .find(|name| installed(name))
                .map(|name| name.to_string()),
        );
    }
    let family = if found.is_empty() {
        SYSTEM.to_owned()
    } else {
        found.remove(0)
    };
    (family.into(), found)
}

/// Fonts are looked up once for each list. Installing one needs a restart.
fn lookup(list: &str, cx: &App) -> (SharedString, Option<FontFallbacks>) {
    type Known = HashMap<String, (SharedString, Option<FontFallbacks>)>;
    thread_local! {
        static KNOWN: std::cell::RefCell<Known> = Default::default();
    }
    if let Some(known) = KNOWN.with_borrow(|known| known.get(list).cloned()) {
        return known;
    }
    let (family, others) = pick(list, |name| is_installed(name, cx));
    let fallbacks = (!others.is_empty()).then(|| FontFallbacks::from_fonts(others));
    let result = (family, fallbacks);
    KNOWN.with_borrow_mut(|known| known.insert(list.to_owned(), result.clone()));
    result
}

/// Letters in a font and a size, to place things between them.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Letters {
    pub font: Font,
    pub size: gpui::Pixels,
}

impl Letters {
    pub(super) fn width(&self, letter: char, window: &Window) -> gpui::Pixels {
        let system = window.text_system();
        system.layout_width(system.resolve_font(&self.font), self.size, letter)
    }

    /// How wide a column is.
    pub(super) fn column(&self, cx: &App) -> gpui::Pixels {
        let system = cx.text_system();
        system.layout_width(system.resolve_font(&self.font), self.size, 'n')
    }
}

/// The family for code outside editors.
pub(super) fn mono(cx: &App) -> SharedString {
    use gpui_kit::component::ActiveTheme;
    cx.theme().mono_font_family.clone()
}

pub(super) fn find(list: &str, cx: &App) -> Font {
    let (family, fallbacks) = lookup(list, cx);
    Font {
        family,
        fallbacks,
        features: features(&Value::Null),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
    }
}

/// A size in pixels, or none for 0 and what is not a number.
fn size(value: &Value, least: f64) -> Option<f32> {
    let size = value.as_f64().filter(|size| *size > 0.)?;
    Some(size.clamp(least, 100.) as f32)
}

/// The font, size and row height of text outside editors.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Text {
    pub font: Font,
    pub size: f32,
    pub line: f32,
}

impl Text {
    pub(super) fn style<E: gpui::Styled>(self, element: E) -> E {
        element
            .font(self.font)
            .text_size(px(self.size))
            .line_height(px(self.line))
    }
}

impl settings::Settings {
    /// The families of a setting, or those of the editor if it has none.
    fn families(&self, key: &str) -> &str {
        match self.get(key, "").as_str().map(str::trim) {
            Some("" | "default" | "editor") | None => {
                self.get("editor.fontFamily", "").as_str().unwrap_or("")
            }
            Some(list) => list,
        }
    }

    pub(super) fn editor_font(&self, path: Option<&Path>, language: &str, cx: &App) -> Font {
        let list = self.at(path, "editor.fontFamily", language);
        let mut font = find(list.as_str().unwrap_or(""), cx);
        font.features = features(self.at(path, "editor.fontLigatures", language));
        font.weight = variation(self.at(path, "editor.fontVariations", language))
            .or_else(|| weight(self.at(path, "editor.fontWeight", language)))
            .unwrap_or(FontWeight::NORMAL);
        letters::space(&mut font, self.letter_space(path, language));
        font
    }

    /// The space after each letter of an editor, as a share of the font size.
    fn letter_space(&self, path: Option<&Path>, language: &str) -> f32 {
        let space = self.at(path, "editor.letterSpacing", language).as_f64();
        let space = space.unwrap_or(0.).clamp(-5., 20.) as f32;
        space / self.metrics(path, language, 0).font
    }

    pub(super) fn debug_font(&self, cx: &App) -> Text {
        let size = size(self.get("debug.console.fontSize", ""), 1.).unwrap_or(12.);
        let line = self::size(self.get("debug.console.lineHeight", ""), 1.);
        Text {
            font: find(self.families("debug.console.fontFamily"), cx),
            size,
            line: line.unwrap_or((size * 1.4).round()),
        }
    }

    /// Text that a notebook cell prints.
    pub(super) fn output_font(&self, editor: typography::Metrics, cx: &App) -> Text {
        let size = self.output_size(editor.font);
        Text {
            font: find(self.families("notebook.output.fontFamily"), cx),
            size,
            line: self.output_line(size, editor.height),
        }
    }

    fn output_size(&self, editor: f32) -> f32 {
        size(self.get("notebook.output.fontSize", ""), 1.).unwrap_or(editor)
    }

    fn output_line(&self, font: f32, editor: f32) -> f32 {
        match size(self.get("notebook.output.lineHeight", ""), 0.1) {
            None => editor,
            Some(times) if times < 9. => (times * font).round().max(9.),
            Some(line) => line.round(),
        }
    }

    /// Formatted text of Markdown cells and of what a notebook cell prints.
    pub(super) fn markup_font(&self, editor: typography::Metrics, cx: &App) -> Text {
        let size = size(self.get("notebook.markup.fontSize", ""), 1.);
        let size = size.unwrap_or((editor.font * 1.2).round());
        let line = self::size(self.get("notebook.markdown.lineHeight", ""), 1.);
        Text {
            font: self
                .interface_font("notebook.markup.fontFamily", cx)
                .unwrap_or_else(|| gpui::font(SYSTEM)),
            size,
            line: line.unwrap_or((size * 1.5).round()),
        }
    }

    /// The links above code, or none if they are off.
    pub(super) fn lens_font(
        &self,
        path: Option<&Path>,
        language: &str,
        editor: f32,
        cx: &App,
    ) -> (Option<Font>, f32) {
        let own = self.at(path, "editor.codeLensFontFamily", language);
        let font = own.as_str().map(str::trim).filter(|list| !list.is_empty());
        let size = size(self.at(path, "editor.codeLensFontSize", language), 1.);
        (
            font.map(|list| find(list, cx)),
            size.unwrap_or((editor * 0.9).floor()),
        )
    }

    /// The editor's font as web pages of extensions can use it.
    fn page_fonts(&self) -> Value {
        let families = self.get("editor.fontFamily", "").as_str();
        let families = families.filter(|list| !list.trim().is_empty());
        let weight = match self.get("editor.fontWeight", "") {
            Value::String(weight) => weight.clone(),
            Value::Number(weight) => weight.to_string(),
            _ => "normal".to_owned(),
        };
        let FontFeatures(list) = features(self.get("editor.fontLigatures", ""));
        let list = list.iter().map(|(tag, value)| format!("\"{tag}\" {value}"));
        json!({
            "editor-font-family": families.map_or_else(preferences::usual, str::to_owned),
            "editor-font-size": format!("{}px", self.metrics(None, "", 0).font),
            "editor-font-weight": weight,
            "editor-font-feature-settings": list.collect::<Vec<_>>().join(", "),
        })
    }

    /// The family of text in the interface, or none for the usual one.
    pub(super) fn interface_font(&self, key: &str, cx: &App) -> Option<Font> {
        match self.get(key, "").as_str().map(str::trim) {
            Some("" | "default") | None => None,
            Some(_) => Some(find(self.families(key), cx)),
        }
    }

    pub(super) fn terminal_look(&self, cx: &App) -> crate::terminal::Look {
        let get = |key: &str| self.get(&format!("terminal.integrated.{key}"), "");
        let mut font = find(self.families("terminal.integrated.fontFamily"), cx);
        font.features = match get("fontLigatures.enabled") {
            Value::Bool(true) => match get("fontLigatures.featureSettings") {
                Value::String(text) if !text.is_empty() => features(&json!(text)),
                _ => features(&json!(true)),
            },
            _ => features(&Value::Null),
        };
        font.weight = weight(get("fontWeight")).unwrap_or(FontWeight::NORMAL);
        let times = get("lineHeight").as_f64().unwrap_or(ROW).clamp(1., 10.) as f32;
        let size = size(get("fontSize"), 6.).unwrap_or(13.);
        let bold = weight(get("fontWeightBold")).unwrap_or(FontWeight::BOLD);
        crate::terminal::Look::new(font, bold, size, times, |key| get(key).clone(), cx)
    }
}

impl Workbench {
    /// The box for a commit message.
    pub(super) fn commit_text(
        &self,
        input: gpui_kit::component::input::Textarea,
        cx: &App,
    ) -> gpui_kit::component::input::Textarea {
        use gpui::Styled;
        let size = size(self.settings.get("scm.inputFontSize", ""), 6.);
        let input = input.text_size(px(size.unwrap_or(13.)));
        match self.settings.interface_font("scm.inputFontFamily", cx) {
            Some(font) => input.font(font),
            None => input,
        }
    }

    /// Other parts of the window use the editor's family for code.
    pub(super) fn refresh_fonts(&self, cx: &mut App) {
        use gpui_kit::component::{ActiveTheme, Theme};
        let list = self.settings.get("editor.fontFamily", "");
        let family = find(list.as_str().unwrap_or(""), cx).family;
        if cx.theme().mono_font_family != family {
            // Not within the update, which would look for more fonts.
            Theme::global_mut(cx).mono_font_family = family;
            Theme::update(cx, |_| ());
        }
        theme::set_page_option("fonts", self.settings.page_fonts(), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_have_space_in_pixels_within_limits() {
        let mut settings = settings::Settings::default();
        let share = |settings: &settings::Settings, language| settings.letter_space(None, language);
        assert_eq!(share(&settings, "rust"), 0.);
        settings.user = json!({"editor.fontSize":20, "editor.letterSpacing":1.5});
        settings.workspace = json!({"[rust]":{"editor.letterSpacing":-1, "editor.fontSize":10}});
        assert_eq!(share(&settings, "rust"), -0.1);
        assert_eq!(share(&settings, "plaintext"), 0.075);
        for (value, pixels) in [(json!(90), 20.), (json!(-90), -5.), (json!("wide"), 0.)] {
            settings.user["editor.letterSpacing"] = value;
            assert_eq!(share(&settings, "plaintext"), pixels / 20.);
        }
    }

    #[test]
    fn a_list_of_families_keeps_names_with_spaces_and_commas() {
        assert_eq!(
            families(r#" Fira Code, 'Courier New',"A, B" ,, monospace "#),
            ["Fira Code", "Courier New", "A, B", "monospace"]
        );
        assert!(families("  ").is_empty());
    }

    #[test]
    fn the_first_installed_family_is_used_and_others_fill_in() {
        let has = |names: &'static [&str]| {
            move |name: &str| names.iter().any(|known| known.eq_ignore_ascii_case(name))
        };
        let (family, others) = pick(
            "Fira Code, 'Iosevka', fira code, Hack",
            has(&["Hack", "Fira Code"]),
        );
        assert_eq!(
            (family.as_ref(), others),
            ("Fira Code", vec!["Hack".to_owned()])
        );
        let usual = DEFAULT[0];
        let (family, others) = pick("Nothing", |name| name == usual || name == "Hack");
        assert_eq!((family.as_ref(), others.len()), (usual, 0));
        // A generic name stands for the usual fonts, at its place in the list.
        let (family, others) = pick("monospace, Hack", |name| name == usual || name == "Hack");
        assert_eq!((family.as_ref(), others), (usual, vec!["Hack".to_owned()]));
        assert_eq!(pick("", has(&["Ubuntu Mono"])).0, "Ubuntu Mono");
        assert_eq!(pick("", |_| false).0, SYSTEM);
        assert_eq!(pick("sans-serif", |_| true).0, SYSTEM);
    }

    #[test]
    fn ligatures_are_off_unless_a_setting_turns_features_on() {
        let get = |value: Value| {
            let list = features(&value);
            let list = list.0.iter().map(|(tag, value)| format!("{tag}{value}"));
            list.collect::<Vec<_>>().join(" ")
        };
        for value in [Value::Null, json!(false), json!(""), json!("false")] {
            assert_eq!(get(value), "liga0 calt0");
        }
        assert_eq!(get(json!(true)), "liga1 calt1");
        assert_eq!(get(json!("true")), "liga1 calt1");
        assert_eq!(
            get(json!(
                r#""ss01" on, 'zero', "cv02" 3, "calt" off, long, "abc" 1, "ss02" x"#
            )),
            "ss011 zero1 cv023 calt0"
        );
    }

    #[test]
    fn weights_are_names_numbers_or_a_variation() {
        assert_eq!(weight(&json!("bold")), Some(FontWeight(700.)));
        assert_eq!(weight(&json!("350")), Some(FontWeight(350.)));
        assert_eq!(weight(&json!(5000)), Some(FontWeight(1000.)));
        assert_eq!(weight(&json!("heavy")), None);
        assert_eq!(
            variation(&json!("'wdth' 80, 'wght' 350")),
            Some(FontWeight(350.))
        );
        assert_eq!(variation(&json!(true)), None);
    }

    #[test]
    fn output_rows_are_a_height_or_a_multiple_of_the_size() {
        let line = |line: Value, size: Value| {
            let settings = settings::Settings {
                user: json!({"notebook.output.lineHeight": line, "notebook.output.fontSize": size}),
                ..Default::default()
            };
            settings.output_line(settings.output_size(13.), 18.)
        };
        assert_eq!(line(json!(0), json!(20)), 18.);
        assert_eq!(line(json!(1.5), json!(20)), 30.);
        assert_eq!(line(json!(1.5), json!(0)), 20.);
        assert_eq!(line(json!(0.5), json!(10)), 9.);
        assert_eq!(line(json!(24), json!(20)), 24.);
    }

    #[test]
    fn a_part_without_its_own_family_uses_the_editors() {
        let usual = settings::Settings::default();
        assert_eq!(usual.families("debug.console.fontFamily"), "");
        let settings = settings::Settings {
            user: json!({"editor.fontFamily": "Hack", "scm.inputFontFamily": "Georgia",
            "debug.console.fontFamily": "default", "notebook.output.fontFamily": " "}),
            ..Default::default()
        };
        for key in [
            "debug.console.fontFamily",
            "notebook.output.fontFamily",
            "terminal.integrated.fontFamily",
        ] {
            assert_eq!(settings.families(key), "Hack");
        }
        assert_eq!(settings.families("scm.inputFontFamily"), "Georgia");
    }
}
