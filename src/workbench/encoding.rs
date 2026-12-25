//! One encoding picker for local editors, the File menu and Settings.
use super::*;
use document::{Encoding, TextEncoding};

pub(super) const COMMAND: &str = "workbench.action.editor.changeEncoding";

impl settings::Settings {
    pub(super) fn default_encoding(&self, path: Option<&Path>) -> TextEncoding {
        self.at(
            path,
            "files.encoding",
            path.map(document::language).unwrap_or("plaintext"),
        )
        .as_str()
        .and_then(TextEncoding::parse)
        .unwrap_or_default()
    }
}

#[derive(Clone, Copy)]
enum Step {
    Action,
    Save,
    Reopen,
}

enum Target {
    Editor {
        id: gpui::EntityId,
        version: u64,
        step: Step,
        can_reopen: bool,
    },
    Open(PathBuf),
    Setting(bool),
}

pub(super) struct Menu {
    target: Target,
    current: Option<TextEncoding>,
    request: Option<u64>,
}

impl Menu {
    pub fn open(path: PathBuf) -> Self {
        Self {
            target: Target::Open(path),
            current: None,
            request: None,
        }
    }

    pub fn setting(workspace: bool, id: &str) -> Self {
        Self {
            target: Target::Setting(workspace),
            current: TextEncoding::parse(id),
            request: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self.target {
            Target::Editor {
                step: Step::Action, ..
            } => "Select Action",
            Target::Editor {
                step: Step::Save, ..
            } => "Select File Encoding to Save with",
            Target::Setting(_) => "Select Default File Encoding",
            _ => "Select File Encoding to Open with",
        }
    }

    fn decoding(&self) -> bool {
        matches!(
            self.target,
            Target::Open(_)
                | Target::Editor {
                    step: Step::Reopen,
                    ..
                }
        )
    }

    pub fn current(&self) -> Option<usize> {
        if matches!(
            self.target,
            Target::Editor {
                step: Step::Action,
                ..
            }
        ) {
            return None;
        }
        let current = self.current?;
        if self.decoding() && current.encoding == Encoding::Utf8 {
            return Some(0);
        }
        TextEncoding::ALL
            .iter()
            .position(|e| e.id() == current.id())
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        if let Target::Editor {
            step: Step::Action,
            can_reopen,
            ..
        } = self.target
        {
            if can_reopen {
                add(0, "Reopen with Encoding", "");
            }
            add(1, "Save with Encoding", "");
            return;
        }
        if self.decoding() {
            add(
                TextEncoding::ALL.len(),
                "Auto Detect",
                "Unicode BOM or UTF-8",
            );
        }
        let current = self.current();
        for (i, e) in TextEncoding::ALL.iter().enumerate() {
            if self.decoding() && e.id() == "utf8bom" {
                continue;
            }
            if Some(i) == current {
                add(i, e.label(), &format!("{} · Current", e.id()));
            } else {
                add(i, e.label(), e.id());
            }
        }
    }

    pub fn reply(&self, app: &Workbench, ok: bool) {
        if let Some(id) = self.request {
            app.reply(id, ok, Value::Null);
        }
    }

    pub fn submit(
        mut self,
        item: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some(i) = item else {
            return self.reply(app, false);
        };
        let choice = TextEncoding::ALL.get(i).copied();
        let ok = match &mut self.target {
            Target::Setting(workspace) => {
                if let Some(format) = choice {
                    app.set_preference(*workspace, "files.encoding", json!(format.id()), cx);
                }
                return;
            }
            Target::Open(path) => {
                app.open_encoded(path, choice.map(|e| e.encoding), Default::default(), w, cx)
            }
            Target::Editor {
                id, version, step, ..
            } => {
                let Some(doc) = app.tabs.get(app.active).and_then(Tab::doc).filter(|d| {
                    d.editor.entity_id() == *id
                        && d.version == *version
                        && Some(d.format()) == self.current
                        && ready(d, cx)
                }) else {
                    return self.reply(app, false);
                };
                match *step {
                    Step::Action => {
                        *step = if i == 0 { Step::Reopen } else { Step::Save };
                        app.pick(Picker::Encoding(self), w, cx);
                        return;
                    }
                    Step::Save => choice.is_some_and(|format| app.save_encoded(format, w, cx)),
                    Step::Reopen => {
                        let path = doc.path.clone();
                        path.is_some_and(|path| {
                            app.open_encoded(
                                &path,
                                choice.map(|e| e.encoding),
                                Default::default(),
                                w,
                                cx,
                            )
                        })
                    }
                }
            }
        };
        self.reply(app, ok);
    }
}

fn ready(doc: &Document, cx: &gpui::App) -> bool {
    let state = doc.editor.read(cx);
    state.is_editable() && !state.is_composing() && state.value() == doc.text
}

impl Workbench {
    pub(super) fn choose_encoding(
        &mut self,
        request: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Tab::Doc(doc)) = self
            .tabs
            .get(self.active)
            .filter(|tab| tab.pane().is_none())
            && ready(doc, cx)
        {
            let menu = Menu {
                target: Target::Editor {
                    id: doc.editor.entity_id(),
                    version: doc.version,
                    step: Step::Action,
                    can_reopen: doc.path.is_some(),
                },
                current: Some(doc.format()),
                request,
            };
            self.pick(Picker::Encoding(menu), w, cx);
        } else if let Some(id) = request {
            self.reply(id, false, Value::Null);
        }
    }

    fn save_encoded(
        &mut self,
        format: TextEncoding,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ix = self.active;
        let Some(doc) = self.tabs[ix].doc_mut() else {
            return false;
        };
        if format != doc.format() {
            // Check before asking save participants to edit the buffer. The
            // actual write checks again after all edits have been applied.
            if let Err(err) = format.encoding.encode(&doc.text) {
                self.message("error", err.to_string(), cx);
                return false;
            }
            doc.output_encoding = (format != doc.saved.format()).then_some(format);
            if let Some(host) = &self.host
                && doc.path.is_some()
            {
                host.send(doc.snapshot(true));
            }
            self.sync_linked(w, cx);
            self.title(w);
            cx.notify();
        }
        self.save_active(false, w, cx);
        true
    }

    pub(super) fn open_encoded(
        &mut self,
        path: &Path,
        encoding: Option<Encoding>,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let path = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let background = placement.background;
        let existing = self.index(&path);
        if self.notebook_index(&path).is_some()
            || existing.is_some_and(|ix| {
                let tab = &self.tabs[ix];
                tab.pane().is_some() || tab.doc().is_none_or(|doc| doc.dirty() || !ready(doc, cx))
            })
        {
            self.message("warn", "Save changes and open this file in the text editor before reopening with another encoding.", cx);
            return false;
        }
        if crate::remote::is(&path) {
            let (limit, file) = (self.most_bytes(&path), path.clone());
            let again = placement.clone();
            if self.loads_then(&path, limit, w, cx, move |app, w, cx| {
                app.open_encoded(&file, encoding, again, w, cx);
            }) {
                return true;
            }
        }
        let bytes = existing.and_then(|ix| self.tabs[ix].doc()?.saved.raw.clone());
        let read = match bytes {
            Some(_) => document::read_any(&path, encoding, Encoding::Utf8),
            None => document::read_as(&path, encoding, Encoding::Utf8),
        };
        let saved = match read {
            Ok(saved) => saved,
            Err(err) => {
                self.message("error", format!("{} • {err}", name(&path)), cx);
                return false;
            }
        };
        if let Some(ix) = existing {
            self.cancel_save(&path);
            self.reload_encoded(ix, saved, w, cx);
            if !placement.background && ix != self.active {
                self.place_tab(ix, placement, w, cx);
            }
        } else {
            let ix = self.add_doc(Some(path.clone()), saved, w, cx);
            let ix = self.replace_unopened(&path, ix);
            if let Some(doc) = self.tabs[ix].doc_mut() {
                doc.preloaded = placement.background;
            }
            self.place_tab(ix, placement, w, cx);
            self.start_script_host(w, cx);
        }
        if !background {
            self.record_recent(recent::Entry::File(path), cx);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_include_language_scope_and_unknown_values_fall_back_to_utf8() {
        let mut settings = settings::Settings::default();
        assert_eq!(settings.default_encoding(None), TextEncoding::default());
        settings.user =
            json!({"files.encoding":"utf8bom","[plaintext]":{"files.encoding":"shiftjis"}});
        assert_eq!(settings.default_encoding(None).id(), "shiftjis");
        assert_eq!(
            settings
                .default_encoding(Some(Path::new("example.txt")))
                .id(),
            "shiftjis"
        );
        assert_eq!(
            settings
                .default_encoding(Some(Path::new("example.rs")))
                .id(),
            "utf8bom"
        );
        settings.workspace = json!({"files.encoding":"unknown"});
        assert_eq!(
            settings
                .default_encoding(Some(Path::new("example.rs")))
                .id(),
            "utf8"
        );
    }

    #[test]
    fn opening_preserves_the_actual_bom_but_saving_can_change_it() {
        let mut open = Menu::open(PathBuf::from("document"));
        open.current = TextEncoding::parse("utf8bom");
        let mut choices = Vec::new();
        open.choices(|idx, title, _| choices.push((idx, title.to_string())));
        assert_eq!(open.current(), Some(0));
        assert!(choices.iter().any(|(_, title)| title == "Auto Detect"));
        assert!(!choices.iter().any(|(_, title)| title == "UTF-8 with BOM"));
        let setting = Menu::setting(false, "utf8bom");
        assert_eq!(setting.current(), Some(1));
        let mut count = 0;
        setting.choices(|_, _, _| count += 1);
        assert_eq!(count, TextEncoding::ALL.len());
    }
}
