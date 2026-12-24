//! A file that is dropped on a terminal types its path.
use super::*;

impl Terminal {
    /// The path, written so that the shell takes it as one word. Nothing runs.
    pub fn type_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        let text = match self.session.master {
            Some(_) => self.shell.quote(path),
            // The program of an extension is no shell, so it gets the path as
            // it is.
            None => one_line(&path.to_string_lossy()),
        };
        self.run_text(&text, false, false, cx);
    }
}

/// A line break would run the line too early.
fn one_line(path: &str) -> String {
    path.chars().filter(|ch| !ch.is_control()).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_path_never_ends_the_line() {
        assert_eq!(super::one_line("/a b/c\r\nd\x1b"), "/a b/cd");
    }
}
