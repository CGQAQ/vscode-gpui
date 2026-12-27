//! Searches in folders that are not on this computer. The extension host of the
//! server does them, or the extension that provides the folder, and tells piece
//! by piece what it finds. Many extensions can't search.
use super::*;
use crate::remote::provided;
use crate::workspace::{
    Project,
    search::{
        self, Buffers, Query, Results,
        there::{self, Answer},
    },
};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use async_channel::{Receiver, Sender};
use gpui::{AsyncApp, WeakEntity};
use std::collections::HashMap;

/// A new extension host hears a question again, but not forever.
const TRIES: usize = 3;

#[derive(Default)]
pub(super) struct Questions {
    last: u64,
    all: HashMap<u64, Sender<Told>>,
}

/// What the extension host says about a question.
pub(in crate::workbench) enum Told {
    Lines(PathBuf, Vec<there::Line>),
    Names(Vec<PathBuf>),
    Cells(PathBuf, Vec<search::cells::Closed>),
    End(Result<End>),
}

pub(in crate::workbench) struct End {
    pub open: Vec<PathBuf>,
    pub limited: bool,
    pub unable: Vec<String>,
}

/// The files of the folders over there, and what is missing.
#[derive(Default)]
pub(in crate::workbench) struct Names {
    pub paths: Vec<PathBuf>,
    pub note: Option<String>,
    /// Nobody lists the files of these.
    pub unable: Vec<String>,
}

/// The names of the folders with these schemes, as a part of a sentence, and
/// whether there are more than one.
pub(in crate::workbench) fn named(project: &Project, schemes: &[String]) -> Option<(String, bool)> {
    let folders = project.folders.iter().filter(|folder| {
        let scheme = provided::scheme(&folder.path);
        scheme.is_some_and(|own| schemes.iter().any(|scheme| scheme == own))
    });
    let mut names: Vec<_> = folders.map(|folder| format!("“{}”", folder.name)).collect();
    let last = names.pop()?;
    Some(match names.is_empty() {
        true => (last, false),
        false => (format!("{} and {last}", names.join(", ")), true),
    })
}

/// The question for a search. Open files are searched here.
fn question(query: &Query, buffers: &Buffers) -> Value {
    let mut open: Vec<_> = buffers.open().filter(|path| remote::is(path)).collect();
    open.sort();
    let context = query.editor.as_ref().map_or(0, |editor| editor.context);
    json!({"type": "searchThere", "query": {
        "pattern": {"pattern": query.term, "isRegExp": query.regex,
            "isCaseSensitive": query.case, "isWordMatch": query.word},
        "include": query.include, "exclude": query.exclude, "all": query.ignore_excludes,
        "open": open, "onlyOpen": query.only_open, "context": context,
        "most": query.rules.limit, "smartCase": query.rules.smart_case,
    }})
}

impl Workbench {
    pub(in crate::workbench) fn ask_there(
        &mut self,
        mut question: Value,
    ) -> Result<Receiver<Told>> {
        ensure!(self.distant.reach() != Reach::Lost, self.unconnected());
        let place = match self.authority() {
            Some(authority) => format!("on {}", remote::place(authority)),
            None => "here".to_owned(),
        };
        ensure!(
            !self.runs_none_there() && self.host.is_some(),
            "No extensions run {place}, and only they can search in this folder."
        );
        self.forget_searches();
        let questions = &mut self.distant.questions;
        questions.last += 1;
        question["id"] = questions.last.into();
        let (tell, told) = async_channel::unbounded();
        questions.all.insert(questions.last, tell);
        self.send(question);
        Ok(told)
    }

    /// Nobody waits any more for the answers to these.
    fn forget_searches(&mut self) {
        let questions = &mut self.distant.questions.all;
        let gone = questions.extract_if(|_, tell| tell.is_closed());
        let gone: Vec<_> = gone.map(|(id, _)| id).collect();
        for id in gone {
            self.send(json!({"type": "forgetSearch", "id": id}));
        }
    }

    pub(in crate::workbench) fn told_there(&mut self, id: u64, told: Told) {
        let ends = matches!(told, Told::End(_));
        if let Some(tell) = self.distant.questions.all.get(&id) {
            let _ = tell.try_send(told);
        }
        if ends {
            self.distant.questions.all.remove(&id);
        }
        self.forget_searches();
    }

    /// The connection is lost, so no answer comes any more.
    pub(super) fn lose_searches(&mut self) {
        for (_, tell) in std::mem::take(&mut self.distant.questions.all) {
            let _ = tell.try_send(Told::End(Err(anyhow!(self.unconnected()))));
        }
    }

    /// The extension host has ended, and with it all its answers.
    pub(in crate::workbench) fn end_searches(&mut self) {
        self.distant.questions.all.clear();
    }

    async fn answer_there(
        this: &WeakEntity<Self>,
        question: Value,
        cx: &mut AsyncApp,
    ) -> Result<Answer> {
        for _ in 0..TRIES {
            let told = this.update(cx, |app, _| app.ask_there(question.clone()))??;
            let mut answer = Answer::default();
            while let Ok(told) = told.recv().await {
                match told {
                    Told::Lines(path, lines) => {
                        answer.files.entry(path).or_default().extend(lines);
                    }
                    Told::Names(names) => answer.names.extend(names),
                    Told::Cells(..) => (),
                    Told::End(end) => {
                        let end = end?;
                        answer.open = end.open;
                        answer.limited = end.limited;
                        answer.unable = end.unable;
                        return Ok(answer);
                    }
                }
            }
        }
        bail!("The extension host ended before the search did.")
    }

    /// Search the folders of this window, wherever they are.
    pub(in crate::workbench) async fn find_text(
        this: &WeakEntity<Self>,
        query: Query,
        cx: &mut AsyncApp,
    ) -> Result<Results> {
        let known = this.update(cx, |app, cx| {
            (
                app.workspace.project.clone(),
                app.workspace.excludes.clone(),
                app.search_buffers(query.only_open, cx),
                app.settings.clone(),
            )
        });
        let (project, excludes, mut buffers, settings) = known?;
        Self::read_closed(this, &query, None, &mut buffers, cx).await?;
        let is_far = project.authority().is_some();
        let (mut answer, mut note) = (None, None);
        if is_far || project.has_provided() {
            query.check()?;
            match Self::answer_there(this, question(&query, &buffers), cx).await {
                Ok(found) => answer = Some(found),
                Err(error) if is_far => return Err(error),
                // The other folders and open files can still have something.
                Err(error) => note = Some(format!("{error:#}")),
            }
        }
        if let Some(found) = &answer
            && let Some((names, many)) = named(&project, &found.unable)
        {
            let its = if many { "their" } else { "its" };
            note = Some(format!(
                "No extension can search in {names}, so only {its} open files were searched."
            ));
        }
        // Dropping the search also asks a walk that is under way to stop.
        let guard = Arc::new(());
        let weak = Arc::downgrade(&guard);
        let found = cx.background_spawn(async move {
            let stopped = || weak.strong_count() == 0;
            let encoding = |path: &Path| settings.default_encoding(Some(path)).encoding;
            let mut results = match answer {
                Some(answer) if is_far => there::results(&query, answer, &buffers, stopped)?,
                Some(answer) => {
                    let (open, more) = answer.divide(&buffers);
                    let mut results =
                        search::find_all(&project, &excludes, &query, &open, encoding, stopped)?;
                    let mut rest = query.clone();
                    rest.rules.limit = rest.rules.limit.saturating_sub(results.hits.len());
                    results.join(there::results(&rest, more, &buffers, stopped)?);
                    results
                }
                None => search::find_all(&project, &excludes, &query, &buffers, encoding, stopped)?,
            };
            results.note = note;
            Ok(results)
        });
        let found = found.await;
        drop(guard);
        found
    }

    /// The files over there that a search with these fields reads.
    pub(in crate::workbench) async fn searched_there(
        this: &WeakEntity<Self>,
        query: &Query,
        cx: &mut AsyncApp,
    ) -> Result<Vec<PathBuf>> {
        let question = json!({"type": "listThere", "ignored": query.ignore_excludes,
            "include": query.include, "exclude": query.exclude});
        Ok(Self::answer_there(this, question, cx).await?.names)
    }

    /// All files over there that Quick Open can show, or with `ignored` also
    /// those that Git ignores.
    pub(in crate::workbench) async fn names_there(
        this: &WeakEntity<Self>,
        ignored: bool,
        cx: &mut AsyncApp,
    ) -> Result<Names> {
        let question = json!({"type": "listThere", "ignored": ignored});
        let answer = Self::answer_there(this, question, cx).await?;
        let mut names = Names {
            paths: answer.names,
            note: None,
            unable: answer.unable,
        };
        this.read_with(cx, |app, _| {
            let project = &app.workspace.project;
            let Some((folders, _)) = named(project, &names.unable) else {
                return;
            };
            names.note = Some(format!(
                "No extension can find files in {folders} by name. Explorer shows them."
            ));
            // The ones in editors are known without anybody's help.
            let open = app.tabs.iter().filter_map(Tab::file);
            let open = open.filter(|path| {
                let scheme = provided::scheme(path);
                scheme.is_some_and(|own| names.unable.iter().any(|scheme| scheme == own))
                    && project.folder(path).is_some()
            });
            names.paths.extend(open.map(Into::into));
            names.paths.sort();
            names.paths.dedup();
        })?;
        Ok(names)
    }
}

/// Bring the files here that no editor has open, so that they can be changed.
pub(in crate::workbench) async fn bring(
    this: &WeakEntity<Workbench>,
    paths: &[PathBuf],
    cx: &mut AsyncApp,
) -> Result<Vec<disk::Loaded>> {
    let closed = this.read_with(cx, |app, _| {
        let closed = paths
            .iter()
            .filter(|path| remote::is(path) && app.index(path).is_none());
        closed.cloned().collect::<Vec<_>>()
    });
    let most = document::MOST as u64;
    let files = closed.context("The window has closed")?.into_iter();
    let files: Vec<_> = files
        .map(|path| cx.background_spawn(disk::load(path, most)))
        .collect();
    let mut all = vec![];
    for file in files {
        all.push(file.await);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_has_what_the_fields_of_a_search_say() {
        let open = remote::path("test+box", "/work/a b.txt").unwrap();
        let buffers = Buffers::from([(open, (1, "text".into()))]);
        let query = Query {
            term: "one\ntwo".into(),
            word: true,
            include: "./src, *.{ts,js}".into(),
            only_open: true,
            editor: Some(search::EditorOptions {
                context: 2,
                path: None,
            }),
            ..Default::default()
        };
        let mut question = question(&query, &buffers);
        remote::to_host(&mut question);
        let query = &question["query"];
        assert_eq!(
            query["open"],
            json!(["vscode-remote://test%2Bbox/work/a%20b.txt"])
        );
        assert_eq!(query["pattern"]["pattern"], "one\ntwo");
        assert_eq!(query["include"], "./src, *.{ts,js}");
        assert_eq!(
            (&query["context"], &query["most"]),
            (&json!(2), &json!(search::MAX_MATCHES))
        );
        assert!(query["onlyOpen"] == true && query["all"] == false);
    }
}
