mod encoding;
pub mod grammars;
pub mod guess;
pub mod indentation;
pub mod languages;
pub(crate) use encoding::decode_as;
pub use encoding::{Encoding, NotText, TextEncoding};
pub use languages::language;
pub(crate) mod snippets;

use crate::disk;
use anyhow::{Context as _, Result, ensure};
use gpui::{App, Entity, SharedString, Subscription};
use gpui_kit::component::{
    highlighter::{GrammarConfig, LanguageRegistry},
    input::{EditorState, Rope, RopeExt},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

// Numeric values are the Code - OSS RenderLineNumbersType wire format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum LineNumbers {
    Off = 0,
    #[default]
    On = 1,
    Relative = 2,
    Interval = 3,
}

// Numeric values are the VS Code TextEditorCursorStyle wire format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum CursorStyle {
    #[default]
    Line = 1,
    Block = 2,
    Underline = 3,
    LineThin = 4,
    BlockOutline = 5,
    UnderlineThin = 6,
}

impl CursorStyle {
    /// Read a setting's name or an extension's number.
    pub fn parse(value: &serde_json::Value) -> Option<Self> {
        let names = [
            ("line", Self::Line),
            ("block", Self::Block),
            ("underline", Self::Underline),
            ("line-thin", Self::LineThin),
            ("block-outline", Self::BlockOutline),
            ("underline-thin", Self::UnderlineThin),
        ];
        let found = match value {
            serde_json::Value::String(name) => names.iter().find(|(key, _)| key == name),
            value => names.get(value.as_u64()?.checked_sub(1)? as usize),
        };
        found.map(|(_, style)| *style)
    }
}

pub struct Document {
    // The view id stays with the tab while the undo-owning editor follows focus.
    pub view_id: u64,
    pub path: Option<PathBuf>,
    /// How the extension host names a text that is not a file.
    pub address: Option<PathBuf>,
    /// Where its settings are, if not at its path.
    pub place: Option<PathBuf>,
    // A model loaded by openTextDocument has no show options until first reveal.
    pub preloaded: bool,
    pub title: String,
    pub editor: Entity<EditorState>,
    pub link_layer: Option<gpui_kit::component::input::TextDecorationCollection>,
    pub occurrences: Option<gpui_kit::component::input::TextDecorationCollection>,
    pub debug_lines: gpui_kit::component::input::LineDecorationCollection,
    pub version: u64,
    pub saved: FileContents,
    pub output_encoding: Option<TextEncoding>,
    /// The path is only a name so far. The first save makes the file.
    pub unwritten: bool,
    /// Working line endings are independent of the disk conflict snapshot.
    pub crlf: bool,
    pub eol_history: EolHistory,
    pub indent: indentation::Indent,
    pub indent_defaults: indentation::Defaults,
    pub line_numbers: LineNumbers,
    pub default_line_numbers: LineNumbers,
    pub cursor_style: CursorStyle,
    pub default_cursor_style: CursorStyle,
    /// Whether long lines wrap, if not as in the settings.
    pub wraps: Option<bool>,
    /// The text is too long for colors, folding and similar features.
    pub large: bool,
    pub disk_warning: bool,
    /// Why the editor refuses changes to this file, if it does.
    pub readonly: Option<crate::workbench::ReadonlyReason>,
    pub mode: Option<String>,
    /// The language by the name or the first line of the file.
    pub usual: &'static str,
    /// Nobody chose the language, so another one may follow.
    pub guessed: bool,
    pub text: SharedString,
    pub selection: (Pos, Pos),
    pub secondary: Vec<(Pos, Pos)>,
    pub marks: Marks,
    /// The latest change, for the other views of this text.
    pub edits: Tracked,
    pub snippet: Option<snippets::Snippet>,
    pub _subscriptions: Vec<Subscription>,
}

mod before;
mod eol;
mod large;
mod lines;
mod marks;
mod same;
mod tracked;
mod whole;
pub use before::Before;
pub use eol::EolHistory;
pub use large::{MOST, is_large};
pub use lines::Lines;
pub use marks::{Cursors, Marks};
pub use same::same_text;
pub use tracked::{Ranges, Span, Tracked, splice, units};
pub use whole::whole;

impl Document {
    pub fn tab_id(&self) -> String {
        format!("text:{}", self.view_id)
    }

    /// What the extension host knows this text by. The result of a merge has
    /// no key until it is saved.
    pub fn key(&self) -> Option<&Path> {
        self.path.as_deref().or(self.address.as_deref())
    }

    pub fn format(&self) -> TextEncoding {
        self.output_encoding.unwrap_or_else(|| self.saved.format())
    }

    pub fn dirty(&self) -> bool {
        // A new text that is empty has nothing to save. An extension's file
        // has no path either, but it had a text before.
        let is_empty = self.text.is_empty() && self.saved.text.is_empty();
        if self.path.is_none() && !self.unwritten && is_empty {
            return false;
        }
        self.unwritten
            || self.text != self.saved.text
            || self.crlf != self.saved.crlf
            || self.format() != self.saved.format()
    }
    pub fn language(&self) -> &str {
        self.mode.as_deref().unwrap_or(self.usual)
    }

    /// What gives the text its colors.
    pub fn highlighter(&self) -> &str {
        match self.large {
            true => highlighter(languages::PLAIN),
            false => highlighter(self.language()),
        }
    }

    /// Look for the usual language again, after a new name or new settings.
    pub fn detect(&mut self) -> bool {
        let usual = match &self.path {
            Some(path) => languages::detect(path, &self.text),
            None => languages::PLAIN,
        };
        std::mem::replace(&mut self.usual, usual) != usual
    }

    pub fn snapshot(&self, active: bool) -> serde_json::Value {
        let mut event = self.event(active);
        event["text"] = self.wire_text().into();
        event
    }

    /// A `snapshot` that lacks the text.
    pub fn event(&self, active: bool) -> serde_json::Value {
        serde_json::json!({
            "type":"document","path":self.key(),"tabId":self.tab_id(),"languageId":self.language(),"explicitLanguage":self.mode.is_some(),"version":self.version,
            "dirty":self.dirty(),"crlf":self.crlf,"active":active,
            "readonly":self.readonly.is_some(), "encoding":self.format().id(), "indentation":self.indent,"lineNumbers":self.line_numbers as u8,"cursorStyle":self.cursor_style as u8,
            "anchor":self.selection.0,"activePosition":self.selection.1, "secondary": self.secondary
        })
    }

    /// Where to look for its settings.
    pub fn place(&self) -> Option<&Path> {
        self.place.as_deref().or(self.path.as_deref())
    }

    /// The same text in another editor, which nothing listens to.
    pub fn shadow(
        &self,
        editor: Entity<EditorState>,
        debug_lines: gpui_kit::component::input::LineDecorationCollection,
    ) -> Self {
        Self {
            view_id: editor.entity_id().as_u64(),
            path: self.path.clone(),
            address: self.address.clone(),
            place: self.place.clone(),
            preloaded: false,
            title: self.title.clone(),
            editor,
            link_layer: None,
            occurrences: None,
            debug_lines,
            version: self.version,
            saved: self.saved.clone(),
            output_encoding: self.output_encoding,
            unwritten: self.unwritten,
            crlf: self.crlf,
            eol_history: Default::default(),
            indent: self.indent,
            indent_defaults: self.indent_defaults,
            line_numbers: self.line_numbers,
            default_line_numbers: self.default_line_numbers,
            cursor_style: self.cursor_style,
            default_cursor_style: self.default_cursor_style,
            wraps: self.wraps,
            large: self.large,
            disk_warning: false,
            readonly: self.readonly,
            mode: self.mode.clone(),
            usual: self.usual,
            guessed: self.guessed,
            text: self.text.clone(),
            selection: self.selection,
            secondary: self.secondary.clone(),
            marks: Default::default(),
            edits: Default::default(),
            snippet: None,
            _subscriptions: vec![],
        }
    }

    /// Take over what the text of another editor is now. Gives the text from
    /// before if there is a new one.
    pub fn follow(&mut self, own: &Self) -> Option<SharedString> {
        self.version = own.version;
        (self.crlf, self.large) = (own.crlf, own.large);
        (self.indent, self.indent_defaults) = (own.indent, own.indent_defaults);
        (self.usual, self.guessed) = (own.usual, own.guessed);
        if self.address != own.address {
            self.address.clone_from(&own.address);
        }
        if self.title != own.title {
            self.title.clone_from(&own.title);
        }
        if self.mode != own.mode {
            self.mode.clone_from(&own.mode);
        }
        (self.text != own.text).then(|| std::mem::replace(&mut self.text, own.text.clone()))
    }

    /// How this text came from an earlier one, usually by the latest change.
    pub fn latest_edits(&self, old: &str) -> Tracked {
        if self.edits.fits(old, &self.text) {
            self.edits.clone()
        } else {
            Tracked::between(old, &self.text)
        }
    }

    fn wire_text(&self) -> std::borrow::Cow<'_, str> {
        if self.crlf {
            self.text.replace('\n', "\r\n").into()
        } else {
            self.text.as_ref().into()
        }
    }

    pub fn capture_selections(&mut self, cx: &App) -> bool {
        let state = self.editor.read(cx);
        let (first, others) = selections(state);
        if self.selection == first && self.secondary == others {
            return false;
        }
        self.marks.moved(Cursors {
            scroll: state.scroll_y_f64(),
            selections: (
                std::mem::replace(&mut self.selection, first),
                std::mem::replace(&mut self.secondary, others),
            ),
        });
        true
    }

    pub fn selection_event(&self, source: &str) -> serde_json::Value {
        serde_json::json!({"type":"selection","path":self.key(),"tabId":self.tab_id(),"version":self.version,
            "selectionSource":source,
            "anchor":self.selection.0, "activePosition":self.selection.1, "secondary":self.secondary})
    }

    pub fn current_selection(&self, cx: &App) -> (Pos, Pos) {
        let state = self.editor.read(cx);
        let range = state.selected_range();
        let start = Pos::at(state.text(), range.start);
        let end = Pos::at(state.text(), range.end);
        if state.is_selection_reversed() {
            (end, start)
        } else {
            (start, end)
        }
    }
}

// GPUI returns the active selection first, then the remaining selections
// in document order. Anchor and active offsets preserve each direction.
pub fn selections(editor: &EditorState) -> ((Pos, Pos), Vec<(Pos, Pos)>) {
    let mut all = editor.selections().into_iter().map(|(range, reversed)| {
        let a = Pos::at(editor.text(), range.start);
        let b = Pos::at(editor.text(), range.end);
        if reversed { (b, a) } else { (a, b) }
    });
    (all.next().unwrap_or_default(), all.collect())
}

// Extension positions count UTF-16 code units. Editor selections are byte offsets.
#[derive(
    Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize,
)]
pub struct Pos {
    pub line: usize,
    pub character: usize,
}

impl Pos {
    pub fn at(text: &Rope, byte: usize) -> Self {
        let point = text.offset_to_point(byte.min(text.len()));
        Self {
            line: point.row,
            character: text.slice_line(point.row).byte_to_utf16_idx(point.column),
        }
    }
    pub fn byte(self, text: &Rope) -> usize {
        if self.line >= text.lines_len() {
            return text.len();
        }
        let line = text.slice_line(self.line);
        let end = line.byte_to_utf16_idx(line.len());
        text.line_start_offset(self.line) + line.utf16_to_byte_idx(self.character.min(end))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    modified: std::time::SystemTime,
    len: u64,
    #[cfg(unix)]
    inode: u64,
}

impl Stamp {
    pub(crate) fn new(meta: &fs::Metadata) -> Option<Self> {
        Some(Self {
            modified: meta.modified().ok()?,
            len: meta.len(),
            #[cfg(unix)]
            inode: std::os::unix::fs::MetadataExt::ino(meta),
        })
    }
    pub fn read(path: &Path) -> Option<Self> {
        Self::new(&fs::metadata(path).ok()?)
    }
    /// Of a file that nobody has looked at.
    pub(crate) fn unknown() -> Self {
        Self {
            modified: std::time::UNIX_EPOCH,
            len: 0,
            #[cfg(unix)]
            inode: 0,
        }
    }
    /// A file of another computer.
    pub(crate) fn there(meta: &disk::Meta) -> Option<Self> {
        Some(Self {
            modified: meta.modified?,
            len: meta.len,
            #[cfg(unix)]
            inode: 0,
        })
    }
}

#[derive(Default, Clone)]
pub struct FileContents {
    pub text: SharedString,
    pub(crate) original: SharedString,
    pub encoding: Encoding,
    pub stamp: Option<Stamp>,
    pub bom: bool,
    pub crlf: bool,
    /// All bytes of a file that isn't text. Its text can't tell them.
    pub raw: Option<Arc<[u8]>>,
}

impl FileContents {
    pub fn format(&self) -> TextEncoding {
        TextEncoding::new(self.encoding, self.bom)
    }

    /// What the file has now. A file that isn't text stays readable.
    pub fn read_again(&self, path: &Path) -> Result<Self> {
        let fallback = self.format().fallback();
        match self.raw {
            Some(_) => read_any(path, None, fallback),
            None => read_as(path, None, fallback),
        }
    }

    pub fn matches_original(&self, raw: &str, encoding: Encoding) -> bool {
        self.encoding == encoding && self.original.as_ref() == raw
    }

    pub fn same_bytes(&self, other: &Self) -> bool {
        self.encoding == other.encoding && self.original == other.original && self.raw == other.raw
    }

    pub(crate) fn from_disk(raw: String, encoding: Encoding, stamp: Option<Stamp>) -> Self {
        let bom = encoding.unicode() && raw.starts_with('\u{feff}');
        let content = if bom {
            &raw['\u{feff}'.len_utf8()..]
        } else {
            &raw
        };
        let (crlf, even) = even_lines(content);
        let normalized = even.or_else(|| bom.then(|| content.to_owned()));
        let normalized = normalized.map(SharedString::from);
        let original: SharedString = raw.into();
        Self {
            text: normalized.unwrap_or_else(|| original.clone()),
            original,
            encoding,
            stamp,
            bom,
            crlf,
            raw: None,
        }
    }
}

/// Whether most lines end with a carriage return, which decides for all of
/// them as in VS Code, and the text with line feeds if it has other ends.
fn even_lines(text: &str) -> (bool, Option<String>) {
    let returns = text.matches('\r').count();
    if returns == 0 {
        return (false, None);
    }
    let pairs = text.matches("\r\n").count();
    let ends = text.matches('\n').count() + returns - pairs;
    let mut even = text.replace("\r\n", "\n");
    if returns > pairs {
        even = even.replace('\r', "\n");
    }
    (returns * 2 > ends, Some(even))
}

pub fn read(path: &Path) -> Result<FileContents> {
    read_as(path, None, Encoding::Utf8)
}

pub fn read_as(path: &Path, forced: Option<Encoding>, fallback: Encoding) -> Result<FileContents> {
    if crate::remote::is(path) {
        return read_there(path, forced, fallback);
    }
    let meta = fs::metadata(path)?;
    ensure!(meta.is_file(), "Expected a regular file");
    ensure!(
        meta.len() <= MOST as u64,
        "File exceeds the 50 MiB editor limit"
    );
    read_opened(path, fs::File::open(path)?, meta, forced, fallback)
}

fn read_there(path: &Path, forced: Option<Encoding>, fallback: Encoding) -> Result<FileContents> {
    let file = disk::fetch(path, MOST as u64)?;
    ensure!(file.meta.file, "Expected a regular file");
    let bytes = file.bytes.context("File exceeds the 50 MiB editor limit")?;
    let (raw, encoding) = encoding::decode_as(bytes, forced, fallback)?;
    Ok(FileContents::from_disk(
        raw,
        encoding,
        Stamp::there(&file.meta),
    ))
}

/// Read a file even if it isn't text. Bytes that are no letters get a sign.
pub fn read_any(path: &Path, forced: Option<Encoding>, fallback: Encoding) -> Result<FileContents> {
    if let Ok(text) = read_as(path, forced, fallback) {
        return Ok(text);
    }
    let (bytes, stamp) = if crate::remote::is(path) {
        let file = disk::fetch(path, MOST as u64)?;
        ensure!(file.meta.file, "Expected a regular file");
        let bytes = file.bytes.context("File exceeds the 50 MiB editor limit")?;
        (bytes, Stamp::there(&file.meta))
    } else {
        let mut bytes = Vec::new();
        let file = fs::File::open(path)?;
        let meta = file.metadata()?;
        ensure!(meta.is_file(), "Expected a regular file");
        file.take(MOST as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MOST, "File exceeds the 50 MiB editor limit");
        (bytes, Stamp::new(&meta))
    };
    let (raw, encoding) = encoding::decode_any(&bytes, forced, fallback);
    ensure!(
        raw.len() <= MOST,
        "Decoded text exceeds the 50 MiB editor limit"
    );
    let mut contents = FileContents::from_disk(raw, encoding, stamp);
    contents.raw = Some(bytes.into());
    Ok(contents)
}

// A file may have been replaced while a launch waited in the routing queue.
// Refuse links and never block the UI opening a substituted pipe.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) fn read_routed(path: &Path, fallback: Encoding) -> Result<FileContents> {
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?
    };
    #[cfg(windows)]
    let file = crate::cli::routing::open_local(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MOST as u64,
        "Expected a regular text file"
    );
    read_opened(path, file, meta, None, fallback)
}

fn read_opened(
    path: &Path,
    file: fs::File,
    meta: fs::Metadata,
    forced: Option<Encoding>,
    fallback: Encoding,
) -> Result<FileContents> {
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MOST as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MOST, "File exceeds the 50 MiB editor limit");
    let (raw, encoding) = encoding::decode_as(bytes, forced, fallback)?;
    let stamp = Stamp::new(&meta);
    ensure!(Stamp::read(path) == stamp, "File changed while reading");
    Ok(FileContents::from_disk(raw, encoding, stamp))
}

fn encoded(text: &str, bom: bool, crlf: bool) -> String {
    let mut result = if bom {
        "\u{feff}".to_owned()
    } else {
        String::new()
    };
    if crlf {
        result.push_str(&text.replace('\n', "\r\n"));
    } else {
        result.push_str(text);
    }
    result
}

/// Save beside the destination and atomically rename. Check the original bytes
/// before replacing an existing file, including encoding and line endings.
/// What a save may find at its destination.
#[derive(Clone, Copy, PartialEq)]
pub enum Existing {
    /// Nothing. The file is new.
    Nothing,
    /// The contents that the editor last read or wrote.
    Unchanged,
    /// Anything. The user chose to replace it.
    Anything,
}

/// Save a text as a file that the user picked. The dialog asks before it
/// picks a file that exists.
pub fn save_as(
    path: &Path,
    text: &str,
    saved: &FileContents,
    crlf: bool,
    format: TextEncoding,
) -> Result<FileContents> {
    let existing = match path.is_file() {
        true => Existing::Anything,
        false => Existing::Nothing,
    };
    save_with_format(path, text, saved, existing, crlf, format)
}

/// Another program changed the file since the editor last read it.
#[derive(Debug)]
pub struct Conflict;

impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The file changed on disk. Use Save As to keep both versions.")
    }
}

impl std::error::Error for Conflict {}

pub fn save(path: &Path, text: &str, saved: &FileContents, new_file: bool) -> Result<FileContents> {
    save_eol(path, text, saved, new_file, saved.crlf)
}

pub fn save_eol(
    path: &Path,
    text: &str,
    saved: &FileContents,
    new_file: bool,
    crlf: bool,
) -> Result<FileContents> {
    let existing = if new_file {
        Existing::Nothing
    } else {
        Existing::Unchanged
    };
    save_with_format(path, text, saved, existing, crlf, saved.format())
}

pub fn serialized(text: &str, saved: &FileContents, crlf: bool, format: TextEncoding) -> String {
    if text == saved.text.as_ref() && crlf == saved.crlf {
        // A codec-only conversion must leave mixed line endings intact.
        let content = if saved.bom {
            saved
                .original
                .strip_prefix('\u{feff}')
                .unwrap_or(&saved.original)
        } else {
            saved.original.as_ref()
        };
        encoded(content, format.bom, false)
    } else {
        encoded(text, format.bom, crlf)
    }
}

// Use the save path's exact codec and size checks when preflighting a
// closed-file edit, before opening any buffers or moving any files.
pub(crate) fn checked_bytes(raw: &str, format: TextEncoding) -> Result<std::borrow::Cow<'_, [u8]>> {
    ensure!(
        !format.bom || format.encoding.unicode(),
        "Invalid byte order mark"
    );
    ensure!(
        format.bom || !format.encoding.unicode() || !raw.starts_with('\u{feff}'),
        "The leading character would become a byte order mark. Save with BOM instead."
    );
    let bytes = format.encoding.encode(raw)?;
    ensure!(
        bytes.len() <= MOST && raw.len() <= MOST,
        "File exceeds the 50 MiB editor limit"
    );
    Ok(bytes)
}

/// The permissions of the file do not allow writing.
#[derive(Debug)]
pub struct Locked;

impl std::fmt::Display for Locked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The file is read-only")
    }
}

impl std::error::Error for Locked {}

/// Let the owner of a file write to it.
pub fn unlock(path: &Path) -> Result<()> {
    let mut perms = fs::metadata(path)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(perms.mode() | 0o200);
    }
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    Ok(fs::set_permissions(path, perms)?)
}

/// A file that will be new in a folder of the user. Temporary files belong to
/// one person on macOS and Linux, but this one gets the usual permissions.
pub fn unnamed(folder: &Path) -> std::io::Result<tempfile::NamedTempFile> {
    #[cfg(unix)]
    {
        let usual = std::os::unix::fs::PermissionsExt::from_mode(0o666);
        tempfile::Builder::new()
            .permissions(usual)
            .tempfile_in(folder)
    }
    #[cfg(not(unix))]
    tempfile::NamedTempFile::new_in(folder)
}

/// Give a finished file its final place. Windows refuses this while another
/// program has the old file open, which usually lasts for a moment only.
pub fn replace(mut file: tempfile::NamedTempFile, path: &Path) -> std::io::Result<()> {
    // Access denied, and files that are shared with others or locked by them.
    let is_busy = |code| cfg!(windows) && matches!(code, Some(5 | 32 | 33));
    let until = Instant::now() + Duration::from_secs(1);
    loop {
        match crate::long_path::persist(file, path) {
            Ok(_) => return Ok(()),
            Err(failed)
                if is_busy(failed.error.raw_os_error())
                    && path.is_file()
                    && Instant::now() < until =>
            {
                file = failed.file;
                thread::sleep(Duration::from_millis(10));
            }
            Err(failed) => return Err(failed.error),
        }
    }
}

/// What another program has to write, and what the editor knows about the file
/// after that.
pub fn prepared(
    text: &str,
    saved: &FileContents,
    crlf: bool,
    format: TextEncoding,
) -> Result<(Vec<u8>, FileContents)> {
    let raw = serialized(text, saved, crlf, format);
    let bytes = output(&raw, text, saved, crlf, format)?.into_owned();
    let mut contents = FileContents::from_disk(raw, format.encoding, None);
    contents.crlf = crlf;
    contents.raw = keeps_bytes(&contents, saved).then(|| bytes.as_slice().into());
    Ok((bytes, contents))
}

/// The bytes for a text. What is no text stays as it was until somebody
/// changes something.
fn output<'a>(
    raw: &'a str,
    text: &str,
    saved: &'a FileContents,
    crlf: bool,
    format: TextEncoding,
) -> Result<std::borrow::Cow<'a, [u8]>> {
    let same = || text == saved.text.as_ref() && crlf == saved.crlf && format == saved.format();
    match &saved.raw {
        Some(bytes) if same() => Ok(bytes.as_ref().into()),
        _ => checked_bytes(raw, format),
    }
}

/// Whether a file that was saved still can't be read as an ordinary text.
fn keeps_bytes(new: &FileContents, old: &FileContents) -> bool {
    old.raw.is_some() && (new.original == old.original || new.original.contains('\0'))
}

/// Fails when another program has changed the file.
pub fn unchanged(path: &Path, saved: &FileContents) -> Result<()> {
    let known = match &saved.raw {
        Some(bytes) => bytes.as_ref().into(),
        None => saved.encoding.encode(&saved.original)?,
    };
    if fs::read(path)?.as_slice() != known.as_ref() {
        return Err(Conflict.into());
    }
    Ok(())
}

pub fn save_with_format(
    path: &Path,
    text: &str,
    saved: &FileContents,
    existing: Existing,
    crlf: bool,
    format: TextEncoding,
) -> Result<FileContents> {
    let raw = serialized(text, saved, crlf, format);
    let bytes = output(&raw, text, saved, crlf, format)?;
    let folder = path.parent().context("Missing parent directory")?;
    let mut file = match existing {
        Existing::Nothing => unnamed(folder)?,
        _ => tempfile::NamedTempFile::new_in(folder)?,
    };
    file.write_all(&bytes)?;
    let kept = saved.raw.is_some().then(|| Arc::from(bytes.as_ref()));
    drop(bytes);
    file.as_file().sync_all()?;
    let stamp = Stamp::new(&file.as_file().metadata()?);
    if existing != Existing::Nothing {
        let perms = fs::metadata(path)?.permissions();
        if perms.readonly() {
            return Err(Locked.into());
        }
        file.as_file().set_permissions(perms)?;
        if existing == Existing::Unchanged {
            unchanged(path, saved)?;
        }
        replace(file, path)?;
    } else {
        crate::long_path::persist_new(file, path)?;
    }
    let mut result = FileContents::from_disk(raw, format.encoding, stamp);
    // A file with one line cannot encode which EOL to use for future edits.
    result.crlf = crlf;
    result.raw = kept.filter(|_| keeps_bytes(&result, saved));
    Ok(result)
}

/// The scheme of an address like `untitled:Untitled-1` or `memfs:/a.ts`, by
/// which texts that are not files are known. One letter is a drive. Extensions
/// also use `_`, which is not allowed in the web but in VS Code.
pub fn scheme(key: &Path) -> Option<&str> {
    let (scheme, _) = key.to_str()?.split_once(':')?;
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.' | '_');
    (scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && scheme.chars().all(is_part))
    .then_some(scheme)
}

pub fn name(path: &Path) -> String {
    if crate::remote::is(path) {
        return crate::remote::name(path);
    }
    if scheme(path).is_some() {
        let text = path.to_string_lossy();
        let text = text.split(['?', '#']).next().unwrap_or_default();
        let last = text.rsplit(['/', ':']).find(|part| !part.is_empty());
        let bytes = percent_encoding::percent_decode_str(last.unwrap_or(text));
        return bytes.decode_utf8_lossy().into_owned();
    }
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// The name to give an editor for this language. The component leaves out
/// problems and mixes up colors behind folds in editors without a parser. With
/// one that fails, it uses a highlighter that has nothing to parse instead.
pub fn highlighter(lang: &str) -> &str {
    static ADDED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let name = grammar(lang);
    grammars::adapt();
    let registry = LanguageRegistry::singleton();
    let has_grammar = registry
        .language(name)
        .is_some_and(|config| config.has_grammar());
    // The component itself falls back to `text`.
    if !has_grammar && name != "text" && ADDED.lock().unwrap().insert(name.to_owned()) {
        registry.register(name, &GrammarConfig::plain(name.to_owned()));
        let fail = || Err(anyhow::anyhow!("there is no grammar"));
        registry.register_parser_factory(name, Arc::new(fail));
    }
    name
}

/// Whether the app itself colors this language, without a grammar of an
/// extension.
pub fn has_parser(lang: &str) -> bool {
    let config = LanguageRegistry::singleton().language(grammar(lang));
    config.is_some_and(|config| config.language.is_some())
}

pub fn grammar(lang: &str) -> &str {
    match lang {
        "typescriptreact" => "tsx",
        "javascriptreact" => "javascript",
        "jsonc" | "jsonl" | "snippets" => "json",
        "cuda-cpp" => "cpp",
        "dockercompose" => "yaml",
        "scss" | "less" => "css",
        "shellscript" => "bash",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_can_be_replaced_after_another_program_has_read_it() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("open.txt");
        fs::write(&path, "before")?;
        let reader = fs::File::open(&path)?;
        let mut file = tempfile::NamedTempFile::new_in(dir.path())?;
        file.write_all(b"after")?;
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(100));
                drop(reader);
            });
            replace(file, &path)
        })?;
        assert_eq!(fs::read_to_string(path)?, "after");
        // A folder does not become free, so do not wait for it.
        let start = Instant::now();
        assert!(replace(tempfile::NamedTempFile::new_in(dir.path())?, dir.path()).is_err());
        assert!(start.elapsed() < Duration::from_millis(900));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn only_new_files_get_the_usual_permissions() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let [usual, path] = ["usual.txt", "new.txt"].map(|name| dir.path().join(name));
        let mode = |path: &Path| fs::metadata(path).map(|meta| meta.permissions().mode() & 0o777);
        fs::write(&usual, "")?;
        let format = FileContents::default().format();
        let saved = save_as(&path, "one", &Default::default(), false, format)?;
        assert_eq!(mode(&path)?, mode(&usual)?);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        save_as(&path, "two", &saved, false, format)?;
        assert_eq!(mode(&path)?, 0o700);
        Ok(())
    }

    #[test]
    fn saves_files_with_long_paths() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("d".repeat(120)).join("e".repeat(120));
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.txt", "n".repeat(90)));
        let first = save(&path, "one", &Default::default(), true)?;
        save(&path, "two", &first, false)?;
        assert_eq!(read(&path)?.text, "two");
        assert!(save(&path, "three", &first, false).is_err());
        Ok(())
    }

    #[test]
    fn addresses_have_a_scheme_and_the_name_of_their_file() {
        let read = |key: &'static str| (scheme(Path::new(key)), name(Path::new(key)));
        let known = |scheme, name: &str| (Some(scheme), name.to_owned());
        assert_eq!(read("untitled:Untitled-1"), known("untitled", "Untitled-1"));
        assert_eq!(read("memfs:/a/b%20c.ts"), known("memfs", "b c.ts"));
        assert_eq!(read("x-y://host/a.ts?v=1/2#L3"), known("x-y", "a.ts"));
        assert_eq!(read("/a/b:c.ts"), (None, "b:c.ts".to_owned()));
        assert_eq!(
            read("_my_fs_right:/c%3A/x/a.ts?chat%3A1"),
            (Some("_my_fs_right"), "a.ts".into())
        );
        assert_eq!(scheme(Path::new("C:/a.ts")), None);
        assert_eq!(scheme(Path::new("a b:c")), None);
    }

    #[test]
    fn languages_without_a_grammar_get_a_plain_highlighter() {
        assert_eq!(highlighter("typescriptreact"), "tsx");
        assert_eq!(highlighter("a-language"), "a-language");
        let config = LanguageRegistry::singleton()
            .language("a-language")
            .unwrap();
        assert!(!config.has_grammar());
        assert!(
            LanguageRegistry::singleton()
                .language("tsx")
                .unwrap()
                .has_grammar()
        );
    }

    #[test]
    fn stylesheet_languages_keep_distinct_ids_and_share_syntax_highlighting() {
        for id in ["css", "scss", "less"] {
            assert_eq!(grammar(id), "css");
        }
    }

    #[test]
    fn utf16_positions_roundtrip() {
        let text = Rope::from("one\nλ😀!\n");
        for offset in [0, 3, 4, 6, 10, 11, 12] {
            assert_eq!(Pos::at(&text, offset).byte(&text), offset);
        }
        assert_eq!(
            Pos::at(&text, 10),
            Pos {
                line: 1,
                character: 3
            }
        );
        assert_eq!(
            Pos {
                line: 40,
                character: 0
            }
            .byte(&text),
            text.len()
        );
    }
    #[test]
    fn changes_detect_atomic_replacement_and_disappearance() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("file.txt");
        fs::write(&path, "one")?;
        let first = read(&path)?;
        assert_eq!(first.stamp, Stamp::read(&path));
        // Windows has no file number to compare, only a clock with coarse ticks.
        #[cfg(windows)]
        std::thread::sleep(std::time::Duration::from_millis(20));
        let second = save(&path, "two", &first, false)?;
        assert_eq!(second.stamp, Stamp::read(&path));
        assert_ne!(first.stamp, second.stamp);
        fs::remove_file(&path)?;
        assert_eq!(Stamp::read(&path), None);
        Ok(())
    }

    #[test]
    fn most_lines_decide_how_all_of_them_end() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("demo");
        let all = [
            ("a", "a", "b\n"),
            ("a\r\nb\r\nc\n", "a\nb\nc\n", "b\r\n"),
            ("a\r\nb\nc\n", "a\nb\nc\n", "b\n"),
            ("a\rb\r\n\n", "a\nb\n\n", "b\r\n"),
            ("a\rb", "a\nb", "b\r\n"),
        ];
        for (disk, text, changed) in all {
            fs::write(&file, disk)?;
            let saved = read(&file)?;
            assert_eq!(saved.text.as_ref(), text, "{disk:?}");
            // Nothing changes on the disk without an edit.
            let saved = save(&file, text, &saved, false)?;
            assert_eq!(fs::read_to_string(&file)?, disk);
            save(&file, "b\n", &saved, false)?;
            assert_eq!(fs::read_to_string(&file)?, changed, "{disk:?}");
        }
        Ok(())
    }

    #[test]
    fn a_file_that_is_no_text_keeps_its_bytes_until_it_is_changed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (file, copy) = (dir.path().join("a.bin"), dir.path().join("b.bin"));
        let bytes = b"\x7fELF\0\xff\xfe\r\nend\n";
        fs::write(&file, bytes)?;
        assert!(read(&file).is_err());
        let first = read_any(&file, None, Encoding::Utf8)?;
        assert_eq!(first.text.as_ref(), "\u{7f}ELF\0\u{fffd}\u{fffd}\nend\n");
        // Nothing has changed, so nothing is lost.
        let same = save(&file, &first.text, &first, false)?;
        assert_eq!(fs::read(&file)?, bytes);
        assert!(same.same_bytes(&first) && same.read_again(&file)?.same_bytes(&first));
        save_as(&copy, &first.text, &first, first.crlf, first.format())?;
        assert_eq!(fs::read(&copy)?, bytes);
        // Then it is written as it is shown.
        let shown = first.text.replace("end", "END");
        let changed = save(&file, &shown, &same, false)?;
        assert_eq!(fs::read(&file)?, shown.as_bytes());
        assert!(changed.raw.is_some() && changed.read_again(&file)?.same_bytes(&changed));
        // Another program can change it meanwhile.
        fs::write(&file, b"\0")?;
        assert!(save(&file, "mine\0", &changed, false).is_err());
        assert_eq!(changed.read_again(&file)?.text.as_ref(), "\0");
        fs::write(&file, shown.as_bytes())?;
        let text = save(&file, "now a text\n", &changed, false)?;
        assert!(text.raw.is_none() && read(&file)?.same_bytes(&text));
        Ok(())
    }

    #[test]
    fn save_keeps_encoding_and_rejects_stale_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("demo");
        fs::write(&file, "\u{feff}a\r\n")?;
        let saved = read(&file)?;
        assert!(saved.bom && saved.crlf);
        save(&file, "b\n", &saved, false)?;
        assert!(save(&file, "c\n", &saved, false).is_err());
        assert!(save(&file, "c\n", &saved, true).is_err());
        assert_eq!(fs::read_to_string(&file)?, "\u{feff}b\r\n");
        fs::write(&file, "a\r\nb\n")?;
        let mixed = read(&file)?;
        save(&file, &mixed.text, &mixed, false)?;
        assert_eq!(fs::read_to_string(&file)?, "a\r\nb\n");
        save(&file, "new\n", &mixed, false)?;
        assert_eq!(fs::read_to_string(file)?, "new\n");
        Ok(())
    }
}
