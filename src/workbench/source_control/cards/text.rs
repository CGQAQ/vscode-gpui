//! The message of a commit as Markdown, in the way of VS Code: each line stays
//! a line, tags are only text, and there are no pictures.
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Blank,
    Fenced,
    Indented,
}

/// The sign of a line that starts a block of code, how long it is, and what
/// follows.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let rest = line.trim_start_matches(' ');
    let sign = rest.chars().next().filter(|c| "`~".contains(*c))?;
    let after = rest.trim_start_matches(sign);
    let size = rest.len() - after.len();
    (line.len() - rest.len() <= 3 && size >= 3).then_some((sign, size, after))
}

/// Whether `<` starts an address and not a tag.
fn is_link(rest: &str) -> bool {
    let Some((inner, _)) = rest.split_once('>') else {
        return false;
    };
    if inner.contains(|c: char| c.is_whitespace() || c == '<') {
        return false;
    }
    let is_scheme = |scheme: &str| {
        (2..=32).contains(&scheme.len())
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && (scheme.chars()).all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    };
    let is_mail = |(name, host): (&str, &str)| !name.is_empty() && !host.is_empty();
    inner.split_once(':').is_some_and(|(s, _)| is_scheme(s))
        || inner.split_once('@').is_some_and(is_mail)
}

fn without_tags(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(sign) = rest.chars().next() {
        let size = match sign {
            '\\' => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            '`' => {
                // Code goes on to as many of these signs as it started with.
                let open = rest.len() - rest.trim_start_matches('`').len();
                let mut at = open;
                loop {
                    let Some(next) = rest[at..].find('`') else {
                        break open;
                    };
                    let tail = &rest[at + next..];
                    let close = tail.len() - tail.trim_start_matches('`').len();
                    at += next + close;
                    if close == open {
                        break at;
                    }
                }
            }
            '<' => {
                let after = &rest[1..];
                let is_tag =
                    after.starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c));
                if is_tag && !is_link(after) {
                    out.push_str("&lt;");
                    rest = after;
                    continue;
                }
                1
            }
            sign => sign.len_utf8(),
        };
        out.push_str(&rest[..size]);
        rest = &rest[size..];
    }
    out
}

pub(super) fn markdown(message: &str) -> String {
    let mut open: Option<(char, usize)> = None;
    let message = message.replace("\r\n", "\n").replace('\r', "\n");
    let lines = message.split('\n').map(|line| {
        if let Some((sign, size)) = open {
            let end = fence(line).is_some_and(|(own, count, after)| {
                own == sign && count >= size && after.trim().is_empty()
            });
            if end {
                open = None;
            }
            return (Kind::Fenced, line.to_owned());
        }
        if let Some((sign, size, _)) = fence(line) {
            open = Some((sign, size));
            return (Kind::Fenced, line.to_owned());
        }
        if line.trim().is_empty() {
            (Kind::Blank, "&nbsp;".to_owned())
        } else if line.starts_with("    ") || line.starts_with('\t') {
            (Kind::Indented, line.to_owned())
        } else {
            (Kind::Text, without_tags(line))
        }
    });
    let lines: Vec<_> = lines.collect();
    let is_blank = |(kind, _): &&(Kind, String)| *kind == Kind::Blank;
    let start = lines.iter().take_while(is_blank).count();
    let end = lines.len() - lines[start..].iter().rev().take_while(is_blank).count();
    let lines = &lines[start..end];

    let mut out = String::with_capacity(message.len() + 8);
    let mut last = None;
    let mut blanks = 0;
    for (kind, line) in lines {
        if *kind == Kind::Blank {
            blanks += 1;
            continue;
        }
        let is_code = matches!(kind, Kind::Fenced | Kind::Indented) && last == Some(*kind);
        if is_code {
            // A block of code keeps its lines, also the empty ones.
            out.push_str(&"\n".repeat(blanks + 1));
        } else if last.is_some() {
            out.push_str(&"\n\n&nbsp;".repeat(blanks));
            out.push_str("\n\n");
        }
        out.push_str(line);
        (last, blanks) = (Some(*kind), 0);
    }
    out.replace("![", "&#33;&#91;")
}

/// The other people who made a commit, by their names and addresses.
pub(super) fn others(message: &str) -> Vec<(String, String)> {
    const KEY: &str = "co-authored-by:";
    let mut seen = BTreeSet::new();
    let person = |line: &str| {
        let is_key = line.get(..KEY.len())?.eq_ignore_ascii_case(KEY);
        let rest = line[KEY.len()..].trim().strip_suffix('>');
        let (name, email) = rest.filter(|_| is_key)?.split_once('<')?;
        let (name, email) = (name.trim(), email.trim());
        let is_right = !name.is_empty() && !email.is_empty() && !email.contains('>');
        is_right.then(|| (name.to_owned(), email.to_owned()))
    };
    let all = message.lines().filter_map(person);
    // A squashed commit repeats them.
    all.filter(|(_, email)| seen.insert(email.to_lowercase()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_text_outside_of_code_and_addresses() {
        for (text, shown) in [
            ("Fix the <div> wrapper", "Fix the &lt;div> wrapper"),
            ("Add <b>bold</b>", "Add &lt;b>bold&lt;/b>"),
            ("Generic Foo<T> type", "Generic Foo&lt;T> type"),
            (
                "Use `Promise<void>` and [#1](https://github.com/o/r/issues/1)",
                "Use `Promise<void>` and [#1](https://github.com/o/r/issues/1)",
            ),
            ("``a`<b>`` and `<b>", "``a`<b>`` and `&lt;b>"),
            (
                "See <https://example.com> and <a@b.com>, a < b",
                "See <https://example.com> and <a@b.com>, a < b",
            ),
            (r"Fix \<div> \\<b> \\\<i>", r"Fix \<div> \\&lt;b> \\\<i>"),
            ("Größe <ü> <b", "Größe <ü> &lt;b"),
        ] {
            assert_eq!(without_tags(text), shown);
        }
    }

    #[test]
    fn lines_and_blocks_of_code_stay() {
        for (text, shown) in [
            ("Subject", "Subject"),
            (
                "Subject\n\nFirst line\nsecond line\n\n\nLast <b> ![img](x)\n",
                "Subject\n\n&nbsp;\n\nFirst line\n\nsecond line\n\n&nbsp;\n\n&nbsp;\n\nLast &lt;b> &#33;&#91;img](x)",
            ),
            ("\r\nSubject\r\n  \r\nBody\r\n", "Subject\n\n&nbsp;\n\nBody"),
            (
                "Subject\n\n```\na<b>\n\nb\n```\n<b>",
                "Subject\n\n&nbsp;\n\n```\na<b>\n\nb\n```\n\n&lt;b>",
            ),
            (
                "Subject\n\n    first\n\n    second\n    \nBody",
                "Subject\n\n&nbsp;\n\n    first\n\n    second\n\n&nbsp;\n\nBody",
            ),
            (
                "~~~\n~~~example\nFoo<T>\n~~~",
                "~~~\n~~~example\nFoo<T>\n~~~",
            ),
            ("", ""),
            ("\n \n", ""),
        ] {
            assert_eq!(markdown(text), shown, "{text:?}");
        }
    }

    #[test]
    fn other_authors_are_there_once() {
        let text = "Pair up\n\nCo-authored-by: Ada L <ada@example.com>\nco-authored-by:  Bo <bo@example.com>  \nCo-Authored-By: Ada <ADA@example.com>\nCo-authored-by: Nobody\nCo-authored-by: <x@example.com>\nÄhnlich: Cy <cy@example.com>";
        let names = others(text);
        let names: Vec<_> = names.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["Ada L", "Bo"]);
    }
}
