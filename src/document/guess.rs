//! Guesses the language of a text by how it begins, and by words and signs that
//! are frequent in some languages. This is a small table, not a trained model.
use regex::Regex;
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};

/// As much as Code - OSS looks at.
const SAMPLE: usize = 10_000;
/// What the best language needs, and how much more than the next one.
const LEAST: f64 = 8.;
const MARGIN: f64 = 1.12;
/// What makes one language out of another, such as TypeScript.
const NEED: f64 = 6.;
/// The same word doesn't count more often.
const MOST: usize = 8;

/// The most that a bias can add.
pub type Biases = BTreeMap<String, f64>;

struct Mark {
    text: String,
    /// Only at the start or at the end of a line.
    line: bool,
    end: bool,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Mark {
    fn new(source: &str) -> Self {
        let text = source.replace('_', " ").replace("\\t", "\t");
        let after = text.strip_prefix('^').filter(|rest| !rest.is_empty());
        let line = after.is_some();
        let text = after.unwrap_or(&text);
        let closes = |c: char| is_word(c) || matches!(c, ':' | ';' | ']');
        let before = text.strip_suffix('$').filter(|rest| rest.ends_with(closes));
        Self {
            line,
            end: before.is_some(),
            text: before.unwrap_or(text).into(),
        }
    }

    fn count(&self, text: &str) -> usize {
        let first = self.text.starts_with(is_word);
        let last = self.text.ends_with(is_word);
        let fits = |&(at, _): &(usize, &str)| {
            let before = text[..at].chars().next_back().unwrap_or('\n');
            let after = text[at + self.text.len()..].chars().next();
            let after = after.unwrap_or('\n');
            (!self.line || before == '\n')
                && (!self.end || after == '\n')
                && !(first && is_word(before))
                && !(last && is_word(after))
        };
        text.match_indices(self.text.as_str())
            .filter(fits)
            .take(MOST)
            .count()
    }
}

struct Language {
    id: &'static str,
    parent: Option<&'static str>,
    /// Marks with their weight.
    marks: Vec<(usize, f64)>,
    forms: Vec<Regex>,
    /// The lines that this language is made of.
    shape: Option<fn(&str) -> bool>,
}

struct Table {
    marks: Vec<Mark>,
    /// How much a mark says, by how few languages have it.
    value: Vec<f64>,
    languages: Vec<Language>,
}

/// The number of marks and forms that are in a text.
struct Found<'a> {
    text: &'a str,
    counts: Vec<usize>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(include_str!("guess/words.txt")));

fn pattern(source: &str) -> Regex {
    Regex::new(source).unwrap()
}

fn forms(id: &str) -> Vec<Regex> {
    let all: &[&str] = match id {
        "typescript" => &[
            r"\(\w+\??: \w",
            r"\b(?:const|let|var) \w+: \w",
            r"\): [\w{<]",
            r"(?m)^\s*(?:private|public|protected|readonly) (?:\w+ )*\w+[(:?=]",
        ],
        _ => &[],
    };
    all.iter().map(|source| pattern(source)).collect()
}

fn yaml(line: &str) -> bool {
    static ENTRY: LazyLock<Regex> =
        LazyLock::new(|| pattern(r#"^\s*(- )*("[^"]+"|'[^']+'|[\w.$/ -]+):(\s|$)"#));
    let start = line.trim_start();
    let item = start.strip_prefix("- ");
    let item = item.is_some_and(|rest| rest.starts_with(|c: char| !c.is_whitespace()));
    line.starts_with("---")
        || start.starts_with('#')
        || ENTRY.is_match(line) && !line.ends_with([';', '{', ',', '('])
        || item && !line.ends_with([';', '{', ','])
}

fn ini(line: &str) -> bool {
    static ENTRY: LazyLock<Regex> =
        LazyLock::new(|| pattern(r#"^\s*(\[[^\]]+\]+|[\w.$" -]+\s*=.*|[;#].*)$"#));
    ENTRY.is_match(line) && !line.ends_with([';', '{', '('])
}

fn makefile(line: &str) -> bool {
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^([\w.$()%/ -]+:([^:]|$)|\t|[\w.]+\s*[:?+]?=|#|ifn?eq|endif|else)")
    });
    ENTRY.is_match(line) && !line.ends_with([';', '{'])
}

impl Table {
    fn new(source: &'static str) -> Self {
        let mut all = Self {
            marks: vec![],
            value: vec![],
            languages: vec![],
        };
        let mut known = HashMap::new();
        let mut spread = vec![];
        for line in source.lines().filter(|line| !line.starts_with('#')) {
            let (name, words) = line.split_once(": ").unwrap();
            let (id, parent) = match name.split_once(" < ") {
                Some((id, parent)) => (id, Some(parent)),
                None => (name, None),
            };
            let mut weight = 1.;
            let mut marks: Vec<(usize, f64)> = vec![];
            for word in words.split(' ').filter(|word| !word.is_empty()) {
                if word == "|" && weight == 1. {
                    weight = 3.;
                    continue;
                }
                let at = *known.entry(word).or_insert_with(|| {
                    all.marks.push(Mark::new(word));
                    spread.push(0.);
                    spread.len() - 1
                });
                match marks.iter_mut().find(|(old, _)| *old == at) {
                    Some(old) => old.1 = weight,
                    None => {
                        marks.push((at, weight));
                        spread[at] += f64::from(parent.is_none());
                    }
                }
            }
            all.languages.push(Language {
                id,
                parent,
                marks,
                forms: forms(id),
                shape: match id {
                    "yaml" => Some(yaml),
                    "ini" => Some(ini),
                    "makefile" => Some(makefile),
                    _ => None,
                },
            });
        }
        let roots = all.languages.iter().filter(|one| one.parent.is_none());
        let total = roots.count() as f64;
        let value = |spread: f64| (total / spread.max(1.)).ln() / total.ln();
        all.value = spread.into_iter().map(value).collect();
        all
    }

    fn sum(&self, language: &Language, found: &Found) -> f64 {
        let times = |count: usize| match count {
            0 => 0.,
            count => 1. + (count as f64).log2(),
        };
        let marks = language.marks.iter().map(|&(at, weight)| {
            let value = language.parent.map_or(self.value[at], |_| 1.);
            weight * times(found.counts[at]) * value
        });
        let forms = language.forms.iter();
        let forms = forms.map(|form| 5. * times(form.find_iter(found.text).take(MOST).count()));
        marks.chain(forms).sum()
    }

    /// The most likely language that is a kind of this one.
    fn kind(&self, id: &str, found: &Found) -> Option<(&'static str, f64)> {
        static REACT: LazyLock<Regex> =
            LazyLock::new(|| pattern(r#"className=|=\{|from ['"]react['"]|React\."#));
        let sure = |language: &Language| {
            if language.id.ends_with("react") {
                return REACT.is_match(found.text);
            }
            let marks = language.marks.iter();
            marks.filter(|(at, _)| found.counts[*at] > 0).count() > 1
                || language.forms.iter().any(|form| form.is_match(found.text))
        };
        let kinds = self.languages.iter().filter(|one| one.parent == Some(id));
        let kinds = kinds.map(|language| (language, self.sum(language, found)));
        let kinds = kinds.filter(|(language, sum)| *sum >= NEED && sure(language));
        let (best, sum) = kinds.max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some((best.id, sum))
    }

    /// Each language with what its marks and the shape of the lines tell.
    fn scores(&self, text: &str) -> Vec<(&'static str, f64)> {
        let (text, fenced) = unfenced(text);
        let found = Found {
            text: &text,
            counts: self.marks.iter().map(|mark| mark.count(&text)).collect(),
        };
        let lines: Vec<_> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let roots = self.languages.iter().filter(|one| one.parent.is_none());
        let scores = roots.map(|language| {
            let (mut id, mut sum) = (language.id, self.sum(language, &found));
            if fenced && id == "markdown" {
                sum += 20.;
            }
            if let Some(shape) = language.shape {
                let count = lines.iter().filter(|line| shape(line)).count();
                let part = count as f64 / lines.len().max(1) as f64;
                sum = match part - 0.5 {
                    ..0. => sum * part / 2.,
                    // Many languages have lines like these.
                    more if id == "makefile" => sum + 16. * more.powi(3),
                    more => sum + 16. * more,
                };
            }
            while let Some((kind, more)) = self.kind(id, &found) {
                id = kind;
                sum += more.min(30.) * 0.6;
            }
            (id, sum)
        });
        scores.collect()
    }
}

/// Markdown without the code in it, and whether there was some.
fn unfenced(text: &str) -> (Cow<'_, str>, bool) {
    let is_fence = |line: &str| {
        let line = line.trim_start();
        line.starts_with("```") || line.starts_with("~~~")
    };
    if !text.lines().any(is_fence) {
        return (text.into(), false);
    }
    let mut inside = false;
    let lines = text.lines().filter(|line| {
        let fence = is_fence(line);
        inside ^= fence;
        fence || !inside
    });
    let rest = lines.collect::<Vec<_>>().join("\n");
    let fenced = rest != text;
    (rest.into(), fenced)
}

/// What the first line of a script names.
fn interpreter(line: &str) -> Option<&'static str> {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^#!\s*(?:\S*/)?(?:env\s+(?:-S\s+)?)?([A-Za-z]+)"));
    Some(match NAME.captures(line)?.get(1)?.as_str() {
        "sh" | "bash" | "zsh" | "ksh" | "dash" => "shellscript",
        "node" => "javascript",
        "deno" | "bun" => "typescript",
        "python" => "python",
        "perl" => "perl",
        "ruby" => "ruby",
        "php" => "php",
        "lua" => "lua",
        "make" => "makefile",
        "groovy" => "groovy",
        "julia" => "julia",
        "Rscript" => "r",
        "coffee" => "coffeescript",
        "pwsh" => "powershell",
        _ => return None,
    })
}

/// A text whose beginning leaves no doubt.
fn known(text: &str, whole: bool) -> Option<&'static str> {
    static STARTS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        let all = [
            (r"^<\?xml\s", "xml"),
            (r"^<\?php\b", "php"),
            (r"(?i)^<(!doctype html|html)\b", "html"),
            (r"^diff --git |^(--- |Index: ).*\n(.*\n)?\+\+\+ ", "diff"),
            (r"(?i)^@echo off\b", "bat"),
        ];
        all.map(|(source, id)| (pattern(source), id)).into()
    });
    static FRONT: LazyLock<Regex> = LazyLock::new(|| pattern(r"^---\n(?s:.*?)\n---\n\s*([^\n]*)"));
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(-|[\w-]+:|$)"));
    let start = text.trim_start();
    let script = interpreter(start.lines().next()?);
    let starts = || STARTS.iter().find(|(start_of, _)| start_of.is_match(start));
    let front = || {
        let rest = FRONT.captures(start)?;
        (!ENTRY.is_match(&rest[1])).then_some("markdown")
    };
    script
        .or_else(|| starts().map(|(_, id)| *id))
        .or_else(|| json(start, whole))
        .or_else(front)
}

/// Whether this is JSON, as far as the text goes.
fn json(text: &str, whole: bool) -> Option<&'static str> {
    static TEXT: LazyLock<Regex> = LazyLock::new(|| pattern(r#"^"(?:[^"\\\n]|\\.)*("|$)"#));
    static VALUE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(true|false|null|-?\d[\d.eE+-]*)"));
    #[derive(Clone, Copy, PartialEq)]
    enum Want {
        Key,
        Value,
        End,
    }
    if !text.starts_with(['{', '[']) {
        return None;
    }
    let mut rest = text;
    let mut notes = false;
    let mut open = vec![];
    let mut want = Want::Value;
    let mut skip = |rest: &mut &str| loop {
        *rest = rest.trim_start();
        let end = match rest.get(..2) {
            Some("//") => rest.find('\n'),
            Some("/*") => rest.find("*/").map(|at| at + 2),
            _ => return,
        };
        notes = true;
        *rest = &rest[end.unwrap_or(rest.len())..];
    };
    loop {
        skip(&mut rest);
        let Some(c) = rest.chars().next() else {
            let done = !whole || open.is_empty();
            return done.then_some(if notes { "jsonc" } else { "json" });
        };
        if want == Want::End && open.is_empty() {
            return None;
        }
        match c {
            '"' => {
                let end = TEXT.find(rest)?.end();
                rest = &rest[end..];
                match want {
                    Want::Key => {
                        skip(&mut rest);
                        if !rest.is_empty() {
                            rest = rest.strip_prefix(':')?;
                            want = Want::Value;
                        }
                    }
                    Want::Value => want = Want::End,
                    Want::End => return None,
                }
            }
            '{' | '[' => {
                if want != Want::Value {
                    return None;
                }
                rest = &rest[1..];
                skip(&mut rest);
                let (close, next) = match c {
                    '{' => ('}', Want::Key),
                    _ => (']', Want::Value),
                };
                match rest.strip_prefix(close) {
                    Some(after) => (rest, want) = (after, Want::End),
                    None => {
                        open.push(close);
                        want = next;
                    }
                }
            }
            '}' | ']' => {
                if want != Want::End || open.pop() != Some(c) {
                    return None;
                }
                rest = &rest[1..];
            }
            ',' => {
                if want != Want::End {
                    return None;
                }
                rest = &rest[1..];
                skip(&mut rest);
                let close = *open.last()?;
                want = match close {
                    _ if rest.starts_with(close) => Want::End,
                    '}' => Want::Key,
                    _ => Want::Value,
                };
            }
            _ => {
                if want != Want::Value {
                    return None;
                }
                let Some(found) = VALUE.find(rest) else {
                    // The sample can end within a word.
                    return (!whole && rest.len() < 20).then_some("json");
                };
                rest = &rest[found.end()..];
                want = Want::End;
            }
        }
    }
}

/// The language of a text, if there is little doubt. Biases are for languages
/// that are used here. They help with short texts, or decide if they come first.
pub fn guess(text: &str, biases: &Biases, first: bool) -> Option<&'static str> {
    let end = text.char_indices().nth(SAMPLE).map(|(at, _)| at);
    let sample = &text[..end.unwrap_or(text.len())];
    let sample = match sample.contains('\r') {
        true => Cow::from(sample.replace("\r\n", "\n")),
        false => sample.into(),
    };
    if let Some(id) = known(&sample, end.is_none()) {
        return Some(id);
    }
    let scores = TABLE.scores(&sample);
    let pick = |least: f64, scores: Vec<(&'static str, f64)>| {
        let mut scores = scores;
        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
        let (id, best) = scores[0];
        (id != "plaintext" && best >= least && best >= scores[1].1 * MARGIN).then_some(id)
    };
    let usual = || pick(LEAST, scores.clone());
    let biased = || {
        let more = |&(id, score): &(&'static str, f64)| {
            // A bias alone says nothing about the text.
            let bias = biases.get(id).copied().unwrap_or_default() / 2.;
            (id, score + bias.min(score))
        };
        (!biases.is_empty()).then(|| pick(LEAST, scores.iter().map(more).collect()))?
    };
    if first {
        biased().or_else(usual)
    } else {
        usual().or_else(biased)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Option<&'static str> {
        guess(text, &Biases::new(), false)
    }

    #[test]
    fn the_beginning_can_be_enough() {
        for (text, id) in [
            ("#!/usr/bin/env python3\n", "python"),
            ("#!/usr/bin/env -S node --test\n", "javascript"),
            ("#! /bin/bash -e\n", "shellscript"),
            ("<?xml version=\"1.0\"?>\n<a/>", "xml"),
            ("\n<!DOCTYPE html>\n", "html"),
            ("diff --git a/x b/x\n", "diff"),
            ("--- a/x\n+++ b/x\n@@ -1 +1 @@\n", "diff"),
            ("@ECHO OFF\r\nset A=1\r\n", "bat"),
            (
                "---\ntitle: Birds\n---\n\nA text about birds.\n",
                "markdown",
            ),
        ] {
            assert_eq!(plain(text), Some(id), "{text}");
        }
        assert_eq!(plain("#!/usr/bin/env unknown\n"), None);
        assert_ne!(plain("---\na: 1\n---\nb: 2\n"), Some("markdown"));
    }

    #[test]
    fn json_has_to_be_json() {
        for text in [
            "{}",
            "[1, -2.5e3, true, null, \"a\\\"b\"]",
            "{\n  \"a\": { \"b\": [] },\n  \"c\": \"d\"\n}\n",
        ] {
            assert_eq!(json(text, true), Some("json"), "{text}");
        }
        for text in ["{ \"a\": 1, // one\n }", "/* no */[1]", "[1, /* 2 */ 3,]"] {
            let found = json(text, true);
            assert_eq!(found.is_some(), text.starts_with(['{', '[']), "{text}");
            assert!(found.is_none_or(|id| id == "jsonc"));
        }
        for text in [
            "{ a: 1 }",
            "{\"a\" 1}",
            "[1] 2",
            "{\"a\": 1",
            "[1}",
            "[section]",
        ] {
            assert_eq!(json(text, true), None, "{text}");
        }
        // The rest of a long text is not known.
        assert_eq!(json("{\"a\": [1, {\"b", false), Some("json"));
        assert_eq!(json("{\"a\": tr", false), Some("json"));
    }

    #[test]
    fn frequent_words_tell_the_language() {
        for (id, text) in [
            (
                "rust",
                "use std::fs;\n\nfn main() {\n    let mut all = vec![];\n    for name in [\"a\"] {\n        all.push(fs::read(name).unwrap());\n    }\n    println!(\"{}\", all.len());\n}\n",
            ),
            (
                "python",
                "import sys\n\ndef read(path):\n    with open(path) as file:\n        return file.read()\n\nif __name__ == '__main__':\n    print(read(sys.argv[1]))\n",
            ),
            (
                "javascript",
                "const fs = require('fs');\n\nfunction read(path) {\n  return fs.readFileSync(path, 'utf8');\n}\n\nmodule.exports = { read };\nconsole.log(read('a.txt') === undefined);\n",
            ),
            (
                "typescript",
                "interface Bird {\n  name: string;\n  size?: number;\n}\n\nexport function find(birds: Bird[], name: string): Bird | undefined {\n  return birds.find(bird => bird.name === name);\n}\n",
            ),
            (
                "typescriptreact",
                "import React from 'react';\n\ninterface Props { name: string; }\n\nexport function Bird({ name }: Props): JSX.Element {\n  return <div className=\"bird\">{name}</div>;\n}\n",
            ),
            (
                "go",
                "package main\n\nimport \"fmt\"\n\nfunc main() {\n\tname := \"bird\"\n\tif err := save(name); err != nil {\n\t\tfmt.Println(err)\n\t}\n}\n",
            ),
            (
                "java",
                "import java.util.List;\n\npublic class Birds {\n    private final List<String> names;\n\n    public static void main(String[] args) {\n        System.out.println(args.length);\n    }\n}\n",
            ),
            (
                "cpp",
                "#include <iostream>\n#include <vector>\n\nint main() {\n    std::vector<int> all;\n    for (auto one : all) std::cout << one << std::endl;\n    return 0;\n}\n",
            ),
            (
                "sql",
                "CREATE TABLE birds (id INT PRIMARY KEY, name VARCHAR(20) NOT NULL);\nINSERT INTO birds VALUES (1, 'Wren');\nSELECT name FROM birds WHERE id = 1 ORDER BY name;\n",
            ),
            (
                "css",
                "body {\n  margin: 0;\n  color: #fff;\n}\n\n.bird:hover {\n  display: flex;\n  padding: 4px;\n}\n",
            ),
            (
                "yaml",
                "name: Test\non: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: npm test\n",
            ),
            (
                "dockerfile",
                "FROM node:20\nWORKDIR /app\nCOPY . .\nRUN npm ci\nCMD [\"node\", \"index.js\"]\n",
            ),
            (
                "markdown",
                "# Birds\n\nSome birds, and [where they live](places.md):\n\n- the wren\n- the robin\n\n```js\nconst wren = require('wren');\n```\n",
            ),
            (
                "ruby",
                "require 'json'\n\nclass Bird\n  attr_accessor :name\n\n  def initialize(name)\n    @name = name\n  end\nend\n\nputs Bird.new('Wren').name\n",
            ),
        ] {
            assert_eq!(plain(text), Some(id), "{text}");
            assert_eq!(plain(&text.replace('\n', "\r\n")), Some(id));
        }
    }

    #[test]
    fn other_texts_keep_their_language() {
        for text in [
            "",
            "\n",
            "Hello",
            "Milk, bread and butter.\nCall the garage about the car.\n",
            "I'm not sure that they will come. If they do, we have to buy more for them.\n",
        ] {
            assert_eq!(plain(text), None, "{text}");
        }
    }

    #[test]
    fn languages_that_are_used_here_help_with_short_texts() {
        let text = "import os\nimport sys\n";
        assert_eq!(plain(text), None);
        let biases = |id: &str| Biases::from([(id.into(), 16.)]);
        assert_eq!(guess(text, &biases("python"), false), Some("python"));
        assert_eq!(guess(text, &biases("css"), false), None);
        assert_eq!(guess("Hello", &biases("python"), true), None);
    }

    #[test]
    fn every_language_of_the_table_exists() {
        for language in &TABLE.languages {
            assert!(!language.marks.is_empty());
            let parent = language.parent;
            assert!(parent.is_none_or(|id| TABLE.languages.iter().any(|one| one.id == id)));
        }
        assert!(TABLE.languages.len() > 40);
    }
}
