//! One Git command from its first question to what the window shows in the
//! end. Git and the questions take a while, so it all runs beside the window.
use super::*;
use crate::workbench::locale::phrase;
use gpui::{AsyncWindowContext, WeakEntity};
use repository::tool::{Failure, Reason, Tool};
use std::sync::{Arc, atomic::AtomicBool};

/// Why a command ends early.
#[derive(Debug)]
pub(in crate::workbench) enum Stop {
    /// Somebody chose Cancel, or there is nothing to do.
    Quiet,
    Say(&'static str, String),
    Failed(Failure),
}

pub(in crate::workbench) type Step<T = ()> = std::result::Result<T, Stop>;

impl Stop {
    pub fn info<T>(text: impl Into<String>) -> Step<T> {
        Err(Self::Say("info", text.into()))
    }

    pub fn warn<T>(text: impl Into<String>) -> Step<T> {
        Err(Self::Say("warn", text.into()))
    }
}

pub(in crate::workbench) struct Flow {
    app: WeakEntity<Workbench>,
    cx: AsyncWindowContext,
    pub root: PathBuf,
    /// Git has written files in the open folder.
    pub wrote_files: bool,
    /// Other commands wait for this one.
    pub exclusive: bool,
    /// What extensions want to know about it.
    pub did: Option<&'static str>,
    /// Whether somebody has stopped it.
    pub stop: Option<Arc<AtomicBool>>,
}

/// A question starts with what it asks. The rest explains it.
fn split(text: &str) -> (&str, &str) {
    text.split_once("\n\n").unwrap_or((text, ""))
}

impl Flow {
    /// For a question that belongs to no command of the window.
    pub fn beside(app: WeakEntity<Workbench>, cx: AsyncWindowContext) -> Self {
        Self {
            app,
            cx,
            root: PathBuf::new(),
            wrote_files: false,
            exclusive: false,
            did: None,
            stop: None,
        }
    }

    pub fn app<T>(
        &mut self,
        run: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) -> T,
    ) -> Step<T> {
        // Without the window nobody waits for the result.
        self.app
            .update_here(&mut self.cx, run)
            .map_err(|_| Stop::Quiet)
    }

    /// Whether a setting of Git is on, for this folder.
    pub fn is_on(&mut self, key: &str) -> Step<bool> {
        self.app(|app, _, _| app.git_setting_on(key))
    }

    /// Ask in a dialog. Its last button is always Cancel, which ends all.
    pub async fn ask(&mut self, text: &str, buttons: &[&str]) -> Step<usize> {
        let (question, detail) = split(text);
        let mut all = buttons.to_vec();
        all.push("Cancel");
        let answer = self.cx.update(|w, cx| {
            let detail = (!detail.is_empty()).then_some(detail);
            w.ask(PromptLevel::Warning, question, detail, &all, cx)
        });
        let answer = answer.map_err(|_| Stop::Quiet)?.await;
        answer
            .ok()
            .filter(|index| *index < buttons.len())
            .ok_or(Stop::Quiet)
    }

    /// Ask with a way to never see this question again.
    pub async fn confirm(&mut self, key: &str, text: &str, buttons: [&str; 2]) -> Step {
        if self.is_on(key)? && self.ask(text, &buttons).await? == 1 {
            let key = format!("git.{key}");
            self.app(|app, _, cx| app.remember_answer(&key, cx))?;
        }
        Ok(())
    }

    /// Ask for a text at the top of the window.
    pub async fn input(&mut self, prompt: &str, placeholder: String) -> Step<String> {
        self.input_from(prompt, placeholder, String::new(), None, None)
            .await
    }

    /// The same with a text to start from, of which a part is selected.
    pub async fn input_from(
        &mut self,
        prompt: &str,
        placeholder: String,
        value: String,
        selection: Option<[usize; 2]>,
        check: Option<quick_input::Check>,
    ) -> Step<String> {
        let mut state = quick_input::State::new(host::PickOptions {
            prompt: Some(prompt.to_owned()),
            ignore_focus_out: true,
            selection,
            ..Default::default()
        });
        state.check = check.map(|check| {
            Box::new(move |text: &str| {
                check(text).map(|mut found| {
                    found.message = phrase(&found.message).into_owned();
                    found
                })
            }) as quick_input::Check
        });
        let value = self
            .ask_above(None, placeholder, value, None, state)
            .await?;
        Ok(value.as_str().unwrap_or_default().to_owned())
    }

    /// Ask for a text that nobody else may see, if it is a secret one.
    pub async fn input_secret(
        &mut self,
        prompt: Option<String>,
        placeholder: String,
        secret: bool,
    ) -> Step<String> {
        let state = quick_input::State::new(host::PickOptions {
            prompt,
            password: secret,
            ignore_focus_out: true,
            ..Default::default()
        });
        let value = self.ask_above(None, placeholder, String::new(), None, state);
        Ok(value.await?.as_str().unwrap_or_default().to_owned())
    }

    async fn ask_above(
        &mut self,
        title: Option<String>,
        placeholder: String,
        value: String,
        items: Option<Vec<host::PickItem>>,
        mut state: quick_input::State,
    ) -> Step<Value> {
        let said = |text: String| phrase(&text).into_owned();
        let (answer, receiver) = async_channel::bounded(1);
        state.answer = Some(answer);
        state.options.prompt = state.options.prompt.take().map(said);
        let picker = Picker::Extension {
            request_id: 0,
            title: title.map(said),
            placeholder: Some(said(placeholder)),
            items,
            checked: None,
            input: Box::new(state),
        };
        self.app(|app, w, cx| app.open_extension_input(picker, Some(value), w, cx))?;
        // Escape closes the channel.
        receiver.recv().await.map_err(|_| Stop::Quiet)
    }

    /// Let somebody choose one of these at the top of the window. The handle
    /// of a row comes back, and what somebody has typed to find it.
    pub async fn choose(
        &mut self,
        placeholder: &str,
        rows: Vec<host::PickItem>,
    ) -> Step<(usize, String)> {
        let state = quick_input::State::new(Default::default());
        let value = self.ask_above(None, placeholder.into(), String::new(), Some(rows), state);
        let value = value.await?;
        let row = value[0].as_u64().ok_or(Stop::Quiet)? as usize;
        Ok((row, value[1].as_str().unwrap_or_default().to_owned()))
    }

    /// A short list with a title, which stays until somebody chooses.
    pub async fn pick_titled(
        &mut self,
        title: String,
        placeholder: String,
        rows: &[&str],
    ) -> Step<usize> {
        let rows = rows.iter().enumerate();
        let rows = rows.map(|(handle, label)| host::PickItem {
            handle,
            label: (*label).to_owned(),
            ..Default::default()
        });
        let state = quick_input::State::new(host::PickOptions {
            ignore_focus_out: true,
            ..Default::default()
        });
        let rows = Some(rows.collect());
        let value = self.ask_above(Some(title), placeholder, String::new(), rows, state);
        Ok(value.await?[0].as_u64().ok_or(Stop::Quiet)? as usize)
    }

    /// An empty list says why there is nothing to choose.
    pub async fn nothing<T>(&mut self, placeholder: &str, text: String) -> Step<T> {
        let row = host::PickItem {
            label: phrase(&text).into_owned(),
            glyph: Some(icons::INFO),
            ..Default::default()
        };
        self.choose(placeholder, vec![row]).await?;
        Err(Stop::Quiet)
    }

    pub async fn pause(&self, time: Duration) {
        self.cx.background_executor().timer(time).await;
    }

    /// Let Git do something, unless the folder is not trusted any more.
    pub async fn git<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Tool) -> std::result::Result<T, Failure> + Send + 'static,
    ) -> Step<T> {
        if !self.app(|app, _, cx| app.require_git(cx))? {
            return Err(Stop::Quiet);
        }
        let root = self.root.clone();
        let env = self.app(|app, w, cx| app.git_env(w, cx))?;
        let (journal, stop) = (self.begin()?, self.stop.clone());
        let notes = journal.clone();
        let task = (self.cx).background_spawn(async move {
            let git = Tool::new(&root)?.asking(env);
            work(&git.noting(notes).stopping(stop))
        });
        let done = task.await.map_err(Stop::Failed);
        self.end(&journal)?;
        done
    }

    /// Read what Git says now, so that nobody decides on an old list.
    pub async fn reload(&mut self) -> Step {
        let root = self.root.clone();
        let reading = self.app(|app, _, _| app.reading(&root))?;
        let load = (self.cx).background_spawn(async move { Repository::load_as(&root, reading) });
        let git = load.await;
        let root = self.root.clone();
        self.app(|app, _, cx| {
            app.check_limit(&root, &git, cx);
            // The folder can be another one by now.
            if app.git_root() == root && app.git != git {
                app.git = git;
                app.update_git_lists(cx);
                cx.notify();
            }
        })
    }

    /// Show what Git has done to these files before it says so itself.
    pub fn foresee(&mut self, show: impl FnOnce(&mut Repository)) -> Step {
        let root = self.root.clone();
        self.app(|app, _, cx| {
            if app.git_root() == root && app.git_setting_on("optimisticUpdate") {
                show(&mut app.git);
                cx.notify();
            }
        })
    }

    pub fn changes(&mut self) -> Step<Vec<Change>> {
        self.app(|app, _, _| app.git.changes.clone())
    }

    /// Do something that takes a while and needs no window.
    /// Do something with a file. One of another computer has to come first.
    pub async fn with_file<T>(
        &mut self,
        path: &Path,
        act: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) -> T,
    ) -> Step<T> {
        if !crate::remote::is(path) {
            return self.app(act);
        }
        let limit = self.app(|app, _, _| app.most_bytes(path))?;
        let file = crate::disk::load(path.to_owned(), limit).await;
        self.app(|app, w, cx| crate::disk::with(file, || act(app, w, cx)))
    }

    pub fn background<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Task<T> {
        self.cx.background_spawn(work)
    }

    async fn finish(mut self, done: Step) {
        let _ = self.reload().await;
        let wrote_files = self.wrote_files;
        let event = json!({"type": "gitUpdated", "root": self.root, "did": self.did});
        let _ = self.app(|app, _, cx| {
            app.git_update = None;
            app.git_commit.running = false;
            app.send(event);
            app.refresh_git_gutters(cx);
            app.sync_blame(true, cx);
            app.look_at_graph(cx);
            app.refresh_timeline(false, cx);
            if wrote_files {
                app.workspace.refresh();
            }
            app.report(done, cx);
        });
    }
}

impl Workbench {
    /// Say how a command has ended, if there is something to say.
    fn report(&mut self, done: Step, cx: &mut Context<Self>) {
        match done {
            Ok(()) | Err(Stop::Quiet) => {}
            Err(Stop::Failed(error)) if error.reason == Reason::Stopped => {}
            Err(Stop::Say(level, text)) => self.message(level, text, cx),
            Err(Stop::Failed(error)) => {
                for text in [&error.stdout, &error.stderr] {
                    if !text.trim().is_empty() {
                        self.log(format!("[git] {}", text.trim_end()));
                    }
                }
                self.message(error.level(), error.text(), cx);
            }
        }
        cx.notify();
    }

    /// Run a command that is not about the repository on screen. It works
    /// without one, and while Git does something else.
    pub(super) fn free_flow(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        run: impl AsyncFnOnce(&mut Flow) -> Step + 'static,
    ) {
        if !self.require_git(cx) {
            return;
        }
        let root = self.git_root().to_owned();
        let caller = self.git_folders.caller.take();
        cx.spawn_in(w, async move |this, cx| {
            let mut flow = Flow {
                app: this,
                cx: cx.clone(),
                root,
                wrote_files: false,
                exclusive: false,
                did: None,
                stop: None,
            };
            let done = run(&mut flow).await;
            let _ = flow.app(|app, _, cx| app.report(done, cx));
            drop(caller);
        })
        .detach();
    }

    /// Run a command of the user, if Git does not do something else already.
    pub(super) fn git_flow(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        run: impl AsyncFnOnce(&mut Flow) -> Step + 'static,
    ) {
        if self.git_is_busy(cx) && self.git_helpers.is_editing() {
            let text = "Finish the commit message first.";
            return self.message("info", text, cx);
        }
        if self.git_is_busy(cx) || !self.require_git(cx) {
            return;
        }
        let root = self.git_root().to_owned();
        self.git_update = Some(root.clone());
        self.git_task = None;
        let caller = self.git_folders.caller.take();
        cx.spawn_in(w, async move |this, cx| {
            let mut flow = Flow {
                app: this,
                cx: cx.clone(),
                root,
                wrote_files: false,
                exclusive: true,
                did: None,
                stop: None,
            };
            let mut done = flow.reload().await;
            if done.is_ok() {
                done = run(&mut flow).await;
            }
            flow.finish(done).await;
            drop(caller);
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_ends_at_its_first_empty_line() {
        assert_eq!(split("One?"), ("One?", ""));
        assert_eq!(split("One?\n\nTwo\n\nThree"), ("One?", "Two\n\nThree"));
    }
}
