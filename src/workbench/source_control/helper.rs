//! Git asks in this window for messages, names and passwords. The helper in
//! `cli/helper.rs` brings the questions and takes the answers back.
use super::*;
use crate::cli::helper::{self, Answer, Call, Question, Reception};
use crate::{disk, remote};
use anyhow::Context as _;
use flow::{Flow, Step, Stop};
use std::{collections::BTreeSet, pin::pin};

pub(in crate::workbench) const ACCEPT: &str = "git.commitMessageAccept";
pub(in crate::workbench) const DISCARD: &str = "git.commitMessageDiscard";

/// What a Git process gets besides the environment of the app.
pub(in crate::workbench) type Env = Vec<(&'static str, String)>;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, ACCEPT | DISCARD)
}

/// A file that a Git process waits for, until no editor shows it any more.
struct Message {
    files: wait::Target,
    answer: Option<Answer>,
}

/// Where the helpers of Git come to, and what leads them there. It goes along
/// with the shells to the next workbench of a window.
pub(in crate::workbench) struct Desk {
    /// Missing for Git of another computer, which has its own.
    reception: Option<Reception>,
    calls: async_channel::Receiver<Call>,
    env: Env,
}

impl Desk {
    /// For Git of another computer. It knows itself who asks over there.
    pub fn there(calls: async_channel::Receiver<Call>) -> Self {
        let there = |name| (name, "?".to_string());
        let mut env: Env = ["GIT_ASKPASS", "SSH_ASKPASS", "GIT_EDITOR"]
            .map(there)
            .into();
        env.push(("SSH_ASKPASS_REQUIRE", "force".into()));
        Self {
            reception: None,
            calls,
            env,
        }
    }
}

#[derive(Default)]
pub(in crate::workbench) struct Helpers {
    open: Option<Desk>,
    failed: bool,
    messages: Vec<Message>,
    tasks: Vec<Task<()>>,
}

impl Helpers {
    /// Git waits for somebody who writes, so it changes nothing.
    pub fn is_editing(&self) -> bool {
        !self.messages.is_empty()
    }

    /// Let go of those whose last editor has closed.
    pub fn sync(&mut self, tabs: &[Tab]) {
        self.messages.retain_mut(|message| {
            if message.answer.as_ref().is_none_or(Answer::is_unwanted) {
                return false;
            }
            let done = message.files.closed(tabs);
            if done && let Some(answer) = message.answer.take() {
                answer.give(String::new());
            }
            !done
        });
    }
}

/// What to ask, and whether nobody may see the answer.
#[derive(Debug, PartialEq, Eq)]
struct Field {
    prompt: Option<String>,
    placeholder: String,
    secret: bool,
}

/// The first text in quotation marks.
fn quoted(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once('\'')?;
    rest.split_once('\'').map(|(name, _)| name)
}

fn login_field(prompt: &str) -> Field {
    let request = prompt.split_whitespace().next().unwrap_or_default();
    match quoted(prompt).filter(|_| matches!(request, "Username" | "Password")) {
        Some(host) => Field {
            prompt: Some(format!("Git: {host}")),
            placeholder: request.into(),
            secret: request == "Password",
        },
        // Something else that Git or a hook wants to know.
        None => Field {
            prompt: None,
            placeholder: prompt.trim_end_matches([':', ' ']).into(),
            secret: true,
        },
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Ssh {
    Field(Field),
    /// Whether a server is the right one.
    Trust {
        host: String,
        fingerprint: String,
    },
}

fn ssh_question(prompt: &str) -> Ssh {
    if prompt.to_lowercase().contains("passphrase") {
        return Ssh::Field(Field {
            prompt: quoted(prompt).map(|file| format!("SSH Key: {file}")),
            placeholder: "Passphrase".into(),
            secret: true,
        });
    }
    if prompt.contains("continue connecting") {
        let host = quoted(prompt).unwrap_or_default();
        let mut words = prompt.split_whitespace();
        let print = words.find(|word| word.starts_with("SHA256:") || word.starts_with("MD5:"));
        return Ssh::Trust {
            host: host.split(' ').next().unwrap_or_default().into(),
            fingerprint: print.unwrap_or_default().trim_end_matches('.').into(),
        };
    }
    Ssh::Field(login_field(prompt))
}

impl Flow {
    async fn answer_question(&mut self, question: &Question) -> Step<String> {
        match question {
            Question::Edit { .. } => Err(Stop::Quiet),
            Question::Login { prompt } => match self.login(prompt).await? {
                Some(known) => Ok(known),
                None => self.ask_field(login_field(prompt)).await,
            },
            Question::Ssh { prompt } => match ssh_question(prompt) {
                Ssh::Field(field) => self.ask_field(field).await,
                Ssh::Trust { host, fingerprint } => {
                    let title = format!("\"{host}\" has fingerprint \"{fingerprint}\"");
                    let rows = ["yes", "no"];
                    let placeholder = "Are you sure you want to continue connecting?";
                    let row = self.pick_titled(title, placeholder.into(), &rows).await?;
                    Ok(rows[row].into())
                }
            },
        }
    }

    async fn ask_field(&mut self, field: Field) -> Step<String> {
        let Field {
            prompt,
            placeholder,
            secret,
        } = field;
        self.input_secret(prompt, placeholder, secret).await
    }
}

impl Workbench {
    /// The names that let Git find this window, or nothing if it can't.
    fn helpers(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<Env> {
        if !self.git_may_run() || !self.git_enabled(self.git_root()) || self.git_helpers.failed {
            return None;
        }
        if self.git_helpers.open.is_none()
            && self.authority().is_none()
            && let Err(error) = self.start_helpers(w, cx)
        {
            self.git_helpers.failed = true;
            self.log(format!("Git cannot ask in this window. {error:#}"));
        }
        let desk = self.git_helpers.open.as_ref()?;
        Some(desk.env.clone())
    }

    fn start_helpers(&mut self, w: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let scripts = helper::scripts(&crate::installed::for_git(&self.workspace.root)?)?;
        let (reception, calls) = Reception::open()?;
        let mut env: Env = reception.env()?.into();
        for (name, path) in ["GIT_ASKPASS", "SSH_ASKPASS"].into_iter().zip(scripts) {
            let path = path.to_str().context("Unusual folder")?;
            #[cfg(windows)]
            let path = path.replace('\\', "/");
            env.push((name, path.to_string()));
        }
        // Without this, SSH only asks if it has no terminal and a screen.
        env.push(("SSH_ASKPASS_REQUIRE", "force".into()));
        env.push(("GIT_EDITOR", helper::GIT_EDITOR.into()));
        let desk = Desk {
            reception: Some(reception),
            calls,
            env,
        };
        self.serve_git(desk, w, cx);
        Ok(())
    }

    /// Stop answering Git here.
    pub(in crate::workbench) fn leave_desk(&mut self) -> Option<Desk> {
        self.git_helpers.tasks.clear();
        let desk = self.git_helpers.open.take();
        desk.filter(|desk| desk.reception.is_some())
    }

    /// Answer Git in this workbench from now on.
    pub(in crate::workbench) fn serve_git(
        &mut self,
        desk: Desk,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let calls = desk.calls.clone();
        self.git_helpers.open = Some(desk);
        // Files open right away, but only one question can be on screen.
        let (queue, questions) = async_channel::unbounded();
        let sort = cx.spawn_in(w, async move |this, cx| {
            while let Ok(call) = calls.recv().await {
                if let Question::Edit { path } = &call.question {
                    let done = this.update_here(cx, |app, w, cx| {
                        app.open_message(path, call.answer, w, cx);
                    });
                    if done.is_err() {
                        break;
                    }
                } else {
                    let _ = queue.try_send(call);
                }
            }
        });
        let ask = cx.spawn_in(w, async move |this, cx| {
            while let Ok(call) = questions.recv().await {
                if call.answer.is_unwanted() {
                    continue;
                }
                let mut flow = Flow::beside(this.clone(), cx.clone());
                let answer = {
                    let question = pin!(flow.answer_question(&call.question));
                    let gone = pin!(call.answer.unwanted());
                    first(question, gone).await
                };
                match answer {
                    Some(Ok(text)) => call.answer.give(text),
                    Some(Err(_)) => {}
                    // Nobody needs the answer, so the question goes too.
                    None => {
                        let _ = this.update_here(cx, |app, w, cx| app.drop_question(w, cx));
                    }
                }
            }
        });
        self.git_helpers.tasks = vec![sort, ask];
    }

    /// Take away a question whose asker has gone.
    fn drop_question(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let is_left = self.picker.as_ref().and_then(Picker::input);
        let answer = is_left.and_then(|input| input.answer.as_ref());
        if answer.is_some_and(async_channel::Sender::is_closed) {
            self.dismiss(w, cx);
        }
    }

    /// The environment for Git that this window starts itself.
    pub(in crate::workbench) fn git_env(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Env {
        let (asks, edits) = (
            self.git_setting_on("useIntegratedAskPass"),
            self.git_setting_on("useEditorAsCommitInput"),
        );
        if !asks && !edits {
            return vec![];
        }
        let env = self.helpers(w, cx).unwrap_or_default();
        chosen(env, asks, asks, edits)
    }

    /// Whether somebody can write a message in an editor for Git.
    pub(super) fn git_opens_editors(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.git_setting_on("useEditorAsCommitInput") && self.helpers(w, cx).is_some()
    }

    /// The same for the shells of a new terminal.
    pub(in crate::workbench) fn git_env_of_terminal(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Env {
        let on = |name: &str| self.git_setting_on(name);
        let asks = on("useIntegratedAskPass") && on("terminalAuthentication");
        let edits = on("useEditorAsCommitInput") && on("terminalGitEditor");
        if !asks && !edits {
            return vec![];
        }
        let env = self.helpers(w, cx).unwrap_or_default();
        // SSH can ask in the terminal itself.
        chosen(env, asks, false, edits)
    }

    fn open_message(
        &mut self,
        path: &Path,
        answer: Answer,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(path) = workspace::canonicalize(path) else {
            return;
        };
        if remote::is(&path) && !disk::is_loaded(&path) {
            let limit = self.most_bytes(&path);
            let file = path.clone();
            self.loads_then(&path, limit, w, cx, move |app, w, cx| {
                app.open_message(&file, answer, w, cx);
            });
            return;
        }
        self.reload_message(&path, w, cx);
        self.git_helpers.messages.push(Message {
            files: wait::Target::file(path.clone()),
            answer: Some(answer),
        });
        if !self.open_file(&path, None, w, cx) {
            // Git says that there was a problem with the editor.
            self.git_helpers.messages.pop();
        }
        cx.notify();
    }

    /// An editor from before still has the text of the last message.
    fn reload_message(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        if self.index(path).is_some() && !self.git_helpers.waits_for(path) {
            self.close_deleted(path, w, cx);
        }
    }

    /// The message that an editor has. A command can name it.
    fn message_at(&self, path: Option<&Path>) -> Option<PathBuf> {
        let path = path.or_else(|| self.active_path())?;
        let doc = self.index(path).and_then(|ix| self.tabs[ix].doc())?;
        let is_message = doc.language() == "git-commit" || self.git_helpers.waits_for(path);
        is_message.then(|| path.to_owned())
    }

    /// Whether the editor on screen has the buttons for a message.
    pub(in crate::workbench) fn edits_message(&self) -> bool {
        self.git_enabled(self.git_root())
            && !self.repositories.all.is_empty()
            && self.message_at(None).is_some()
    }

    pub(super) fn editor_message_command(
        &mut self,
        id: &str,
        path: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.message_at(path) else {
            return;
        };
        if id == DISCARD {
            // Git makes no commit without a message.
            return self.free_flow(w, cx, async move |flow| {
                let file = path.clone();
                let empty = flow.background(async move { ground::files::write(file, "") });
                if let Err(error) = empty.await {
                    let text = format!("{} • {error}", name(&path));
                    return flow.app(|app, _, cx| app.message("error", text, cx));
                }
                flow.app(|app, w, cx| app.close_deleted(&path, w, cx))
            });
        }
        self.free_flow(w, cx, async move |flow| {
            flow.save(&BTreeSet::from([path.clone()])).await?;
            flow.app(|app, w, cx| app.close_deleted(&path, w, cx))
        });
    }
}

impl Helpers {
    fn waits_for(&self, path: &Path) -> bool {
        self.messages.iter().any(|message| message.files.has(path))
    }
}

/// Only what the settings allow.
fn chosen(env: Env, asks: bool, asks_for_ssh: bool, edits: bool) -> Env {
    let wanted = |(name, _): &(&str, String)| match *name {
        "GIT_ASKPASS" => asks,
        "SSH_ASKPASS" | "SSH_ASKPASS_REQUIRE" => asks_for_ssh,
        "GIT_EDITOR" => edits,
        _ => true,
    };
    env.into_iter().filter(wanted).collect()
}

/// The result, or nothing if the other one is done first.
async fn first<T>(
    mut work: std::pin::Pin<&mut impl Future<Output = T>>,
    mut end: std::pin::Pin<&mut impl Future<Output = ()>>,
) -> Option<T> {
    std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(value) = work.as_mut().poll(cx) {
            return std::task::Poll::Ready(Some(value));
        }
        end.as_mut().poll(cx).map(|()| None)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_of_git_name_the_server() {
        let field = |prompt: &str, placeholder: &str, secret| Field {
            prompt: Some(prompt.into()),
            placeholder: placeholder.into(),
            secret,
        };
        assert_eq!(
            login_field("Username for 'https://example.invalid':"),
            field("Git: https://example.invalid", "Username", false)
        );
        assert_eq!(
            login_field("Password for 'https://me@example.invalid': "),
            field("Git: https://me@example.invalid", "Password", true)
        );
        let other = login_field("Enter the code: ");
        assert_eq!((other.prompt, other.secret), (None, true));
        assert_eq!(other.placeholder, "Enter the code");
    }

    #[test]
    fn questions_of_ssh_name_the_key_or_the_fingerprint() {
        let passphrase = |file: Option<&str>| {
            Ssh::Field(Field {
                prompt: file.map(|file| format!("SSH Key: {file}")),
                placeholder: "Passphrase".into(),
                secret: true,
            })
        };
        assert_eq!(ssh_question("Enter passphrase: "), passphrase(None));
        let key = "/c/Users/A Name/.ssh/id_ed25519";
        for prompt in ["Enter passphrase for", "Enter passphrase for key"] {
            let prompt = format!("{prompt} '{key}': ");
            assert_eq!(ssh_question(&prompt), passphrase(Some(key)));
        }
        let prompt = "The authenticity of host 'example.invalid (192.0.2.1)' can't be established.\nED25519 key fingerprint is SHA256:abc/def+1.\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";
        assert_eq!(
            ssh_question(prompt),
            Ssh::Trust {
                host: "example.invalid".into(),
                fingerprint: "SHA256:abc/def+1".into(),
            }
        );
        let Ssh::Field(field) = ssh_question("me@example.invalid's password: ") else {
            panic!();
        };
        assert!(field.secret);
        assert_eq!(field.placeholder, "me@example.invalid's password");
    }

    #[test]
    fn settings_choose_who_asks() {
        let names = ["ADDRESS", "GIT_ASKPASS", "SSH_ASKPASS", "GIT_EDITOR"];
        let env: Env = names.map(|name| (name, String::new())).into();
        let left = |asks, ssh, edits| {
            let env = chosen(env.clone(), asks, ssh, edits);
            env.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
        };
        assert_eq!(left(true, false, false), ["ADDRESS", "GIT_ASKPASS"]);
        assert_eq!(left(false, false, true), ["ADDRESS", "GIT_EDITOR"]);
        assert_eq!(left(true, true, true), names);
    }
}
