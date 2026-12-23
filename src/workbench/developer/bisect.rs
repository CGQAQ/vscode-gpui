//! Finds the extension that causes a problem: half of them are off, and the
//! answer to one question says in which half to look next.

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Bisect {
    ids: Vec<String>,
    /// The extension is in here. The ones from `mid` on are off.
    low: usize,
    high: usize,
    mid: usize,
}

#[derive(Debug, PartialEq)]
pub(super) enum Found {
    Extension(String),
    /// The problem is there although all of them are off.
    Nothing,
}

impl Bisect {
    /// First all are off: that tells whether an extension causes it at all.
    pub fn new(ids: Vec<String>) -> Self {
        let high = ids.len();
        Self {
            ids,
            low: 0,
            high,
            mid: 0,
        }
    }

    pub fn off(&self) -> &[String] {
        &self.ids[self.mid..self.high]
    }

    /// About how often it asks.
    pub fn rounds(count: usize) -> u32 {
        2 + count.max(1).ilog2()
    }

    pub fn next(&self, bad: bool) -> Result<Self, Found> {
        if bad && self.off().len() == self.ids.len() {
            return Err(Found::Nothing);
        }
        if self.high - self.low <= 1 {
            return Err(match self.ids.get(self.low) {
                Some(id) if !bad => Found::Extension(id.clone()),
                _ => Found::Nothing,
            });
        }
        // Still bad: it is one of those that are on.
        let (low, high) = match bad {
            true => (self.low, self.mid),
            false => (self.mid, self.high),
        };
        Ok(Self {
            ids: self.ids.clone(),
            low,
            high,
            mid: (low + high) / 2,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The questions until the end, for a problem that needs `cause`.
    fn search(count: usize, cause: Option<usize>, always: bool) -> (Found, u32) {
        let ids: Vec<_> = (0..count).map(|n| format!("a.b{n}")).collect();
        let cause = cause.map(|n| ids[n].clone());
        let mut state = Bisect::new(ids);
        for round in 1.. {
            let on = |id: &String| !state.off().contains(id);
            let bad = always || cause.as_ref().is_some_and(on);
            match state.next(bad) {
                Ok(next) => state = next,
                Err(found) => return (found, round),
            }
        }
        unreachable!()
    }

    #[test]
    fn every_extension_is_found_in_the_promised_number_of_rounds() {
        for count in 1..20 {
            for cause in 0..count {
                let (found, rounds) = search(count, Some(cause), false);
                assert_eq!(found, Found::Extension(format!("a.b{cause}")));
                let most = Bisect::rounds(count) + 1;
                assert!(rounds <= most, "{count} {cause}: {rounds} of {most}");
            }
        }
    }

    #[test]
    fn a_problem_without_extensions_ends_after_the_first_question() {
        assert_eq!(search(9, None, true), (Found::Nothing, 1));
        assert_eq!(search(0, None, true), (Found::Nothing, 1));
        assert_eq!(search(0, None, false), (Found::Nothing, 1));
    }

    #[test]
    fn an_answer_that_contradicts_the_others_names_nobody() {
        // With both on it was fine, and the last one alone does not change it.
        let state = Bisect::new(vec!["a.x".into(), "a.y".into()]);
        let state = state.next(false).unwrap();
        assert_eq!(state.off(), ["a.y"]);
        let state = state.next(true).unwrap();
        assert_eq!(state.off(), ["a.x"]);
        assert_eq!(state.next(true), Err(Found::Nothing));
    }
}
