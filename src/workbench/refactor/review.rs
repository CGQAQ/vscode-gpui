//! The comparisons that rows of the preview open. They show the checked
//! changes, and close when the refactoring has its answer.
use super::*;

const PREVIEW: &str = "vscode-bulkeditpreview-editor:";

fn is_preview(tab: &Tab) -> bool {
    matches!(tab, Tab::Diff(diff, _) if diff.modified.starts_with(PREVIEW))
}

impl model::File {
    pub fn name(&self) -> String {
        match &self.place.path {
            Some(path) => name(path),
            None => self.place.uri.rsplit('/').next().unwrap_or_default().into(),
        }
    }

    fn preview_uri(&self) -> String {
        let (_, path) = self.place.uri.split_once(':').unwrap_or_default();
        format!("{PREVIEW}{path}")
    }

    fn comparison(&self, prepared: diff::Prepared) -> diff::DiffEditor {
        diff::DiffEditor::new(
            format!("{} (Refactor Preview)", self.name()),
            self.place.uri.clone(),
            self.preview_uri(),
            prepared,
        )
    }
}

impl Workbench {
    fn rules_of_refactored(&self, file: &model::File) -> diff::Rules {
        self.diff_rules(file.place.path.as_deref().unwrap_or(Path::new("")))
    }

    /// Compare the file of the row with the cursor.
    pub(super) fn open_refactored(&mut self, how: Opening, w: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &self.refactor.live else {
            return;
        };
        let (file, edit) = match live.cursor() {
            Some(Row::File(category, file)) => {
                (file, live.model.texts_of(category, file).first().copied())
            }
            Some(Row::Text(_, file, edit)) => (file, Some(edit)),
            _ => return,
        };
        let line = edit.map_or(0, |edit| live.model.line_after(file, edit));
        let (before, after) = live.model.texts(file);
        let rules = self.rules_of_refactored(&live.model.files[file]);
        let state = (live.request, live.revision);
        let prepared =
            cx.background_spawn(async move { diff::Prepared::with(before, after, rules) });
        let opening = cx.spawn_in(w, async move |this, cx| {
            let prepared = prepared.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(live) = &app.refactor.live else {
                    return;
                };
                if (live.request, live.revision) != state {
                    return;
                }
                let placement = host::Placement {
                    preview: Some(!how.keep),
                    preserve_focus: !how.focus,
                    column: how.side.then_some(-2),
                    ..Default::default()
                };
                let editor = live.model.files[file].comparison(prepared);
                app.reuse_comparison(&editor, how, cx);
                let ix = app.show_diff(editor, placement, w, cx);
                if let Some(Tab::Diff(diff, _)) = app.tabs.get(ix) {
                    let pos = Pos { line, character: 0 };
                    diff.reveal(pos, pos, 1);
                }
            });
        });
        if let Some(live) = &mut self.refactor.live {
            live.opening = Some(opening);
        }
    }

    /// Going through the rows needs only one tab, until somebody keeps it.
    fn reuse_comparison(&mut self, next: &diff::DiffEditor, how: Opening, cx: &mut Context<Self>) {
        let Some(live) = &mut self.refactor.live else {
            return;
        };
        let shows =
            |tab: &Tab, uri: &str| matches!(tab, Tab::Diff(diff, _) if diff.modified == uri);
        let is_open = self.tabs.iter().any(|tab| shows(tab, &next.modified));
        if how.keep || how.side {
            live.passing.take_if(|uri| *uri == next.modified);
        } else if !is_open {
            let last = live.passing.replace(next.modified.clone());
            let mut tabs = self.tabs.iter_mut();
            if let Some(uri) = last
                && let Some(Tab::Diff(diff, _)) = tabs.find(|tab| shows(tab, &uri))
            {
                diff.original = next.original.clone();
                diff.modified = next.modified.clone();
                cx.notify();
            }
        }
    }

    /// Holding an arrow key passes over many changes.
    pub(super) fn open_refactored_soon(&mut self, w: &Window, cx: &mut Context<Self>) {
        let opening = cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(75))
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                if app.refactor_focused(w) {
                    app.open_refactored(Opening::default(), w, cx);
                }
            });
        });
        if let Some(live) = &mut self.refactor.live {
            live.opening = Some(opening);
        }
    }

    /// Open comparisons follow what is checked.
    pub(super) fn refresh_refactor_comparisons(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(live) = &self.refactor.live else {
            return;
        };
        let state = (live.request, live.revision);
        let shown: Vec<_> = (0..live.model.files.len())
            .filter(|file| {
                let uri = live.model.files[*file].preview_uri();
                let mut tabs = self.tabs.iter();
                tabs.any(|tab| matches!(tab, Tab::Diff(diff, _) if diff.modified == uri))
            })
            .map(|file| {
                let rules = self.rules_of_refactored(&live.model.files[file]);
                (file, live.model.texts(file), rules)
            })
            .collect();
        if shown.is_empty() {
            return;
        }
        cx.spawn_in(w, async move |this, cx| {
            let ready = cx.background_spawn(async move {
                let prepared = shown.into_iter().map(|(file, (before, after), rules)| {
                    (file, diff::Prepared::with(before, after, rules))
                });
                prepared.collect::<Vec<_>>()
            });
            let ready = ready.await;
            let _ = this.update(cx, |app, cx| {
                let Some(live) = &app.refactor.live else {
                    return;
                };
                if (live.request, live.revision) != state {
                    return;
                }
                for (file, prepared) in ready {
                    let mut next = live.model.files[file].comparison(prepared);
                    let mut tabs = app.tabs.iter_mut();
                    if let Some(Tab::Diff(diff, _)) = tabs.find(
                        |tab| matches!(tab, Tab::Diff(diff, _) if diff.modified == next.modified),
                    ) {
                        app.version += 1;
                        next.version = app.version;
                        next.stay_at(diff);
                        **diff = next;
                    }
                }
                app.sync_tabs();
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn close_refactor_comparisons(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let tabs: Vec<_> = (0..self.tabs.len())
            .filter(|ix| is_preview(&self.tabs[*ix]))
            .collect();
        if !tabs.is_empty() {
            self.remove_tabs(tabs, &[], true, w, cx);
        }
    }

    /// Files that only opened for the changes can go once these are saved.
    /// Nobody closed them, so they can't be reopened as closed editors.
    pub(in crate::workbench) fn close_refactored(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for path in paths {
            if let Some(ix) = self.index(path)
                && ix != self.active
                && !self.tabs[ix].dirty()
            {
                self.active = self.discard_tab(ix, w, cx);
            }
        }
        self.sync_tabs();
        cx.notify();
    }
}
