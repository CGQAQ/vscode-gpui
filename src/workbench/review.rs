//! Open immutable comparison snapshots. Only the provider handles review
//! actions, so displaying or closing a diff never writes either resource.
use super::*;
use anyhow::Context as _;
use comparing::Side;
use custom::compared::{Compared, is_binary};
use diff::{DiffEditor, Prepared};
use media::{compare::Versions, viewer::Source};

pub(super) const CLIPBOARD: &str = "workbench.files.action.compareWithClipboard";

fn check_source(text: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        text.len() <= document::MOST && text.matches('\n').count() < diff::LINE_LIMIT,
        "Diff sources are limited to 50 MiB and 1,000,000 lines per side"
    );
    Ok(())
}

pub(super) struct LocalSource {
    path: PathBuf,
    buffer: Option<(SharedString, document::TextEncoding)>,
    fallback: document::Encoding,
}

impl LocalSource {
    pub fn saved(path: PathBuf, fallback: document::Encoding) -> Self {
        Self {
            path,
            buffer: None,
            fallback,
        }
    }

    pub fn read(self) -> anyhow::Result<(String, document::TextEncoding)> {
        let (text, encoding) = if let Some(buffer) = self.buffer {
            buffer
        } else {
            let file = document::read_as(&self.path, None, self.fallback)
                .with_context(|| format!("Cannot compare {}", self.path.display()))?;
            let format = file.format();
            (file.text, format)
        };
        check_source(&text).with_context(|| format!("Cannot compare {}", self.path.display()))?;
        Ok((text.to_string(), encoding))
    }
}

impl LocalSource {
    /// The same for Git, where a file that is gone is an empty side.
    pub fn read_change(self) -> anyhow::Result<(String, document::TextEncoding)> {
        if self.buffer.is_none() {
            if !self.path.exists() {
                return Ok(Default::default());
            }
            source_control::versions::check_file(&self.path)?;
        }
        self.read()
    }
}

impl Workbench {
    // Capture restored edits before background decoding. A local comparison
    // needs neither an extension host nor permission to run workspace code.
    pub(super) fn compare_files(
        &mut self,
        left: PathBuf,
        right: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placement = host::Placement {
            preview: Some(false),
            ..Default::default()
        };
        self.compare_sides(Side::File(left), Side::File(right), placement, window, cx);
    }

    /// The text of a side as it is now.
    pub(super) fn source(&self, side: &Side) -> Option<LocalSource> {
        let text = |doc: &Document| (doc.text.clone(), doc.format());
        Some(match side {
            Side::File(path) => LocalSource {
                buffer: (self.index(path))
                    .and_then(|ix| self.tabs[ix].doc())
                    .map(text),
                fallback: self.comparison_encoding(path),
                path: path.clone(),
            },
            Side::Draft(name) => LocalSource {
                buffer: Some(text(self.draft(name)?)),
                fallback: Default::default(),
                path: name.into(),
            },
        })
    }

    pub(super) fn compare_sides(
        &mut self,
        left: Side,
        right: Side,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = format!("{} ↔ {}", left.name(), right.name());
        let files = matches!((&left, &right), (Side::File(_), Side::File(_)));
        let compared = (left.uri().zip(right.uri())).filter(|_| files);
        let compared = compared.map(|(left, right)| Compared::both(title.clone(), [left, right]));
        if self.sides_in_pages(compared.as_ref(), false, &placement, window, cx) {
            return;
        }
        if let (Side::File(before), Side::File(after)) = (&left, &right)
            && self.compares_images(after)
            && let (Some(original), Some(modified)) = (left.uri(), right.uri())
        {
            let versions = Versions {
                title,
                addresses: [original, modified],
                sources: [before, after].map(|path| Some(Source::File(path.clone()))),
                origin: Default::default(),
            };
            let index = self.show_images(versions, placement, window, cx);
            if let Some(wait) = &mut self.cli_wait {
                wait.diff_opened(&self.tabs[index]);
            }
            return;
        }
        let (Some(original), Some(modified), Some(left), Some(right)) = (
            left.uri(),
            right.uri(),
            self.source(&left),
            self.source(&right),
        ) else {
            self.cli_wait = None;
            return self.message("error", "Cannot compare these file paths.", cx);
        };
        let active = self.tabs.get(self.active).map(Tab::tab_id);
        let rules = self.diff_options(&modified).rules;
        let task = cx.background_spawn(async move {
            let (before, _) = left.read()?;
            let (after, encoding) = right.read()?;
            anyhow::Ok((Prepared::with(before, after, rules), encoding))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_here(cx, |this, window, cx| {
                let (prepared, encoding) = match result {
                    Ok(value) => value,
                    Err(err) => {
                        let binary = is_binary(&err);
                        if binary
                            && this.sides_in_pages(compared.as_ref(), true, &placement, window, cx)
                        {
                            return;
                        }
                        this.cli_wait = None;
                        return this.message("error", format!("{err:#}"), cx);
                    }
                };
                let mut editor = DiffEditor::new(title, original, modified, prepared);
                editor.encoding = encoding;
                let placement = host::Placement {
                    background: this.tabs.get(this.active).map(Tab::tab_id) != active,
                    ..placement
                };
                let index = this.show_diff(editor, placement, window, cx);
                if let Some(wait) = &mut this.cli_wait {
                    wait.diff_opened(&this.tabs[index]);
                }
            });
        })
        .detach();
    }

    fn sides_in_pages(
        &mut self,
        compared: Option<&Compared>,
        binary: bool,
        placement: &host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shown = compared.and_then(|compared| {
            let origin = Default::default();
            self.compare_in_pages(compared, binary, origin, placement.clone(), w, cx)
        });
        if let (Some(ix), Some(wait)) = (shown, &mut self.cli_wait) {
            wait.diff_opened(&self.tabs[ix]);
        }
        shown.is_some()
    }

    pub(super) fn diff_uri(&self) -> Option<&str> {
        match self.front_tab()? {
            Tab::Diff(editor, _) => Some(&editor.modified),
            _ => None,
        }
    }

    pub(super) fn show_diff(
        &mut self,
        mut editor: DiffEditor,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        // Refreshing a comparison keeps its tab but replaces the immutable snapshot.
        self.version += 1;
        editor.version = self.version;
        let mut last = None;
        let ix = if let Some((ix, current)) =
            self.tabs.iter_mut().enumerate().find_map(|(i, tab)| {
                if let Tab::Diff(current, _) = tab
                    && current.original == editor.original
                    && current.modified == editor.modified
                {
                    return Some((i, current));
                }
                None
            }) {
            editor.keep_viewer(current);
            last = Some(std::mem::replace(&mut **current, editor));
            ix
        } else {
            self.tabs.push(Tab::Diff(Box::new(editor), self.version));
            self.tabs.len() - 1
        };
        self.compare_cells(ix, last, window, cx);
        self.place_tab(ix, placement, window, cx)
    }

    pub(super) fn open_diff(
        &self,
        request: host::Diff,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let host::Diff {
            request_id,
            title,
            original,
            modified,
            modified_encoding,
            before,
            after,
            placement,
        } = request;
        let rules = self.diff_options(&modified).rules;
        let model = cx.background_spawn(async move { Prepared::with(before, after, rules) });
        cx.spawn_in(window, async move |this, cx| {
            let prepared = model.await;
            let _ = this.update_here(cx, |this, window, cx| {
                // Extension-host restarts invalidate both URIs and request IDs.
                if this
                    .host
                    .as_ref()
                    .is_some_and(|h| h.sender.same_channel(&sender))
                {
                    let mut editor = DiffEditor::new(title, original, modified, prepared);
                    editor.encoding = modified_encoding
                        .as_deref()
                        .and_then(document::TextEncoding::parse)
                        .unwrap_or_default();
                    this.show_diff(editor, placement, window, cx);
                    this.reply(request_id, true, Value::Null);
                }
            });
        })
        .detach();
    }

    pub(super) fn compare_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_active(None, false, window, cx);
    }

    /// Show the file next to the version that can't be saved over it.
    pub(super) fn compare_conflict(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_active(None, true, window, cx);
    }

    pub(super) fn compare_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.clipboard_text(cx) else {
            return self.message("info", "Copy some text to compare the file with.", cx);
        };
        self.compare_active(Some(text), false, window, cx);
    }

    /// Compare the active file with other text, or with its saved version.
    fn compare_active(
        &mut self,
        other: Option<String>,
        conflict: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self
            .model_index(self.active)
            .and_then(|ix| self.tabs[ix].doc())
        else {
            return self.message("info", "Open a text file to compare.", cx);
        };
        let Some(path) = doc.path.clone() else {
            return self.message("info", "Save this file before comparing it.", cx);
        };
        let file = match crate::remote::uri(&path) {
            Some(address) => url::Url::parse(&address).map_err(drop),
            None => url::Url::from_file_path(&path),
        };
        let Ok(file) = file else {
            return self.message("error", "Cannot compare this file path.", cx);
        };
        let (scheme, side) = if other.is_some() {
            ("code-gpui-clipboard:", "Clipboard")
        } else {
            ("code-gpui-saved:", "Saved")
        };
        let title = if conflict {
            let name = &doc.title;
            format!("{name} (in file) ↔ {name} (in Code GPUI) - Resolve save conflict")
        } else {
            format!("{} ({side} ↔ Working)", doc.title)
        };
        let settles = conflict.then(|| path.clone());
        let original = format!("{scheme}{}", &file.as_str()[file.scheme().len() + 1..]);
        let version = doc.version;
        let encoding = doc.format();
        let text = doc.text.clone();
        let fallback = doc.saved.format().fallback();
        let rules = self.diff_rules(&path);
        let model = cx.background_spawn(async move {
            let saved = match other {
                Some(text) => text.replace("\r\n", "\n").into(),
                None => document::read_as(&path, None, fallback)?.text,
            };
            check_source(&saved)?;
            check_source(&text)?;
            let (before, after) = (saved.to_string(), text.to_string());
            anyhow::Ok(Prepared::with(before, after, rules))
        });
        cx.spawn_in(window, async move |this, cx| {
            let prepared = model.await;
            let _ = this.update_here(cx, |this, window, cx| {
                let active = this
                    .model_index(this.active)
                    .and_then(|ix| this.tabs[ix].doc());
                if active.is_none_or(|doc| doc.version != version) {
                    return;
                }
                match prepared {
                    Ok(prepared) => {
                        let mut editor = DiffEditor::new(title, original, file.into(), prepared);
                        editor.encoding = encoding;
                        editor.conflict = settles;
                        this.show_diff(editor, Default::default(), window, cx);
                    }
                    Err(err) => this.message("error", err.to_string(), cx),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn local_sources_use_restored_buffers_decode_disk_and_leave_original_bytes_untouched()
    -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("first side.txt");
        let bytes = b"\xff\xfeh\0i\0\r\0\n\0";
        std::fs::write(&path, bytes)?;
        let source = |buffer| LocalSource {
            path: path.clone(),
            buffer,
            fallback: document::Encoding::Utf8,
        };
        let (text, encoding) = source(None).read()?;
        assert_eq!(text, "hi\n");
        assert!(encoding.bom);
        let (text, encoding) = source(Some(("unsaved".into(), Default::default()))).read()?;
        assert_eq!(text, "unsaved");
        assert_eq!(encoding, document::TextEncoding::default());
        assert_eq!(std::fs::read(&path)?, bytes);
        std::fs::write(&path, "\n".repeat(diff::LINE_LIMIT))?;
        assert!(source(None).read().is_err());
        std::fs::write(&path, b"\0binary")?;
        assert!(source(None).read().is_err());
        Ok(())
    }
}
