//! What extensions do with Git through the API of VS Code. The extension that
//! has this API runs in the extension host, and it asks here for each process
//! of Git. So Git can ask in this window, and only in a folder that somebody
//! trusts. Other extensions can add to what the window does.
use super::*;
use crate::workbench::locale::NativeMenu;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use flow::{Flow, Step};
use repository::tool::{Failure, Tool};
use serde::Deserialize;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

/// How long a password waits for Git to ask for it, as in VS Code.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(crate) enum Call {
    Run(Run),
    Stop {
        id: u64,
    },
    Program,
    BranchName {
        root: PathBuf,
    },
    /// The text of the field. Without one it is what the field starts with.
    Message {
        root: PathBuf,
        text: Option<String>,
    },
    /// An extension has made a worktree.
    WorktreeCreated {
        root: PathBuf,
        path: PathBuf,
    },
    /// Move new files to the Trash.
    Trash {
        root: PathBuf,
        paths: Vec<PathBuf>,
    },
    Offer(Offer),
    Answer {
        id: u64,
        value: Answer,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Run {
    id: u64,
    #[serde(with = "crate::remote::written")]
    cwd: PathBuf,
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    input: Option<String>,
    #[serde(default)]
    progress: bool,
}

/// It can have a password, which must not get into a log.
#[derive(Deserialize)]
#[serde(transparent)]
pub(crate) struct Answer(Value);

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Answer")
    }
}

/// What other extensions have registered.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Offer {
    /// Places to clone from.
    pub sources: bool,
    pub credentials: bool,
    pub push_errors: bool,
    /// Something to say about commits.
    #[serde(default)]
    pub details: bool,
    pub publishers: Vec<Publisher>,
    pub repositories: Vec<Extra>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Publisher {
    pub name: String,
    pub icon: Option<String>,
}

/// What they add to one repository.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Extra {
    root: PathBuf,
    protection: Vec<Protection>,
    after: Vec<AfterCommit>,
}

#[derive(Clone, Debug, Deserialize)]
struct Protection {
    remote: String,
    rules: Vec<Rule>,
}

#[derive(Clone, Debug, Deserialize)]
struct Rule {
    include: Vec<String>,
    exclude: Vec<String>,
}

impl Rule {
    /// Without names to include it counts for all others.
    fn protects(&self, branch: &str) -> bool {
        let is_in = |names: &[String]| names.iter().any(|name| protection::fits(name, branch));
        (self.include.is_empty() || is_in(&self.include)) && !is_in(&self.exclude)
    }
}

/// A command that can follow a commit.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct AfterCommit {
    pub command: String,
    pub title: String,
}

#[derive(Default)]
pub(in crate::workbench) struct Api {
    pub offer: Offer,
    pub cards: cards::Cards,
    runs: BTreeMap<u64, Arc<AtomicBool>>,
    asks: BTreeMap<u64, async_channel::Sender<Value>>,
    count: u64,
    passwords: BTreeMap<String, (String, Instant)>,
}

impl Drop for Api {
    /// The extensions have gone, and nobody reads what Git says.
    fn drop(&mut self) {
        for stop in self.runs.values() {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Api {
    fn extra(&self, root: &Path) -> Option<&Extra> {
        let mut all = self.offer.repositories.iter();
        all.find(|extra| extra.root == root)
    }

    /// The last rules for a remote count, as in VS Code.
    pub fn protects(&self, root: &Path, branch: &str, remote: Option<&str>) -> bool {
        let Some((remote, extra)) = remote.zip(self.extra(root)) else {
            return false;
        };
        let mut all = extra.protection.iter();
        let rules = all.rfind(|protection| protection.remote == remote);
        rules.is_some_and(|found| found.rules.iter().any(|rule| rule.protects(branch)))
    }

    fn password(&mut self, host: &str) -> Option<String> {
        self.passwords
            .retain(|_, (_, since)| since.elapsed() < PATIENCE);
        let (password, _) = self.passwords.remove(host)?;
        Some(password)
    }
}

/// The address in a question of Git, and its host without a name.
fn address(prompt: &str) -> Option<(&'static str, &str, &str)> {
    let what = ["Username", "Password"];
    let what = what.into_iter().find(|word| prompt.starts_with(word))?;
    let (_, rest) = prompt.split_once('\'')?;
    let (address, _) = rest.split_once('\'')?;
    let (_, host) = address.split_once("://")?;
    let host = host.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    Some((what, address, host))
}

impl Flow {
    /// Let extensions do something, or nothing if they can't.
    async fn extensions(&mut self, what: &str, question: Value) -> Step<Value> {
        // They can run commands, which would wait for this one.
        let pause = self.exclusive;
        let answer = self.app(|app, _, cx| {
            if pause {
                app.git_update = None;
                cx.notify();
            }
            app.ask_extensions(what, question)
        })?;
        let answer = answer.recv().await.unwrap_or_default();
        if !pause {
            return Ok(answer);
        }
        loop {
            let root = self.root.clone();
            let is_free = self.app(|app, _, cx| {
                let is_free = !app.git_is_busy(cx);
                if is_free {
                    app.git_update = Some(root);
                }
                is_free
            })?;
            if is_free {
                return Ok(answer);
            }
            self.pause(Duration::from_millis(50)).await;
        }
    }

    /// The name or the password from an extension, before somebody is asked.
    pub(super) async fn login(&mut self, prompt: &str) -> Step<Option<String>> {
        let Some((what, address, host)) = address(prompt) else {
            return Ok(None);
        };
        if what == "Password" {
            return self.app(|app, _, _| app.git_api.password(host));
        }
        if !self.app(|app, _, _| app.git_api.offer.credentials)? {
            return Ok(None);
        }
        let question = json!({"address": address});
        let mut found = self.extensions("credentials", question).await?;
        let mut take = |key: &str| match found[key].take() {
            Value::String(text) => Some(text),
            _ => None,
        };
        let Some((name, password)) = take("username").zip(take("password")) else {
            return Ok(None);
        };
        self.app(|app, _, _| {
            let entry = (password, Instant::now());
            app.git_api.passwords.insert(host.to_owned(), entry);
        })?;
        Ok(Some(name))
    }

    /// An address to clone, if extensions know some. Nothing means that they
    /// do not, and the window asks on its own.
    pub(super) async fn source_from_extensions(&mut self) -> Step<Option<String>> {
        if !self.app(|app, _, _| app.git_api.offer.sources)? {
            return Ok(None);
        }
        match self.extensions("pickSource", json!({})).await? {
            Value::String(url) => Ok(Some(url)),
            _ => Err(flow::Stop::Quiet),
        }
    }

    /// Whether an extension has found a way around a push that failed.
    pub(super) async fn push_failed(
        &mut self,
        remote: &str,
        target: &str,
        error: &Failure,
    ) -> Step<bool> {
        if !self.app(|app, _, _| app.git_api.offer.push_errors)? {
            return Ok(false);
        }
        let question = json!({
            "root": self.root, "remote": remote, "target": target,
            "stdout": error.stdout, "stderr": error.stderr,
        });
        Ok(self.extensions("pushFailed", question).await? == true)
    }

    /// Let an extension make a remote. False means that no one can.
    pub(super) async fn publish_somewhere(&mut self, branch: &str) -> Step<bool> {
        let all = self.app(|app, _, _| app.git_api.offer.publishers.clone())?;
        let row = match all.len() {
            0 => return Ok(false),
            1 => 0,
            _ => {
                let rows = all.iter().enumerate().map(|(handle, publisher)| {
                    let icon = publisher.icon.as_ref();
                    let icon = icon.map_or_else(String::new, |icon| format!("$({icon}) "));
                    host::PickItem {
                        handle,
                        label: format!("{icon}Publish to {}", publisher.name),
                        always_show: true,
                        ..Default::default()
                    }
                });
                let text = format!("Pick a provider to publish the branch \"{branch}\" to:");
                self.choose(&text, rows.collect()).await?.0
            }
        };
        let question = json!({"root": self.root, "publisher": row});
        self.extensions("publish", question).await?;
        Ok(true)
    }

    pub(super) async fn run_after(&mut self, command: &str) -> Step {
        let question = json!({"root": self.root, "command": command});
        self.extensions("afterCommit", question).await.map(|_| ())
    }
}

impl Workbench {
    pub(super) fn ask_extensions(
        &mut self,
        what: &str,
        mut question: Value,
    ) -> async_channel::Receiver<Value> {
        let (sender, answer) = async_channel::bounded(1);
        if self.host.is_some() {
            self.git_api.count += 1;
            question["type"] = "gitAsk".into();
            question["id"] = self.git_api.count.into();
            question["what"] = what.into();
            self.git_api.asks.insert(self.git_api.count, sender);
            self.send(question);
        }
        answer
    }

    /// Extensions may know another text in the field of the repository.
    pub(super) fn tell_message(&self, root: &Path, text: &str) {
        self.send(json!({"type": "gitMessage", "root": root, "text": text}));
    }

    /// Whether extensions may use Git at all.
    fn git_api_works(&self) -> bool {
        self.git_may_run() && self.builtin_languages().git
    }

    pub(in crate::workbench) fn git_api_call(
        &mut self,
        request: Option<u64>,
        call: Call,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reply = |app: &Self, value: Option<Value>| {
            if let Some(request) = request {
                app.reply(request, value.is_some(), value.unwrap_or_default());
            }
        };
        match call {
            Call::Stop { id } => {
                if let Some(stop) = self.git_api.runs.get(&id) {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            Call::Answer { id, value } => {
                if let Some(ask) = self.git_api.asks.remove(&id) {
                    let _ = ask.try_send(value.0);
                }
            }
            _ if !self.git_api_works() => reply(self, None),
            Call::Run(run) => self.run_for_extensions(request, run, w, cx),
            Call::Program => {
                let root = self.git_root().to_owned();
                let find = cx.background_spawn(async move { Tool::outside(&root).program() });
                self.reply_later(request, cx, async move |_| {
                    let (path, version) = find.await?;
                    Some(json!({"path": path, "version": version}))
                });
            }
            Call::BranchName { root } => {
                let rules = self.branch_rules_in(&root);
                let find = cx.background_spawn(async move {
                    let refs = Tool::new(&root).and_then(|git| git.refs(true));
                    let taken: Vec<_> = refs.ok()?.into_iter().map(|item| item.name).collect();
                    rules.free_name(&taken).map(Value::from)
                });
                self.reply_later(request, cx, async move |_| find.await);
            }
            Call::Trash { root, paths } => {
                let is_known = self.known_roots().contains(&root);
                let delete = cx.background_spawn(async move {
                    let trash = |path: &PathBuf| workspace::operations::trash(&root, path).is_ok();
                    // All of them, also if one of them can't go.
                    let kept = paths.iter().filter(|path| !trash(path)).count();
                    (is_known && kept == 0).then_some(Value::Null)
                });
                self.reply_later(request, cx, async move |_| delete.await);
            }
            Call::Message { root, text } => self.set_message(&root, text, w, cx),
            Call::WorktreeCreated { root, path } => {
                if self.known_roots().contains(&root) {
                    self.furnish_worktree(&root, path, cx);
                }
            }
            Call::Offer(offer) => {
                self.git_api.offer = offer;
                self.git_api.cards.forget_extensions();
                cx.notify();
            }
        }
    }

    fn reply_later(
        &self,
        request: Option<u64>,
        cx: &mut Context<Self>,
        find: impl AsyncFnOnce(&mut gpui::AsyncApp) -> Option<Value> + 'static,
    ) {
        let (Some(request), Some(host)) = (request, &self.host) else {
            return;
        };
        // The answer belongs to this host, and not to one that comes later.
        let sender = host.sender.clone();
        cx.spawn(async move |_, cx| {
            let value = find(cx).await;
            let _ = sender.send(json!({
                "type": "result", "requestId": request,
                "ok": value.is_some(), "value": value.unwrap_or_default(),
            }));
        })
        .detach();
    }

    fn run_for_extensions(
        &mut self,
        request: Option<u64>,
        run: Run,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let output = host.sender.clone();
        // An automatic fetch asks nobody.
        let is_silent = run.env.contains_key("VSCODE_GIT_FETCH_SILENT");
        let env = if is_silent {
            vec![]
        } else {
            self.git_env(w, cx)
        };
        let stop = Arc::new(AtomicBool::new(false));
        let own = stop.clone();
        self.git_api.runs.insert(run.id, stop.clone());
        let (sender, said) = async_channel::bounded(1);
        let id = run.id;
        // Git can wait for an answer, so it does not take a thread that
        // others need.
        std::thread::spawn(move || {
            let input = run.input.and_then(|input| BASE64.decode(input).ok());
            let hear = |text: String| {
                let _ = output.send(json!({"type": "gitOutput", "id": id, "text": text}));
            };
            let hear: Option<&dyn Fn(String)> = if run.progress { Some(&hear) } else { None };
            let git = Tool::outside(&run.cwd).asking(env);
            let said = git.talk(&run.args, &run.env, input, &stop, hear);
            let value = said.ok().flatten().map(|said| {
                json!({
                    "code": said.code,
                    "stdout": BASE64.encode(said.stdout),
                    "stderr": BASE64.encode(said.stderr),
                })
            });
            let _ = sender.send_blocking(value);
        });
        let done = cx.spawn(async move |this, cx| {
            let value = said.recv().await.ok().flatten();
            let _ = this.update(cx, |app, _| {
                let runs = &mut app.git_api.runs;
                if runs.get(&id).is_some_and(|run| Arc::ptr_eq(run, &own)) {
                    runs.remove(&id);
                }
            });
            value
        });
        self.reply_later(request, cx, async move |_| done.await);
    }

    /// Commands of extensions, below those of the window.
    pub(in crate::workbench) fn more_after_commit(&self, menu: NativeMenu) -> NativeMenu {
        let all = self
            .git_api
            .extra(self.git_root())
            .map(|extra| &extra.after);
        let Some(all) = all.filter(|all| !all.is_empty()) else {
            return menu;
        };
        all.iter().fold(menu.separator(), |menu, then| {
            menu.menu(then.title.clone(), Box::new(then.clone()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_names_the_host_without_a_name() {
        let ask = "Username for 'https://example.invalid': ";
        let full = "https://example.invalid";
        assert_eq!(address(ask), Some(("Username", full, "example.invalid")));
        let ask = "Password for 'https://me@example.invalid:8080/a/b': ";
        let (what, _, host) = address(ask).unwrap();
        assert_eq!((what, host), ("Password", "example.invalid:8080"));
        for other in ["Continue?", "Username for host", "Password for 'host': "] {
            assert_eq!(address(other), None, "{other}");
        }
    }

    #[test]
    fn a_password_is_there_once_and_not_for_long() {
        let mut api = Api::default();
        let entry = |since| ("secret".to_string(), since);
        api.passwords.insert("a".into(), entry(Instant::now()));
        assert_eq!(api.password("b"), None);
        assert_eq!(api.password("a").as_deref(), Some("secret"));
        assert_eq!(api.password("a"), None);
        if let Some(before) = Instant::now().checked_sub(PATIENCE) {
            api.passwords.insert("a".into(), entry(before));
            assert_eq!(api.password("a"), None);
        }
    }

    #[test]
    fn rules_of_extensions_are_about_one_remote() {
        let offer = json!({
            "sources": false, "credentials": false, "pushErrors": true,
            "publishers": [{"name": "Somewhere", "icon": null}],
            "repositories": [{
                "root": "/a", "after": [{"command": "x", "title": "X"}],
                "protection": [
                    {"remote": "origin", "rules": [{"include": ["main"], "exclude": []}]},
                    {"remote": "origin", "rules": [
                        {"include": ["release/*"], "exclude": ["release/old"]},
                        {"include": [], "exclude": ["topic", "release/*", "main"]},
                    ]},
                ],
            }],
        });
        let mut api = Api::default();
        api.offer = serde_json::from_value(offer).unwrap();
        let root = Path::new("/a");
        let is = |branch, remote| api.protects(root, branch, remote);
        assert!(is("release/1", Some("origin")) && is("other", Some("origin")));
        for name in ["main", "topic", "release/old"] {
            assert!(!is(name, Some("origin")), "{name}");
        }
        assert!(!is("release/1", Some("other")) && !is("release/1", None));
        assert!(!api.protects(Path::new("/b"), "release/1", Some("origin")));
    }

    #[test]
    fn a_log_never_has_the_answer() {
        let text = json!({"op": "answer", "id": 1, "value": {"password": "secret"}});
        let call: Call = serde_json::from_value(text).unwrap();
        assert!(!format!("{call:?}").contains("secret"));
    }
}
