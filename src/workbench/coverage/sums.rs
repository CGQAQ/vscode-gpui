//! How much of a file, a folder or a function ran, and how that is shown.
use crate::host::testing::{CoverageCount, CoverageFile};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Sums {
    pub statements: CoverageCount,
    pub functions: Option<CoverageCount>,
    pub branches: Option<CoverageCount>,
}

/// The number that stands for all three.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Method {
    Total,
    Statements,
    Least,
}

impl Method {
    pub fn read(value: &Value) -> Self {
        match value.as_str() {
            Some("statement") => Self::Statements,
            Some("minimum") => Self::Least,
            _ => Self::Total,
        }
    }
}

/// Nothing to run counts as covered.
pub(in crate::workbench) fn part(count: CoverageCount) -> f64 {
    if count.total == 0 {
        1.
    } else {
        count.covered as f64 / count.total as f64
    }
}

fn join(all: &mut Option<CoverageCount>, one: Option<CoverageCount>) {
    if let Some(one) = one {
        grow(all.get_or_insert_default(), one);
    }
}

fn grow(all: &mut CoverageCount, one: CoverageCount) {
    all.covered = all.covered.saturating_add(one.covered);
    all.total = all.total.saturating_add(one.total);
}

impl From<&CoverageFile> for Sums {
    fn from(file: &CoverageFile) -> Self {
        Self {
            statements: CoverageCount {
                covered: file.covered,
                total: file.total,
            },
            functions: file.functions,
            branches: file.branches,
        }
    }
}

impl Sums {
    pub fn add(&mut self, other: &Self) {
        grow(&mut self.statements, other.statements);
        join(&mut self.functions, other.functions);
        join(&mut self.branches, other.branches);
    }

    pub fn total(&self) -> f64 {
        let mut all = Some(self.statements);
        join(&mut all, self.functions);
        join(&mut all, self.branches);
        part(all.unwrap_or_default())
    }

    pub fn shown(&self, method: Method) -> f64 {
        match method {
            Method::Total => self.total(),
            Method::Statements => part(self.statements),
            Method::Least => [Some(self.statements), self.functions, self.branches]
                .into_iter()
                .flatten()
                .map(part)
                .fold(1., f64::min),
        }
    }

    /// One line each for statements, functions and branches.
    pub fn lines(&self) -> Vec<String> {
        [
            ("statements", Some(self.statements)),
            ("functions", self.functions),
            ("branches", self.branches),
        ]
        .into_iter()
        .filter_map(|(what, count)| Some(line(what, count?)))
        .collect()
    }
}

fn line(what: &str, count: CoverageCount) -> String {
    let CoverageCount { covered, total } = count;
    format!(
        "{covered}/{total} {what} covered ({})",
        percent(part(count), 2)
    )
}

pub(in crate::workbench) fn percent(value: f64, digits: usize) -> String {
    let text = format!("{:.digits$}", value * 100.);
    // Only complete coverage is 100%.
    if text == "100" && value < 1. - 1e-7 {
        return "99%".into();
    }
    format!("{text}%")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Grade {
    Red,
    Yellow,
    Green,
}

/// From how many percent on a color is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Limits([(Grade, f64); 3]);

impl Limits {
    pub fn read(value: &Value) -> Self {
        let limit = |name: &str, usual: f64| {
            let own = value[name].as_f64();
            own.filter(|own| (0. ..=100.).contains(own))
                .unwrap_or(usual)
                / 100.
        };
        Self([
            (Grade::Red, limit("red", 0.)),
            (Grade::Yellow, limit("yellow", 60.)),
            (Grade::Green, limit("green", 90.)),
        ])
    }

    /// The color with the closest limit below the value.
    pub fn grade(&self, value: f64) -> Grade {
        let below = self.0.iter().filter(|(_, at)| *at > 0. && value >= *at);
        below
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map_or(Grade::Red, |(grade, _)| *grade)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn count(covered: u64, total: u64) -> CoverageCount {
        CoverageCount { covered, total }
    }

    #[test]
    fn one_number_stands_for_statements_functions_and_branches() {
        let mut sums = Sums {
            statements: count(4, 6),
            functions: Some(count(2, 3)),
            branches: Some(count(1, 2)),
        };
        let shown = |sums: &Sums, name| percent(sums.shown(Method::read(&json!(name))), 2);
        assert_eq!(shown(&sums, "totalCoverage"), "63.64%");
        assert_eq!(shown(&sums, "statement"), "66.67%");
        assert_eq!(shown(&sums, "minimum"), "50.00%");
        assert_eq!(
            sums.lines(),
            [
                "4/6 statements covered (66.67%)",
                "2/3 functions covered (66.67%)",
                "1/2 branches covered (50.00%)"
            ]
        );
        sums.add(&Sums {
            statements: count(2, 2),
            ..Default::default()
        });
        assert_eq!(sums.statements, count(6, 8));
        assert_eq!(sums.functions, Some(count(2, 3)));
        let empty = Sums::default();
        assert_eq!(shown(&empty, "minimum"), "100.00%");
        assert_eq!(empty.lines(), ["0/0 statements covered (100.00%)"]);
    }

    #[test]
    fn only_complete_coverage_is_all_of_it() {
        assert_eq!(percent(1., 0), "100%");
        assert_eq!(percent(0.9999, 0), "99%");
        assert_eq!(percent(0.994, 0), "99%");
        assert_eq!(percent(0.5, 2), "50.00%");
    }

    #[test]
    fn the_closest_limit_below_gives_the_color() {
        let usual = Limits::read(&json!({}));
        let grades = |limits: Limits| [0., 0.59, 0.6, 0.89, 0.9, 1.].map(|at| limits.grade(at));
        use Grade::*;
        assert_eq!(grades(usual), [Red, Red, Yellow, Yellow, Green, Green]);
        // A limit alone changes only its own color, also when out of order.
        let own = Limits::read(&json!({"green": 50, "yellow": 200}));
        assert_eq!(grades(own), [Red, Green, Yellow, Yellow, Yellow, Yellow]);
    }
}
