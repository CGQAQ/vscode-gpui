//! Finds commands about the same things when their names do not match. Words
//! that few commands have count more than common ones.
use std::collections::HashMap;

const LEAST: f64 = 0.5;
const MOST: usize = 5;

/// Words of at least three letters, and the parts of words in camel case.
fn terms(text: &str) -> HashMap<String, f64> {
    let mut terms = HashMap::new();
    let mut add = |word: &str| *terms.entry(word.to_lowercase()).or_default() += 1.;
    for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        let plain = word.chars().all(char::is_alphanumeric);
        if !plain || word.chars().count() < 3 || !word.starts_with(char::is_alphabetic) {
            continue;
        }
        add(word);
        let mut start = 0;
        let mut parts = vec![];
        let mut before = ' ';
        for (at, c) in word.char_indices() {
            if before.is_ascii_lowercase() && c.is_ascii_uppercase() {
                parts.push(&word[start..at]);
                start = at;
            }
            before = c;
        }
        if start > 0 {
            parts.push(&word[start..]);
        }
        let long = |part: &&&str| part.chars().filter(|c| c.is_alphabetic()).count() > 2;
        parts.iter().filter(long).for_each(|part| add(part));
    }
    terms
}

/// The most similar texts with a score between zero and one.
pub fn best(typed: &str, texts: &[&str]) -> Vec<(usize, f64)> {
    let typed = terms(typed);
    if typed.is_empty() {
        return vec![];
    }
    let texts: Vec<_> = texts.iter().map(|text| terms(text)).collect();
    let rare = |word: &str| {
        let count = texts.iter().filter(|text| text.contains_key(word)).count();
        match count {
            0 => 0.,
            count => ((texts.len() + 1) as f64 / count as f64).ln(),
        }
    };
    let weights: Vec<_> = (typed.iter())
        .map(|(word, count)| (word, count * rare(word).powi(2)))
        .filter(|(_, weight)| *weight > 0.)
        .collect();
    let score = |text: &HashMap<String, f64>| -> f64 {
        let part = |(word, weight): &(&String, f64)| text.get(*word).map(|count| count * weight);
        weights.iter().filter_map(part).sum()
    };
    let mut found: Vec<_> = texts.iter().map(score).enumerate().collect();
    found.retain(|(_, score)| *score > 0.);
    found.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let most = found.first().map_or(1., |first| first.1);
    found.iter_mut().for_each(|(_, score)| *score /= most);
    found.retain(|(_, score)| *score > LEAST);
    found.truncate(MOST);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_words_find_commands_in_any_order() {
        let titles = [
            "View: Split Editor Down",
            "View: Close Editor",
            "File: Save Without Formatting",
            "Format Document",
            "View: Toggle Side Bar",
        ];
        let found = |typed| {
            let found = best(typed, &titles);
            found.iter().map(|(ix, _)| *ix).collect::<Vec<_>>()
        };
        assert_eq!(found("editor split"), [0]);
        assert_eq!(found("formatting off"), [2]);
        assert_eq!(found("view"), [0, 1, 4]);
        assert_eq!(found("ed"), [0; 0]);
        assert_eq!(found("nothing here"), [0; 0]);
        assert_eq!(best("anything", &[]), []);
    }

    #[test]
    fn camel_case_counts_as_words() {
        let found = terms("openGitStash x1 a_b");
        let mut words: Vec<_> = found.keys().map(String::as_str).collect();
        words.sort();
        assert_eq!(words, ["git", "open", "opengitstash", "stash"]);
    }
}
