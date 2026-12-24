//! Pictures and texts that extensions show beside their steps.
use super::*;
use gpui_kit::component::text::TextViewState;
use std::{cell::RefCell, collections::HashMap, fs, sync::Arc};

/// Larger ones are not shown.
const MOST: u64 = 2 * 1024 * 1024;

#[derive(Clone)]
pub(in crate::workbench) enum Shown {
    Drawing(Arc<gpui::Image>),
    Text(Entity<TextViewState>),
}

/// What was read, by its file and the theme that it was made for.
#[derive(Default)]
pub(in crate::workbench) struct Art(RefCell<HashMap<(PathBuf, String), Option<Shown>>>);

impl Art {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// A drawing with the colors of the theme.
    pub fn drawing(&self, path: &Path, cx: &App) -> Option<Shown> {
        let theme = cx.global::<theme::Active>();
        self.get(path, &theme.id, |text| {
            let color = |name: &str| {
                let mut colors = theme.colors.iter();
                let (_, color) = colors.find(|(id, _)| id.replace('.', "-") == name)?;
                color.map(|color| format!("#{color:08x}"))
            };
            let text = colored(&text, color);
            let image = gpui::Image::from_bytes(gpui::ImageFormat::Svg, text.into_bytes());
            Shown::Drawing(Arc::new(image))
        })
    }

    pub fn text(&self, path: &Path, cx: &mut Context<Workbench>) -> Option<Shown> {
        self.get(path, "", |mut text| {
            details::readme::prepare(&mut text);
            Shown::Text(cx.new(|cx| TextViewState::markdown(&text, cx)))
        })
    }

    fn get(&self, path: &Path, theme: &str, make: impl FnOnce(String) -> Shown) -> Option<Shown> {
        let key = (path.to_owned(), theme.to_owned());
        if let Some(known) = self.0.borrow().get(&key) {
            return known.clone();
        }
        let small = fs::metadata(path).is_ok_and(|file| file.len() <= MOST);
        let text = small.then(|| fs::read_to_string(path).ok()).flatten();
        let shown = text.map(make);
        self.0.borrow_mut().insert(key, shown.clone());
        shown
    }
}

/// Drawings name the colors of the theme as web pages do.
fn colored(text: &str, color: impl Fn(&str) -> Option<String>) -> String {
    let mut found = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("var(--vscode-") {
        found.push_str(before);
        let end = after.find([')', ',']).unwrap_or(after.len());
        let (name, tail) = after.split_at(end);
        // A color of its own can follow the name.
        let close = tail.find(')').unwrap_or(tail.len());
        let own = tail[..close].trim_start_matches(',').trim();
        let color = color(name.trim());
        found.push_str(
            color
                .as_deref()
                .unwrap_or(if own.is_empty() { "none" } else { own }),
        );
        rest = tail.get(close + 1..).unwrap_or("");
    }
    found.push_str(rest);
    found
}

/// A picture beside a text of the extension, unless it lies elsewhere.
pub(in crate::workbench) fn picture(root: &Path, text: &Path, link: &str) -> Option<PathBuf> {
    if link.contains(':') {
        return None;
    }
    let link = percent_encoding::percent_decode_str(link)
        .decode_utf8()
        .ok()?;
    let path = workspace::canonicalize(text.parent()?.join(link.as_ref())).ok()?;
    path.starts_with(workspace::canonicalize(root).ok()?)
        .then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawings_get_the_colors_of_the_theme() {
        let color = |name: &str| (name == "editor-background").then(|| "#112233".to_owned());
        assert_eq!(
            colored(
                "<a fill=\"var(--vscode-editor-background)\" b=\"var(--vscode-x, red)\" c=\"var(--vscode-y)\"/>",
                color
            ),
            "<a fill=\"#112233\" b=\"red\" c=\"none\"/>"
        );
        assert_eq!(colored("var(--vscode-", color), "none");
        assert_eq!(colored("plain", color), "plain");
    }

    #[test]
    fn a_text_only_shows_pictures_of_its_extension() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ext");
        fs::create_dir_all(root.join("media")).unwrap();
        fs::write(root.join("media/a b.png"), "").unwrap();
        fs::write(dir.path().join("other.png"), "").unwrap();
        let text = root.join("media/step.md");
        assert!(picture(&root, &text, "a%20b.png").is_some());
        assert!(picture(&root, &text, "../media/a b.png").is_some());
        for link in ["../../other.png", "none.png", "https://a.b/c.png"] {
            assert_eq!(picture(&root, &text, link), None, "{link}");
        }
    }
}
