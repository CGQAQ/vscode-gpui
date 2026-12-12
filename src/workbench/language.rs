//! Serve GPUI's hover and definition hooks using the same Code - OSS providers
//! as the command palette. All positions on the host boundary count UTF-16.
use super::*;
use anyhow::Result;
use gpui::{App, EntityId, WeakEntity};
use gpui_kit::component::input::{DefinitionProvider, HoverProvider, Rope};
use host::Lookup;
use lsp_types::{Hover, HoverContents, LocationLink, MarkedString};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

#[derive(Default)]
pub(super) struct Language {
    sequence: u64,
    pending: Option<async_channel::Sender<Lookup>>,
}

#[derive(Clone)]
struct Provider {
    owner: WeakEntity<Workbench>,
    editor: EntityId,
    // GPUI follows the first link. Keep all links for the native chooser.
    definitions: Rc<RefCell<Option<Lookup>>>,
}

impl Provider {
    fn lookup(&self, feature: &'static str, position: Pos, cx: &mut App) -> Task<Option<Lookup>> {
        let this = self.clone();
        // A keyboard-triggered hover may be called while Workbench is borrowed.
        cx.spawn(async move |cx| {
            let response = this
                .owner
                .update(cx, |wb, _| {
                    let doc = wb.tabs.get(wb.active)?.doc()?;
                    if doc.editor.entity_id() != this.editor {
                        return None;
                    }
                    let host = wb.host.as_ref()?;
                    let path = doc.path.as_ref()?;
                    let (tx, rx) = async_channel::bounded(1);
                    wb.language.sequence += 1;
                    wb.language.pending = Some(tx);
                    host.send(
                        json!({"type":"language","feature":feature,"id":wb.language.sequence,
                                 "path":path,"version":doc.version,"position":position}),
                    );
                    Some(rx)
                })
                .ok()??;
            response.recv().await.ok()
        })
    }
}

impl HoverProvider for Provider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Option<Hover>>> {
        let task = self.lookup("hover", Pos::at(text, offset), cx);
        cx.spawn(async move |_| {
            Ok(task
                .await
                .and_then(|r| r.markdown)
                .filter(|s| !s.is_empty())
                .map(|text| Hover {
                    contents: HoverContents::Scalar(MarkedString::String(text)),
                    range: None,
                }))
        })
    }
}

impl DefinitionProvider for Provider {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<LocationLink>>> {
        let task = self.lookup("definition", Pos::at(text, offset), cx);
        let cache = self.definitions.clone();
        cx.spawn(async move |_| {
            let result = task.await;
            let links = result.as_ref().map(|r| r.links.clone()).unwrap_or_default();
            *cache.borrow_mut() = result;
            Ok(links)
        })
    }
}

pub(super) struct Target {
    pub path: PathBuf,
    pub start: Pos,
    pub end: Pos,
}

fn target(link: LocationLink) -> Option<Target> {
    let path = url::Url::parse(link.target_uri.as_str())
        .ok()?
        .to_file_path()
        .ok()?;
    let pos = |p: lsp_types::Position| Pos {
        line: p.line as usize,
        character: p.character as usize,
    };
    Some(Target {
        path,
        start: pos(link.target_selection_range.start),
        end: pos(link.target_selection_range.end),
    })
}

impl Workbench {
    pub(super) fn attach_language(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let provider = Rc::new(Provider {
            owner: cx.weak_entity(),
            editor: editor.entity_id(),
            definitions: Default::default(),
        });
        editor.update(cx, |state, _| {
            let lsp = state.lsp_mut();
            lsp.hover_provider = Some(provider.clone());
            lsp.definition_provider = Some(provider.clone());
            lsp.show_document = Some(Rc::new(move |params, window, cx| {
                if let Some(result) = provider.definitions.borrow().as_ref()
                    && result.links.first().is_some_and(|link| {
                        link.target_uri == params.uri
                            && Some(link.target_selection_range) == params.selection
                    })
                {
                    let mut result = result.clone();
                    result.id = None;
                    let owner = provider.owner.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |wb, cx| wb.lookup_result(result, window, cx));
                    });
                }
                true
            }));
        });
    }

    pub(super) fn language_command(
        &mut self,
        feature: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc)
            && let Some(path) = &doc.path
            && self.host.is_some()
        {
            if feature == "hover" {
                doc.editor
                    .update(cx, |state, cx| state.show_hover(window, cx));
            } else {
                let (anchor, position) = doc.current_selection(cx);
                self.send(
                    json!({"type":"language","feature":feature,"path":path,"version":doc.version,
                    "position":position,"anchor":anchor}),
                );
            }
        } else {
            self.message(
                "info",
                "Open a saved document and load a language extension first.",
                cx,
            );
        }
    }

    pub(super) fn lookup_result(
        &mut self,
        result: Lookup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.active_path() == Some(&result.path)
            && self.tabs[self.active]
                .doc()
                .is_some_and(|d| d.version == result.version);
        if let Some(id) = result.id {
            if id == self.language.sequence
                && let Some(tx) = self.language.pending.take()
                && current
            {
                let _ = tx.try_send(result);
            }
            return;
        }
        if !current {
            return;
        }
        let targets: Vec<_> = result.links.into_iter().filter_map(target).collect();
        if targets.is_empty() {
            self.message("info", "No matching locations found.", cx);
        } else if targets.len() == 1 && result.feature != "references" {
            self.go_to_target(&targets[0], window, cx);
        } else {
            self.pick(
                Picker::Locations {
                    targets,
                    references: result.feature == "references",
                },
                window,
                cx,
            );
        }
    }

    pub(super) fn go_to_target(
        &mut self,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_file(&target.path, Some(target.start), window, cx)
            && self.active_path() == Some(target.path.as_path())
        {
            self.set_selection(self.active, target.start, target.end, cx);
        }
    }

    // Validate the *entire* edit before changing any tab. Opening closed files
    // as dirty tabs keeps undo, Save All and the normal disk-conflict checks.
    pub(super) fn workspace_edit(
        &mut self,
        changes: Vec<host::Change>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut staged = Vec::new();
        let mut paths = HashSet::new();
        for change in changes {
            if change.text.contains('\0')
                || change.text.len() > 16 * 1024 * 1024
                || self.notebook_index(&change.path).is_some()
                || !paths.insert(change.path.clone())
            {
                return false;
            }
            let saved = match (self.index(&change.path), change.version, change.original) {
                (Some(ix), Some(version), None)
                    if self.tabs[ix].doc().is_some_and(|d| d.version == version) =>
                {
                    None
                }
                (None, None, Some(raw)) => {
                    if workspace::canonicalize(&change.path).as_ref().ok() != Some(&change.path) {
                        return false;
                    }
                    let Ok(file) = document::read(&change.path) else {
                        return false;
                    };
                    if !file.matches_original(&raw, change.encoding) {
                        return false;
                    }
                    Some(file)
                }
                _ => return false,
            };
            // The caret can move after the host computed the edit but before
            // this event reaches GPUI. Never restore a stale selection.
            if let Some(selection) = &change.selection
                && !self
                    .tabs
                    .get(self.active)
                    .and_then(Tab::doc)
                    .is_some_and(|doc| {
                        doc.path.as_ref() == Some(&change.path)
                            && doc.current_selection(cx) == selection.before
                    })
            {
                return false;
            }
            staged.push((
                change.path,
                saved,
                change.text,
                change.selection,
                change.tabstops,
            ));
        }
        for (path, saved, text, selection, tabstops) in staged {
            let ix = match saved {
                Some(file) => self.add_doc(Some(path), file, window, cx),
                None => self.index(&path).unwrap(),
            };
            // Every version and disk snapshot has passed preflight. Only
            // the focused text editor should start navigating placeholders.
            if ix == self.active && !tabstops.is_empty() && matches!(self.tabs[ix], Tab::Doc(_)) {
                self.insert_suggestion(text, None, tabstops, window, cx);
                continue;
            }
            let doc = self.tabs[ix].doc_mut().unwrap();
            doc.snippet = None;
            let (a, b) = selection.map_or(doc.selection, |s| s.after);
            doc.editor.update(cx, |state, cx| {
                state.replace_all(text.replace("\r\n", "\n"), window, cx)
            });
            self.set_selection(ix, a, b, cx);
            self.changed(ix, window, cx);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_uses_target_selection_and_decodes_local_file_urls() {
        let full = json!({"start":{"line":0,"character":0},"end":{"line":0,"character":7}});
        let path = std::env::temp_dir().join("target #1.txt");
        let uri = url::Url::from_file_path(&path).unwrap();
        let selection = json!({"start":{"line":0,"character":3},"end":{"line":0,"character":6}});
        let event: host::Event = serde_json::from_value(json!({
            "type":"lookup","feature":"definition","version":1,"path":"/tmp/a",
            "links":[{"targetUri":uri.as_str(),"targetRange":full,
                      "targetSelectionRange":selection},
                     {"targetUri":"https://example.com/a","targetRange":full,
                      "targetSelectionRange":selection}]
        }))
        .unwrap();
        let host::Event::Lookup(result) = event else {
            panic!()
        };
        let targets: Vec<_> = result.links.into_iter().filter_map(target).collect();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].path, path);
        assert_eq!(targets[0].start.character, 3);
        assert_eq!(targets[0].end.character, 6);
    }
}
