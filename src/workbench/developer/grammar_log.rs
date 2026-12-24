//! Writes down what the grammars of TextMate look for in each line, for
//! people who write one.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(in crate::workbench) const START: &str = "editor.action.startDebugTextMate";
/// A button of the message in the corner.
pub(super) const STOP: &str = "grammar-log-stop";

/// A new file for each log, as somebody could still read the last one.
fn new_file() -> std::io::Result<PathBuf> {
    static COUNT: AtomicUsize = AtomicUsize::new(1);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let name = format!("vcode-tm-log-{}-{count}.txt", std::process::id());
    let path = std::env::temp_dir().join(name);
    let path = workspace::canonicalize(std::env::temp_dir().as_path())
        .map_or(path.clone(), |folder| {
            folder.join(path.file_name().unwrap_or_default())
        });
    let text = "// Change a file of the language that you want to test, and watch here.\n";
    std::fs::write(&path, text)?;
    Ok(path)
}

impl Developer {
    pub fn logs_grammars(&self) -> bool {
        self.grammar_log.is_some()
    }

    /// What the message in the corner says in the meantime.
    pub(super) fn grammar_card(&self) -> Option<String> {
        let path = self.grammar_log.as_ref()?;
        Some(format!(
            "Now logging TextMate grammars to {}. Press Stop when you are done.",
            path.display()
        ))
    }
}

impl Workbench {
    pub(super) fn start_grammar_log(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.developer.grammar_log.is_some() {
            // Somebody closed the message and looks for its button.
            self.notices.closed = None;
            return cx.notify();
        }
        if self.host.is_none() && !self.start_host(w, cx) {
            return;
        }
        match new_file() {
            Ok(path) => {
                self.send(json!({"type":"grammarLog", "path":path}));
                self.open_to_side(&path, w, cx);
                self.developer.grammar_log = Some(path);
                cx.notify();
            }
            Err(error) => {
                let text = format!("Could not create a file for the log. {error}");
                self.message("error", text, cx);
            }
        }
    }

    pub(super) fn stop_grammar_log(&mut self) {
        if self.developer.grammar_log.take().is_some() {
            self.send(json!({"type":"grammarLog"}));
        }
    }
}
