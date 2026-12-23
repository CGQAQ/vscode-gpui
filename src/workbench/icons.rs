//! Microsoft Codicons, see assets/codicons/LICENSE.
use std::fmt::Write;
pub const SPLIT: &[u8] = include_bytes!("../../assets/codicons/split-horizontal.svg");
pub const DIFF: &[u8] = include_bytes!("../../assets/codicons/diff.svg");

// GPUI on macOS requires text fonts to contain a lowercase 'm'. Draw
// extension Codicons through the same SVG renderer as the built-in tools.
pub fn codicon(ch: char) -> Option<Vec<u8>> {
    let face =
        ttf_parser::Face::parse(include_bytes!("../../assets/codicons/codicon.ttf"), 0).ok()?;
    glyph(&face, ch)
}

// Keep malformed or disproportionately large extension glyphs out of GPUI.
// The SVG contains only numbers obtained from the parsed font outline.
const MAX_SVG: usize = 64 * 1024;
pub(super) fn glyph(face: &ttf_parser::Face<'_>, ch: char) -> Option<Vec<u8>> {
    let glyph = face.glyph_index(ch)?;
    let size = face.units_per_em();
    let top = face.ascender();
    let mut svg = Outline(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}"><path transform="translate(0 {top}) scale(1 -1)" d=""#
    ));
    face.outline_glyph(glyph, &mut svg)?;
    svg.0.push_str(r#""/></svg>"#);
    (svg.0.len() <= MAX_SVG).then(|| svg.0.into_bytes())
}

struct Outline(String);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.0.len() > MAX_SVG {
            return;
        }
        write!(self.0, "M{x} {y}").unwrap();
    }
    fn line_to(&mut self, x: f32, y: f32) {
        if self.0.len() > MAX_SVG {
            return;
        }
        write!(self.0, "L{x} {y}").unwrap();
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if self.0.len() > MAX_SVG {
            return;
        }
        write!(self.0, "Q{x1} {y1} {x} {y}").unwrap();
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if self.0.len() > MAX_SVG {
            return;
        }
        write!(self.0, "C{x1} {y1} {x2} {y2} {x} {y}").unwrap();
    }
    fn close(&mut self) {
        if self.0.len() <= MAX_SVG {
            self.0.push('Z');
        }
    }
}

pub const DASH: &[u8] = include_bytes!("../../assets/codicons/dash.svg");
pub const ADD: &[u8] = include_bytes!("../../assets/codicons/add.svg");
pub const ARROW_LEFT: &[u8] = include_bytes!("../../assets/codicons/arrow-left.svg");
pub const ARROW_RIGHT: &[u8] = include_bytes!("../../assets/codicons/arrow-right.svg");
pub const BELL: &[u8] = include_bytes!("../../assets/codicons/bell.svg");
pub const CHEVRON_DOWN: &[u8] = include_bytes!("../../assets/codicons/chevron-down.svg");
/// Glyphs that only the font has.
macro_rules! glyphs {
    ($($name:ident = $glyph:literal;)+) => {
        $(pub static $name: std::sync::LazyLock<Vec<u8>> =
            std::sync::LazyLock::new(|| codicon($glyph).unwrap_or_default());)+
    };
}
glyphs! {
    MENU = '\u{eb94}';
    CHECK = '\u{eab2}';
    CHROME_CLOSE = '\u{eab8}';
    MAXIMIZE = '\u{eab9}';
    MINIMIZE = '\u{eaba}';
    RESTORE = '\u{eabb}';
}
pub const CHEVRON_RIGHT: &[u8] = include_bytes!("../../assets/codicons/chevron-right.svg");
pub const CIRCLE_FILLED: &[u8] = include_bytes!("../../assets/codicons/circle-filled.svg");
pub const HISTORY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.25"><path d="M2 2v4h4M2 6a6.25 6.25 0 1 1 0 4M8 4v4l3 2"/></svg>"#;
pub const CLOSE: &[u8] = include_bytes!("../../assets/codicons/close.svg");
/// A glyph that has no file of its own, drawn once.
pub fn drawn(ch: char) -> &'static [u8] {
    use std::{collections::HashMap, sync::Mutex};
    static DRAWN: Mutex<Option<HashMap<char, &'static [u8]>>> = Mutex::new(None);
    let mut drawn = DRAWN.lock().unwrap_or_else(|error| error.into_inner());
    let glyph = || &*Box::leak(codicon(ch).unwrap_or_default().into_boxed_slice());
    (drawn.get_or_insert_default().entry(ch)).or_insert_with(glyph)
}
pub fn lightbulb() -> &'static [u8] {
    static LIGHTBULB: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{ea61}').unwrap());
    &LIGHTBULB
}
pub fn pin() -> &'static [u8] {
    static PIN: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eb2b}').unwrap());
    &PIN
}
pub fn target() -> &'static [u8] {
    static TARGET: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{ebf8}').unwrap());
    &TARGET
}
pub fn cloud() -> &'static [u8] {
    static CLOUD: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{ebaa}').unwrap());
    &CLOUD
}
pub fn tag() -> &'static [u8] {
    static TAG: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{ea66}').unwrap());
    &TAG
}
pub fn fold_down() -> &'static [u8] {
    static FOLD: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eaf3}').unwrap());
    &FOLD
}
pub fn expand_all() -> &'static [u8] {
    static EXPAND: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eb95}').unwrap());
    &EXPAND
}
pub fn filter() -> &'static [u8] {
    static FILTER: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eaf1}').unwrap());
    &FILTER
}
pub fn list_filter() -> &'static [u8] {
    static FILTER: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eb83}').unwrap());
    &FILTER
}
pub fn search_fuzzy() -> &'static [u8] {
    static FUZZY: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{ec0d}').unwrap());
    &FUZZY
}
pub fn save_all() -> &'static [u8] {
    static SAVE: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eb49}').unwrap());
    &SAVE
}
pub fn close_all() -> &'static [u8] {
    static CLOSE_ALL: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eac1}').unwrap());
    &CLOSE_ALL
}
pub fn editor_layout() -> &'static [u8] {
    static LAYOUT: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eae3}').unwrap());
    &LAYOUT
}
pub fn git_commit() -> &'static [u8] {
    static COMMIT: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{eafc}').unwrap());
    &COMMIT
}
pub fn locked() -> &'static [u8] {
    static LOCK: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| codicon('\u{ebe7}').unwrap());
    &LOCK
}
pub fn pinned(dirty: bool) -> &'static [u8] {
    use std::sync::LazyLock;
    static PIN: LazyLock<Vec<u8>> = LazyLock::new(|| codicon('\u{eba0}').unwrap());
    static DIRTY: LazyLock<Vec<u8>> = LazyLock::new(|| codicon('\u{ebb2}').unwrap());
    if dirty { &DIRTY } else { &PIN }
}
pub const CODE: &[u8] = include_bytes!("../../assets/codicons/code.svg");
pub const ELLIPSIS: &[u8] = include_bytes!("../../assets/codicons/ellipsis.svg");
pub const ERROR: &[u8] = include_bytes!("../../assets/codicons/error.svg");
pub const EXTENSIONS: &[u8] = include_bytes!("../../assets/codicons/extensions.svg");
pub const FILE: &[u8] = include_bytes!("../../assets/codicons/file.svg");
pub const FILES: &[u8] = include_bytes!("../../assets/codicons/files.svg");
pub const FOLDER_OPENED: &[u8] = include_bytes!("../../assets/codicons/folder-opened.svg");
pub const GEAR: &[u8] = include_bytes!("../../assets/codicons/gear.svg");
pub const GIT_BRANCH: &[u8] = include_bytes!("../../assets/codicons/git-branch.svg");
pub const GO_TO_FILE: &[u8] = include_bytes!("../../assets/codicons/go-to-file.svg");
pub const INFO: &[u8] = include_bytes!("../../assets/codicons/info.svg");
pub const JSON: &[u8] = include_bytes!("../../assets/codicons/json.svg");
pub const LAYOUT_PANEL: &[u8] = include_bytes!("../../assets/codicons/layout-panel.svg");
pub const LAYOUT_SIDEBAR_LEFT: &[u8] =
    include_bytes!("../../assets/codicons/layout-sidebar-left.svg");
pub const MARKDOWN: &[u8] = include_bytes!("../../assets/codicons/markdown.svg");
pub const NEW_FOLDER: &[u8] = include_bytes!("../../assets/codicons/new-folder.svg");
pub const COLLAPSE: &[u8] = include_bytes!("../../assets/codicons/collapse-all.svg");
pub const NEW_FILE: &[u8] = include_bytes!("../../assets/codicons/new-file.svg");
pub const PREVIEW: &[u8] = include_bytes!("../../assets/codicons/preview.svg");
pub const REFRESH: &[u8] = include_bytes!("../../assets/codicons/refresh.svg");
pub const REMOTE: &[u8] = include_bytes!("../../assets/codicons/remote.svg");
pub const SEARCH: &[u8] = include_bytes!("../../assets/codicons/search.svg");
pub const SETTINGS_GEAR: &[u8] = include_bytes!("../../assets/codicons/settings-gear.svg");
pub const SOURCE_CONTROL: &[u8] = include_bytes!("../../assets/codicons/source-control.svg");
pub const TERMINAL: &[u8] = include_bytes!("../../assets/codicons/terminal.svg");
pub const TRASH: &[u8] = include_bytes!("../../assets/codicons/trash.svg");
pub const WARNING: &[u8] = include_bytes!("../../assets/codicons/warning.svg");
