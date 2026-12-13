use super::{Context, Pos, Tab, Workbench};
use crate::host::Problem;
use gpui_kit::component::{
    highlighter::{Diagnostic, DiagnosticSeverity},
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
}

impl Workbench {
    pub(super) fn sync_diagnostics(&self, cx: &mut Context<Self>) {
        let mut by_path: HashMap<&Path, Vec<&Problem>> = HashMap::new();
        for problem in &self.problems {
            by_path.entry(&problem.path).or_default().push(problem);
        }
        for doc in self.tabs.iter().filter_map(Tab::doc) {
            let Some(path) = doc.path.as_deref() else {
                continue;
            };
            // Each publication replaces the previous snapshot. A missing path
            // clears its previous squiggles, including when the host stops.
            let markers = by_path.get(path).map(Vec::as_slice).unwrap_or_default();
            doc.editor.update(cx, |editor, cx| {
                let mut diagnostics: Vec<_> = markers
                    .iter()
                    .filter_map(|problem| diagnostic(problem, doc.version, editor.text()))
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

fn diagnostic(problem: &Problem, version: u64, text: &Rope) -> Option<Diagnostic> {
    if !problem.applies_to_version(version) || problem.line >= text.lines_len() {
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
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::highlighter::DiagnosticSet;

    #[test]
    fn versioned_underlines_expire_across_same_length_fixes_and_republication() {
        let before = Rope::from("😀 wrong");
        let after = Rope::from("😀 fixed");
        let mut problem: Problem = serde_json::from_value(serde_json::json!({
            "path": "example.txt", "line": 0, "character": 3, "endLine": 0,
            "endCharacter": 8, "severity": "error", "message": "Spelling", "modelVersionId": 41
        }))
        .unwrap();
        assert!(diagnostic(&problem, 41, &before).is_some());
        assert!(diagnostic(&problem, 42, &after).is_none());
        problem.model_version_id = Some(42);
        assert!(diagnostic(&problem, 42, &after).is_some());
        problem.model_version_id = None;
        assert!(diagnostic(&problem, 43, &after).is_some());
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
        set.push(diagnostic(&problem, 10, &text).unwrap());
        let marker = set.for_offset(6).unwrap();
        assert_eq!(marker.range, 6..8);
        assert_eq!(marker.severity, DiagnosticSeverity::Warning);
        assert_eq!(marker.source.as_deref(), Some("test"));

        problem.character = 0;
        problem.end_character = 0;
        set.clear();
        set.push(diagnostic(&problem, 10, &text).unwrap());
        assert_eq!(set.iter().next().unwrap().range, 2..6);
        problem.line = 10;
        assert!(diagnostic(&problem, 10, &text).is_none());
    }
}
