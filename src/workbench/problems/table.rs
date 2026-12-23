//! The same problems as a table: one line each, in the order of a column.
use super::filter::level;
use crate::host::Problem;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum Column {
    Severity,
    Code,
    Message,
    File,
    Source,
}

impl Column {
    pub const ALL: [Self; 5] = [
        Self::Severity,
        Self::Code,
        Self::Message,
        Self::File,
        Self::Source,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Severity => "",
            Self::Code => "Code",
            Self::Message => "Message",
            Self::File => "File",
            Self::Source => "Source",
        }
    }

    fn compare(self, a: &Problem, b: &Problem) -> Ordering {
        let lower = |text: Option<&str>| text.unwrap_or_default().to_lowercase();
        match self {
            Self::Severity => level(a).cmp(&level(b)),
            Self::Code => {
                let key = |p: &Problem| (lower(coded(p)), lower(p.source.as_deref()));
                key(a).cmp(&key(b))
            }
            Self::Message => lower(Some(&a.message)).cmp(&lower(Some(&b.message))),
            Self::File => {
                let key = |p: &Problem| (p.line, p.character);
                a.path.cmp(&b.path).then_with(|| key(a).cmp(&key(b)))
            }
            Self::Source => lower(a.source.as_deref()).cmp(&lower(b.source.as_deref())),
        }
    }
}

/// The code that the first column can show. It needs a source as well.
pub(in crate::workbench) fn coded(problem: &Problem) -> Option<&str> {
    problem.source.as_ref()?;
    problem.code.as_ref().map(|code| code.value.as_str())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::workbench) struct Sort {
    pub by: Column,
    pub down: bool,
}

impl Sort {
    /// One click sorts, the next turns the order around, and a third brings
    /// the usual order back.
    pub fn clicked(now: Option<Self>, by: Column) -> Option<Self> {
        match now {
            Some(sort) if sort.by == by => (!sort.down).then_some(Self { by, down: true }),
            _ => Some(Self { by, down: false }),
        }
    }

    /// Problems that are equal in the column keep their usual order.
    pub fn arrange(self, rows: &mut [usize], items: &[Problem]) {
        rows.sort_by(|&a, &b| {
            let order = self.by.compare(&items[a], &items[b]);
            if self.down { order.reverse() } else { order }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::ProblemCode;

    fn sample() -> Vec<Problem> {
        [
            ("b.rs", "error", "Zebra", Some("rustc"), Some("E2")),
            ("a.rs", "warn", "apple", Some("Lint"), None),
            ("a.rs", "info", "Mango", None, Some("E1")),
            ("a.rs", "warn", "apple", Some("lint"), Some("e1")),
        ]
        .into_iter()
        .enumerate()
        .map(|(line, (path, severity, message, source, code))| Problem {
            path: path.into(),
            line: 9 - line,
            severity: severity.into(),
            message: message.into(),
            source: source.map(Into::into),
            code: code.map(|value| ProblemCode {
                value: value.into(),
                target: None,
            }),
            ..Default::default()
        })
        .collect()
    }

    #[test]
    fn columns_sort_without_case_and_keep_the_order_of_equal_rows() {
        let items = sample();
        let sorted = |by, down| {
            let mut rows = vec![0, 1, 3, 2];
            Sort { by, down }.arrange(&mut rows, &items);
            rows
        };
        assert_eq!(sorted(Column::Message, false), [1, 3, 2, 0]);
        assert_eq!(sorted(Column::Message, true), [0, 2, 1, 3]);
        assert_eq!(sorted(Column::Severity, true), [2, 1, 3, 0]);
        assert_eq!(sorted(Column::File, false), [3, 2, 1, 0]);
        assert_eq!(sorted(Column::Source, false), [2, 1, 3, 0]);
        // A code without a source is not in the column, so it does not count.
        assert_eq!(sorted(Column::Code, false), [2, 1, 3, 0]);
    }

    #[test]
    fn a_header_goes_up_then_down_then_back() {
        let up = Sort::clicked(None, Column::File);
        assert_eq!(up.map(|sort| sort.down), Some(false));
        let down = Sort::clicked(up, Column::File);
        assert_eq!(down.map(|sort| sort.down), Some(true));
        assert_eq!(Sort::clicked(down, Column::File), None);
        let other = Sort::clicked(down, Column::Code);
        assert_eq!(
            other.map(|sort| (sort.by, sort.down)),
            Some((Column::Code, false))
        );
    }
}
