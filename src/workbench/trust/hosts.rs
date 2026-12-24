//! The question before something opens from another computer.
use super::*;
use crate::unc;

const HELP: &str = "https://aka.ms/vscode-windows-unc";

impl Launch {
    /// Something that must not open without a question, and its host.
    fn refused(&self) -> Option<(PathBuf, String)> {
        let project = &self.project;
        let folders = project.folders.iter().map(|folder| &folder.path);
        let files = self.files.iter().map(crate::cli::StartupEditor::path);
        let mut paths = (project.file.iter().chain(folders))
            .map(PathBuf::as_path)
            .chain(files);
        paths.find_map(|path| Some((path.to_owned(), unc::refused(path)?)))
    }

    /// Whether a window has to ask before it shows this.
    pub(in crate::workbench) fn waits(&self) -> bool {
        self.refused().is_some()
    }
}

impl Workbench {
    /// Goes on when the user allows the host of a path.
    pub(in crate::workbench) fn ask_about_host(
        &mut self,
        path: &Path,
        host: String,
        w: &mut Window,
        cx: &mut Context<Self>,
        open: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let question = format!(
            "The host '{host}' was not found in the list of allowed hosts. Do you want to allow it anyway?"
        );
        let detail = format!(
            "The path '{}' uses a host that is not allowed. Unless you trust the host, you should press 'Cancel'.",
            path.display()
        );
        // Without a name there is nothing to keep.
        let always = format!("Always Allow '{host}'");
        let answers = match host.is_empty() {
            true => vec!["Allow", "Learn More", "Cancel"],
            false => vec!["Allow", "Learn More", &always, "Cancel"],
        };
        let last = answers.len() - 1;
        let path = path.to_owned();
        self.ask_about_trust(
            &question,
            &detail,
            &answers,
            w,
            cx,
            move |app, answer, w, cx| match answer {
                0 => {
                    unc::allow(&host);
                    open(app, w, cx);
                }
                1 => {
                    crate::external::open(HELP, cx);
                    app.ask_about_host(&path, host, w, cx, open);
                }
                ix if ix < last => {
                    unc::allow(&host);
                    app.keep_host(&host, cx);
                    open(app, w, cx);
                }
                _ => {}
            },
        );
    }

    fn keep_host(&mut self, host: &str, cx: &mut Context<Self>) {
        let mut hosts = match &self.settings.user[unc::HOSTS] {
            Value::Array(hosts) => hosts.clone(),
            _ => vec![],
        };
        hosts.push(json!(host));
        self.set_preference(false, unc::HOSTS, Value::Array(hosts), cx);
    }

    /// Shows what a window waited with.
    pub(in crate::workbench) fn open_waiting(
        &mut self,
        launch: Launch,
        ask: profiles::Ask,
        reply: Option<crate::cli::wait::Reply>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match launch.refused() {
            Some((path, host)) => self.ask_about_host(&path, host, w, cx, move |app, w, cx| {
                app.open_waiting(launch, ask, reply, w, cx)
            }),
            None => self.start_over(launch, ask, reply, w, cx),
        }
    }
}
