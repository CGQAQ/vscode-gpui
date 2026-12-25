//! How a program ended that ran in a terminal, and what there is to say.
use portable_pty::CommandBuilder;
use std::time::{Duration, Instant};

/// A shell that ends so soon could not start.
const START: Duration = Duration::from_millis(500);

/// The program of a terminal while it runs.
pub(super) struct Run {
    line: String,
    began: Instant,
    /// The last that was typed was Ctrl+D, which ends a shell on purpose.
    left: bool,
    /// Someone typed something, or a command did.
    touched: bool,
}

#[derive(Debug, PartialEq)]
pub struct End {
    pub problem: Option<String>,
    /// It could not start, so the problem is always shown.
    pub failed: bool,
}

impl End {
    /// It is over, and the program can't say why.
    pub(super) fn failed(problem: String) -> Self {
        Self {
            problem: Some(problem),
            failed: true,
        }
    }
}

impl Run {
    pub fn new(command: &CommandBuilder) -> Self {
        let words = command.get_argv().iter().map(|word| word.to_string_lossy());
        Self::with(line(words))
    }

    pub fn of(program: &str, args: &[String]) -> Self {
        Self::with(line(
            [program].into_iter().chain(args.iter().map(String::as_str)),
        ))
    }

    fn with(line: String) -> Self {
        Self {
            line,
            began: Instant::now(),
            left: false,
            touched: false,
        }
    }

    pub fn typed(&mut self, text: &str) {
        self.left = text == "\x04";
        self.touched = true;
    }

    /// How long it runs already.
    pub fn ran(&self) -> Duration {
        self.began.elapsed()
    }

    pub fn touched(&self) -> bool {
        self.touched
    }

    pub fn end(&self, code: Option<u32>) -> End {
        end(&self.line, code, self.began.elapsed() < START, self.left)
    }
}

/// The program and its arguments, each argument in quotes.
fn line(mut words: impl Iterator<Item = impl std::fmt::Display>) -> String {
    let Some(program) = words.next() else {
        return String::new();
    };
    let words: Vec<_> = words.map(|word| format!(" '{word}'")).collect();
    format!("{program}{}", words.join(","))
}

fn end(line: &str, code: Option<u32>, early: bool, left: bool) -> End {
    let code = code.filter(|code| *code != 0);
    let name = if line.is_empty() {
        "The terminal process".to_owned()
    } else {
        format!("The terminal process \"{line}\"")
    };
    let problem = code.filter(|_| early || !left).map(|code| match early {
        true => format!("{name} failed to launch (exit code: {code})."),
        false => format!("{name} terminated with exit code: {code}."),
    });
    End {
        failed: early && problem.is_some(),
        problem,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_problem_is_told() {
        let quiet = End {
            problem: None,
            failed: false,
        };
        assert_eq!(end("sh", Some(0), false, false), quiet);
        assert_eq!(end("sh", Some(0), true, false), quiet);
        assert_eq!(end("sh", None, false, false), quiet);
        // The shell gives the code of the last command after Ctrl+D.
        assert_eq!(end("sh", Some(130), false, true), quiet);
        let told = |line, early, left| end(line, Some(3), early, left);
        assert_eq!(
            told("sh '-c', 'x'", false, false),
            End {
                problem: Some(
                    "The terminal process \"sh '-c', 'x'\" terminated with exit code: 3.".into()
                ),
                failed: false,
            }
        );
        assert_eq!(
            told("", true, true),
            End {
                problem: Some("The terminal process failed to launch (exit code: 3).".into()),
                failed: true,
            }
        );
    }

    #[test]
    fn the_command_line_is_that_of_vs_code() {
        assert_eq!(
            line(["cmd.exe", "/d", "/k", "a b"].iter()),
            "cmd.exe '/d', '/k', 'a b'"
        );
        assert_eq!(line(["zsh"].iter()), "zsh");
        assert_eq!(line([""; 0].iter()), "");
    }
}
