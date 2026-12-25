use super::{Context, Pos, Tab, Workbench};
use crate::host::Problem;
use gpui_kit::component::{
    highlighter::{Diagnostic, DiagnosticSeverity, DiagnosticTag},
    input::{Rope, RopeExt},
};
use std::{collections::HashMap, path::Path};

impl Problem {
    // Task parsers can report unversioned locations. A marker published
    // against an open text model belongs to that exact revision, even when
    // a same-length replacement leaves every coordinate valid.
    pub(super) fn applies_to_version(&self, version: u64) -> bool {
        self.model_version_id.is_none_or(|v| v == version)
    }

    /// Whether this only says that code is unused or outdated.
    pub(super) fn is_quiet(&self) -> bool {
        self.severity == "hint"
            && [UNUSED, DEPRECATED]
                .iter()
                .any(|tag| self.tags.contains(tag))
    }

    /// The underlined text.
    pub(super) fn bytes(&self, version: u64, text: &Rope) -> Option<std::ops::Range<usize>> {
        let all = Shown {
            unused: true,
            deprecated: true,
        };
        let range = diagnostic(self, version, text, all)?.range;
        Some(text.position_to_offset(&range.start)..text.position_to_offset(&range.end))
    }
}

/// The numbers that VS Code uses for tags.
const UNUSED: u8 = 1;
const DEPRECATED: u8 = 2;

#[derive(Clone, Copy)]
struct Shown {
    unused: bool,
    deprecated: bool,
}

impl Workbench {
    pub(super) fn sync_diagnostics(&self, cx: &mut Context<Self>) {
        let mut by_path: HashMap<&Path, Vec<&Problem>> = HashMap::new();
        for problem in self.problems.iter().chain(&self.quiet_problems) {
            by_path.entry(&problem.path).or_default().push(problem);
        }
        let mut texts = Vec::new();
        for (ix, tab) in self.tabs.iter().enumerate() {
            match tab {
                Tab::Notebook(book) | Tab::Twin(book) => {
                    texts.extend(book.texts().map(|doc| (&doc.editor, doc)));
                }
                Tab::Virtual(doc) if doc.page.is_some() => {
                    texts.extend(tab.texts().map(|doc| (&doc.editor, doc)));
                }
                tab => {
                    let other = self.mirrored(ix).map(|view| &view.editor);
                    let editors = tab.editor().into_iter().chain(other);
                    texts.extend(editors.filter_map(|editor| Some((editor, self.text_of(ix)?))));
                }
            }
        }
        for (editor, doc) in texts {
            let Some(path) = doc.key() else {
                continue;
            };
            // Each publication replaces the previous snapshot. A missing path
            // clears its previous squiggles, including when the host stops.
            let hints = self.policy_hints(path, doc.editor.read(cx).text());
            let markers = by_path.get(path).map(Vec::as_slice).unwrap_or_default();
            let markers: Vec<_> = markers.iter().copied().chain(&hints).collect();
            let on = |key| self.settings.at(Some(path), key, doc.language()) != false;
            let shown = Shown {
                unused: on("editor.showUnused"),
                deprecated: on("editor.showDeprecated"),
            };
            let windows = (*editor == doc.editor).then(|| self.detached.inputs_of(&doc.editor));
            for editor in std::iter::once(editor).chain(windows.into_iter().flatten()) {
                editor.update(cx, |editor, cx| {
                    let mut diagnostics: Vec<_> = markers
                        .iter()
                        .filter_map(|problem| {
                            diagnostic(problem, doc.version, editor.text(), shown)
                        })
                        .collect();
                    // GPUI seeks into the set by position. Multiple providers can
                    // report the same file in different orders.
                    diagnostics.sort_by_key(|d| (d.range.start, d.range.end));
                    let Some(set) = editor.diagnostics_mut() else {
                        return;
                    };
                    if set.iter().map(|entry| &entry.diagnostic).eq(&diagnostics) {
                        // An edit can reset GPUI's set before this callback runs.
                        if diagnostics.is_empty() {
                            editor.clear_diagnostic_popover(cx);
                        }
                        return;
                    }
                    set.clear();
                    set.extend(diagnostics);
                    editor.clear_diagnostic_popover(cx);
                    cx.notify();
                });
            }
        }
    }
}

fn tags(problem: &Problem, shown: Shown) -> Vec<DiagnosticTag> {
    let has = |tag| problem.tags.contains(&tag);
    let unused = (has(UNUSED) && shown.unused).then_some(DiagnosticTag::UNNECESSARY);
    let deprecated = (has(DEPRECATED) && shown.deprecated).then_some(DiagnosticTag::DEPRECATED);
    unused.into_iter().chain(deprecated).collect()
}

fn diagnostic(problem: &Problem, version: u64, text: &Rope, shown: Shown) -> Option<Diagnostic> {
    if !problem.applies_to_version(version) || problem.line >= text.lines_len() {
        return None;
    }
    let tags = tags(problem, shown);
    if problem.is_quiet() && tags.is_empty() {
        // Such a hint has no underline, so nothing of it is left.
        return None;
    }
    // VS Code columns count UTF-16 code units. GPUI diagnostic columns count
    // Unicode scalar values. Convert via byte offsets in the current buffer.
    let position = |line, character| text.offset_to_position(Pos { line, character }.byte(text));
    let mut start = position(problem.line, problem.character);
    let mut end = position(problem.end_line, problem.end_character);
    if end < start {
        return None;
    }
    if end == start {
        // A point diagnostic needs a visible character for an underline.
        if (end.character as usize) < text.slice_line(problem.line).len_chars() {
            end.character += 1;
        } else {
            start.character = start.character.saturating_sub(1);
        }
    }
    Some(Diagnostic {
        range: start..end,
        message: problem.message.clone().into(),
        source: problem.source.clone().map(Into::into),
        severity: match problem.severity.as_str() {
            "error" => DiagnosticSeverity::Error,
            "warn" => DiagnosticSeverity::Warning,
            "hint" => DiagnosticSeverity::Hint,
            _ => DiagnosticSeverity::Info,
        },
        tags: (!tags.is_empty()).then_some(tags),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::highlighter::DiagnosticSet;

    const ALL: Shown = Shown {
        unused: true,
        deprecated: true,
    };

    #[test]
    fn unused_and_deprecated_code_can_be_left_as_it_is() {
        let text = Rope::from("old()");
        let mut problem: Problem = serde_json::from_value(serde_json::json!({
            "path": "example.js", "line": 0, "character": 0, "endLine": 0, "endCharacter": 3,
            "severity": "hint", "message": "Unused", "tags": [1, 2]
        }))
        .unwrap();
        let tags = |problem: &Problem, unused, deprecated| {
            diagnostic(problem, 1, &text, Shown { unused, deprecated })
                .map(|item| item.tags.unwrap_or_default())
        };
        let both = vec![DiagnosticTag::UNNECESSARY, DiagnosticTag::DEPRECATED];
        assert_eq!(tags(&problem, true, true), Some(both));
        let old = vec![DiagnosticTag::DEPRECATED];
        assert_eq!(tags(&problem, false, true), Some(old));
        assert_eq!(tags(&problem, false, false), None);
        problem.severity = "warn".into();
        assert_eq!(tags(&problem, false, false), Some(vec![]));
    }

    #[test]
    fn versioned_underlines_expire_across_same_length_fixes_and_republication() {
        let before = Rope::from("😀 wrong");
        let after = Rope::from("😀 fixed");
        let mut problem: Problem = serde_json::from_value(serde_json::json!({
            "path": "example.txt", "line": 0, "character": 3, "endLine": 0,
            "endCharacter": 8, "severity": "error", "message": "Spelling", "modelVersionId": 41
        }))
        .unwrap();
        assert!(diagnostic(&problem, 41, &before, ALL).is_some());
        assert!(diagnostic(&problem, 42, &after, ALL).is_none());
        problem.model_version_id = Some(42);
        assert!(diagnostic(&problem, 42, &after, ALL).is_some());
        problem.model_version_id = None;
        assert!(diagnostic(&problem, 43, &after, ALL).is_some());
    }

    #[test]
    fn host_ranges_reach_the_expected_editor_bytes() {
        let text = Rope::from("a\n🐈éx\n");
        let mut problem: Problem = serde_json::from_value(serde_json::json!({
            "path": "example.js", "line": 1, "character": 2, "endLine": 1,
            "endCharacter": 3, "severity": "warn", "message": "Marker", "source": "test"
        }))
        .unwrap();
        let mut set = DiagnosticSet::new(&text);
        set.push(diagnostic(&problem, 10, &text, ALL).unwrap());
        let marker = set.for_offset(6).unwrap();
        assert_eq!(marker.range, 6..8);
        assert_eq!(marker.severity, DiagnosticSeverity::Warning);
        assert_eq!(marker.source.as_deref(), Some("test"));

        problem.character = 0;
        problem.end_character = 0;
        set.clear();
        set.push(diagnostic(&problem, 10, &text, ALL).unwrap());
        assert_eq!(set.iter().next().unwrap().range, 2..6);
        problem.line = 10;
        assert!(diagnostic(&problem, 10, &text, ALL).is_none());
    }
}
