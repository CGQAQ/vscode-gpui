//! What `code-gpui --status` prints about the running windows. The other start
//! waits for a file with this text.
use super::*;
use crate::{
    processes::{self, Before},
    workspace::{Excludes, Project},
};
use std::{fmt::Write as _, io::Write as _, time::Duration};

/// One window, with what it takes to count its files.
struct Page {
    name: String,
    project: Project,
    excludes: Excludes,
}

impl Page {
    fn text(&self) -> String {
        let mut text = format!("|  Window ({})", self.name);
        for folder in &self.project.folders {
            // Counting would ask another computer for each of its folders.
            if crate::remote::is(&folder.path) {
                let place = crate::remote::full_label(&folder.path);
                let _ = write!(text, "\n|    Folder ({}): {place}", folder.name);
                continue;
            }
            let own = Project::single(folder.path.clone());
            let files = crate::workspace::list_files(&own, &self.excludes);
            let _ = write!(
                text,
                "\n|    Folder ({}): {} files",
                folder.name,
                files.len()
            );
            let kinds = report::file_types(&files);
            if !kinds.is_empty() {
                let _ = write!(text, "\n|      File types: {kinds}");
            }
        }
        text
    }
}

fn facts(app: &Workbench, w: &Window) -> Vec<(&'static str, String)> {
    let mut facts = vec![
        (
            "Version",
            format!("Code GPUI {}", env!("CARGO_PKG_VERSION")),
        ),
        (
            "OS",
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        ),
    ];
    if let Ok(count) = std::thread::available_parallelism() {
        facts.push(("CPUs", count.to_string()));
    }
    let reader = if app.reader_optimized() { "yes" } else { "no" };
    facts.push(("Screen Reader", reader.into()));
    if let Some(gpu) = w.gpu_specs() {
        let text = format!("{} ({})", gpu.device_name, gpu.driver_info);
        facts.push(("GPU", text));
    }
    facts
}

fn table(facts: &[(&str, String)]) -> String {
    let lines = facts
        .iter()
        .map(|(name, value)| format!("{:<18}{value}\n", format!("{name}:")));
    lines.collect()
}

/// Write the text there as soon as it is ready.
pub(in crate::workbench) fn write(file: PathBuf, cx: &mut App) {
    let text = collect(cx);
    cx.background_spawn(async move {
        if let Err(error) = store(&file, &text.await) {
            eprintln!("Could not write the report. {error:#}");
        }
    })
    .detach();
}

/// Collect the text without holding the windows up.
pub(in crate::workbench) fn collect(cx: &mut App) -> Task<String> {
    let own = std::process::id();
    let mut head = String::new();
    let mut names = BTreeMap::new();
    let mut pages = vec![];
    for (handle, view) in windows::views(cx) {
        let _ = handle.update(cx, |_, w, cx| {
            let Some(view) = view.upgrade() else { return };
            let app = view.read(cx);
            if head.is_empty() {
                head = table(&facts(app, w));
            }
            names.extend(app.process_names(cx));
            pages.push(Page {
                name: app.window_name(),
                project: app.workspace.project.clone(),
                excludes: app.workspace.excludes.clone(),
            });
        });
    }
    cx.spawn(async move |cx| {
        let mut before = Before::default();
        let first = cx.background_spawn(async move {
            let _ = processes::list(own, &mut before);
            before
        });
        let mut before = first.await;
        // The load is what happens between two looks.
        cx.background_executor().timer(Duration::from_secs(1)).await;
        cx.background_spawn(async move {
            let list = match processes::list(own, &mut before) {
                Ok(list) => super::processes::text(&list, &names),
                Err(error) => format!("{error:#}"),
            };
            let pages: Vec<_> = pages.iter().map(Page::text).collect();
            format!("{head}\n{list}\n\nWorkspace Stats:\n{}", pages.join("\n"))
        })
        .await
    })
}

/// The other start must not read half of it.
fn store(file: &Path, text: &str) -> anyhow::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    temp.as_file_mut().write_all(text.as_bytes())?;
    crate::long_path::persist(temp, file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_window_says_how_many_files_it_has() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        for name in ["a.rs", "b.rs", "c.md"] {
            std::fs::write(dir.path().join(name), "")?;
        }
        let page = |project| Page {
            name: "a.rs - demo".into(),
            project,
            excludes: Default::default(),
        };
        let mut project = Project::single(workspace::canonicalize(dir.path())?);
        project.folders[0].name = "demo".into();
        assert_eq!(
            page(project).text(),
            "|  Window (a.rs - demo)\n|    Folder (demo): 3 files\n|      File types: rs(2) md(1)"
        );
        let empty = page(Project::empty("a1".into()));
        assert_eq!(empty.text(), "|  Window (a.rs - demo)");
        let text = table(&[("Version", "1".into()), ("Screen Reader", "no".into())]);
        assert_eq!(text, "Version:          1\nScreen Reader:    no\n");
        let file = dir.path().join("x.answer");
        store(&file, &text)?;
        assert_eq!(std::fs::read_to_string(file)?, text);
        Ok(())
    }
}
