//! Indentation belongs to the text model. Changing it need not edit a file
//! or change the settings for another editor.
use super::*;
use gpui_kit::component::input::TabSize;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Indent {
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub indent_size: Option<usize>,
}

impl Indent {
    pub fn editor(self) -> TabSize {
        TabSize {
            tab_size: if self.insert_spaces {
                self.step()
            } else {
                self.tab_size
            },
            hard_tabs: !self.insert_spaces,
        }
    }
    pub fn step(self) -> usize {
        self.indent_size.unwrap_or(self.tab_size)
    }

    // Follow Code - OSS indentationGuesser: vote from whitespace deltas
    // between adjacent nonblank lines, ignoring likely column alignments.
    pub fn detect(mut self, text: &str) -> Self {
        let (mut tabs, mut spaces) = (0, 0);
        let mut votes = [0; 9];
        let mut prev: &str = "";
        let mut last_prefix: &str = "";
        for row in text.split('\n').take(10_000) {
            let row = row.trim_end_matches('\r');
            let prefix = leading(row);
            if prefix.len() == row.len() {
                continue;
            }
            if prefix.contains('\t') {
                tabs += 1;
            } else if prefix.len() > 1 {
                spaces += 1;
            }
            let common = prefix
                .bytes()
                .zip(last_prefix.bytes())
                .take_while(|(x, y)| x == y)
                .count();
            let a = &last_prefix[common..];
            let b = &prefix[common..];
            let units = |s: &str| {
                let t = s.bytes().filter(|&v| v == b'\t').count();
                (t, s.len() - t)
            };
            let ((at, aspace), (bt, bspace)) = (units(a), units(b));
            if (at == 0 || aspace == 0) && (bt == 0 || bspace == 0) {
                let dt = at.abs_diff(bt);
                let ds = aspace.abs_diff(bspace);
                let is_blank = |line: &str, at: usize| line.encode_utf16().nth(at) == Some(32);
                if dt == 0
                    && ds > 0
                    && bspace > 0
                    && prev.ends_with(',')
                    && is_blank(prev, bspace - 1)
                    && !is_blank(row, bspace)
                    && !(self.insert_spaces && ds == self.tab_size)
                {
                    continue;
                }
                if (dt == 0 || ds.is_multiple_of(dt))
                    && let Some(n) = votes.get_mut(ds / dt.max(1))
                {
                    *n += 1;
                }
            }
            prev = row;
            last_prefix = prefix;
        }
        if tabs != spaces {
            self.insert_spaces = spaces > tabs;
        }
        if self.insert_spaces {
            let mut best = 0;
            for n in [2, 4, 6, 8, 3, 5, 7] {
                if votes[n] > best {
                    self.tab_size = n;
                    best = votes[n];
                }
            }
            if self.tab_size == 4 && votes[2] > 0 && votes[2] * 3 >= votes[4] * 2 {
                self.tab_size = 2;
            }
        }
        self
    }
}

pub fn leading(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Defaults {
    pub style: Indent,
    pub detect: bool,
    pub fixed: Fixed,
}

/// What a notebook says about all of its cells. It counts more than the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fixed {
    pub tab_size: Option<usize>,
    pub indent_size: Option<usize>,
    pub insert_spaces: Option<bool>,
}

impl Defaults {
    pub fn resolve(self, text: &str) -> Indent {
        let found = if self.detect {
            self.style.detect(text)
        } else {
            self.style
        };
        Indent {
            tab_size: self.fixed.tab_size.unwrap_or(found.tab_size),
            insert_spaces: self.fixed.insert_spaces.unwrap_or(found.insert_spaces),
            indent_size: self.fixed.indent_size.or(found.indent_size),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: Indent = Indent {
        tab_size: 4,
        insert_spaces: true,
        indent_size: None,
    };

    #[test]
    fn detects_indentation_without_counting_blanks_or_alignment_as_extra_depth() {
        assert_eq!(BASE.detect("if ok {\n  a()\n     \n  b()\n}\n").tab_size, 2);
        assert_eq!(BASE.detect("const a = 42,\n      b = 3;\n"), BASE);
        assert!(BASE.detect("a\n\tfoo\n\t\tbar\n\tbaz\n").editor().hard_tabs);
        assert_eq!(BASE.detect("x\n   a\n      b\n   c").tab_size, 3);
        assert_eq!(BASE.detect("a\n b\n"), BASE);
        assert_eq!(BASE.detect(&("\n".repeat(10_000) + "  two\n")), BASE);
        assert_eq!(
            Defaults {
                style: BASE,
                detect: false,
                fixed: Fixed::default(),
            }
            .resolve("\titem"),
            BASE
        );
    }
}
