//! Read the viewport after GPUI lays out the text. The editor's buffered row
//! range includes overscan, soft wraps and the interiors of collapsed folds.
use super::*;
use std::ops::Range;

// Delay UTF-16 conversion until the visible endpoints actually change.
pub(in crate::workbench) enum Measurement {
    Text {
        path: Option<PathBuf>,
        version: u64,
        model: Option<u64>,
        bytes: Vec<Range<usize>>,
    },
    Diff {
        version: u64,
        viewport: Option<crate::workbench::diff::Viewport>,
    },
}

// Coordinates in units of line heights, relative to the top of this buffer
// line. Extra space above a row (lenses, ghost text) isn't a line of code.
pub(in crate::workbench) fn clip(top: f32, bottom: f32, count: usize) -> Range<usize> {
    const EPS: f32 = 0.001;
    let first = ((top - EPS).ceil() as usize).min(count);
    let end = ((bottom + EPS).floor() as usize).min(count);
    first..end.max(first)
}

pub(in crate::workbench) fn visible_bytes(editor: &EditorState) -> Vec<Range<usize>> {
    let mut blocks: Vec<Range<usize>> = Vec::new();
    let (Some(rows), Some(height)) = (editor.visible_row_range(), editor.line_height()) else {
        return blocks;
    };
    let bounds = editor.input_bounds();
    if height <= px(0.) || bounds.size.height <= px(0.) || bounds.size.width <= px(0.) {
        return blocks;
    }
    let map = editor.display_map();
    let mut previous = None;
    let mut partial = None;
    for line in guide_layer::visible_rows(editor, rows) {
        let (Some(bounds_row), Some(wraps)) = (
            editor.row_bounds(line),
            map.buffer_line_to_display_row_range(line),
        ) else {
            continue;
        };
        let top = f32::from(bounds.top() - bounds_row.top()) / f32::from(height);
        let bottom = f32::from(bounds.bottom() - bounds_row.top()) / f32::from(height);
        let shown = clip(top, bottom, wraps.len());
        if shown.is_empty() {
            // A very short pane may contain only part of a single visual row.
            if top < wraps.len() as f32 && bottom > 0. {
                partial.get_or_insert(wraps.start + top.floor() as usize);
            }
            continue;
        }
        let span = wraps.start + shown.start..wraps.start + shown.end;
        if previous == Some(line)
            && let Some(last) = blocks.last_mut()
        {
            last.end = span.end;
        } else {
            // Across a fold extensions must see separate ranges.
            blocks.push(span);
        }
        previous = Some(line + 1);
    }
    if blocks.is_empty()
        && let Some(row) = partial
    {
        blocks.push(row..row + 1);
    }
    // Horizontal scrolling never shortens a range. For a soft wrap include
    // only the visible visual segments of the first and last buffer lines.
    for span in &mut blocks {
        let start = map.display_row_column_to_offset(span.start, 0);
        let end = map.display_row_column_to_offset(span.end - 1, editor.text().len());
        *span = start..end;
    }
    blocks
}

impl Workbench {
    pub(super) fn sync_editor_viewports(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.color_results(w, cx);
        let Some(host) = &self.host else { return };
        for group in 0..self.groups.len() {
            let Some(tab) = self.groups.showing(group).and_then(|ix| self.tabs.get(ix)) else {
                continue;
            };
            let hidden = self.groups.hides(group);
            let (editor, version, model, key) = match tab {
                Tab::Diff(diff, _) => {
                    let id = tab.tab_id();
                    let viewport = diff.viewport().filter(|_| !hidden && diff.cells.is_none());
                    if let Some(Measurement::Diff {
                        version,
                        viewport: last,
                    }) = self.viewports.get(&id)
                        && *version == diff.version
                        && *last == viewport
                    {
                        continue;
                    }
                    let ranges = viewport
                        .and_then(|v| diff.modified_range(v))
                        .into_iter()
                        .collect::<Vec<_>>();
                    host.send(
                        json!({"type":"visibleRanges", "tabId":id, "modified":diff.modified,
                        "version":diff.version, "ranges":ranges}),
                    );
                    self.viewports.insert(
                        id,
                        Measurement::Diff {
                            version: diff.version,
                            viewport,
                        },
                    );
                    continue;
                }
                Tab::Doc(doc) if doc.key().is_some() => (&doc.editor, doc.version, None, doc.key()),
                Tab::Search(page) => {
                    let doc = &page.doc;
                    (&doc.editor, doc.version, None, doc.key())
                }
                Tab::Linked(view) if view.key.is_some() => {
                    (&view.editor, view.version, None, view.key.as_deref())
                }
                Tab::Virtual(doc) => (&doc.editor, doc.version, Some(doc.model), None),
                _ => continue,
            };
            let editor = editor.read(cx);
            let bytes = if hidden {
                Vec::new()
            } else {
                visible_bytes(editor)
            };
            let id = tab.tab_id();
            if let Some(Measurement::Text {
                path,
                version: previous,
                model: existing,
                bytes: last,
            }) = self.viewports.get(&id)
                && path.as_deref() == key
                && *previous == version
                && *existing == model
                && *last == bytes
            {
                continue;
            }
            let ranges = bytes
                .iter()
                .map(|range| Pos::at(editor.text(), range.start)..Pos::at(editor.text(), range.end))
                .collect::<Vec<_>>();
            let mut event =
                json!({"type":"visibleRanges", "tabId":id, "version":version, "ranges":ranges});
            if let Tab::Virtual(doc) = tab {
                event["uri"] = json!(doc.uri);
                event["model"] = json!(doc.model);
            } else {
                event["path"] = json!(key);
            }
            host.send(event);
            self.viewports.insert(
                id,
                Measurement::Text {
                    path: key.map(Path::to_owned),
                    version,
                    model,
                    bytes,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_removes_partial_rows_and_overscan() {
        assert_eq!(clip(-1., 3.1, 6), 0..3);
        assert_eq!(clip(2.1, 8.99, 9), 3..8);
        assert_eq!(clip(0.3, 0.9, 9), 1..1);
        assert_eq!(clip(2.00001, 4.99999, 8), 2..5);
        assert_eq!(clip(-5., -4., 3), 0..0);
        assert_eq!(clip(10., 12., 2), 2..2);
    }
}
