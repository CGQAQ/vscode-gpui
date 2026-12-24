//! Commands of Git that extensions run. They can name a file or a repository,
//! and they are done when Git is.
use super::*;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    branches::handles(id)
        || commits::handles(id)
        || finding::handles(id)
        || files::handles(id)
        || helper::handles(id)
        || staging::handles(id)
        || start::handles(id)
        || worktrees::handles(id)
        || worktrees::of_row(id).is_some()
}

/// The file or folder that a call names.
fn place(arg: &Value) -> Option<PathBuf> {
    let arg = arg.get(0).unwrap_or(arg);
    if let Some(path) = arg.as_str() {
        return Some(path.into());
    }
    let named = [arg, &arg["resourceUri"], &arg["rootUri"]];
    let path = named.iter().find_map(|uri| uri["fsPath"].as_str())?;
    Some(path.into())
}

/// The worktree below a repository that a call names.
fn row(arg: &Value) -> Option<PathBuf> {
    Some(arg.get(1)?["id"].as_str()?.into())
}

impl Workbench {
    pub(in crate::workbench) fn git_call(
        &mut self,
        request: u64,
        id: String,
        arg: &Value,
        text: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_new = start::handles(&id);
        // What comes from somewhere else is no place here.
        let path = place(arg).filter(|_| !is_new);
        let row = row(arg);
        let arg = if is_new { arg.clone() } else { Value::Null };
        cx.spawn_in(w, async move |this, cx| {
            let started = loop {
                let step = this.update_here(cx, |app, w, cx| {
                    if app.git_is_busy(cx) && !is_new {
                        return None;
                    }
                    let (sender, receiver) = async_channel::bounded::<()>(1);
                    app.git_folders.caller = Some(sender);
                    let ok = if is_new {
                        app.start_git(&id, &arg, text.clone(), w, cx)
                    } else {
                        app.run_git_call(&id, path.as_deref(), row.clone(), text.clone(), w, cx)
                    };
                    app.git_folders.caller = None;
                    Some((ok, receiver))
                });
                match step {
                    Ok(None) => {
                        let pause = Duration::from_millis(50);
                        cx.background_executor().timer(pause).await;
                    }
                    Ok(Some(started)) => break started,
                    Err(_) => return,
                }
            };
            let (ok, finished) = started;
            // It closes with the last step.
            let _ = finished.recv().await;
            let _ = this.update(cx, |app, _| app.reply(request, ok, Value::Null));
        })
        .detach();
    }

    fn run_git_call(
        &mut self,
        id: &str,
        path: Option<&Path>,
        row: Option<PathBuf>,
        text: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(path) = path.filter(|_| worktrees::place(id).is_some()) {
            self.worktree_command(id, Some(path.to_owned()), w, cx);
            return true;
        }
        if helper::handles(id) {
            self.editor_message_command(id, path, w, cx);
            return true;
        }
        if finding::handles(id) {
            match path {
                Some(path) => return self.finding_named(id, path, cx),
                None => self.finding_command(id, w, cx),
            }
            return true;
        }
        if let Some(path) = path {
            let Some(own) = self.repositories.around(path).map(|known| known.id) else {
                return false;
            };
            if self.repositories.shown != Some(own) {
                self.show_known(own, w, cx);
            }
            if self.scm.active.is_some() {
                self.select_provider(None, cx);
            }
            if let (Some(id), Some(row)) = (worktrees::of_row(id), row) {
                self.act_on_worktree(id, row, w, cx);
                return true;
            }
            if self.stage_named(id, path, w, cx) || self.file_named(id, path, w, cx) {
                return true;
            }
        }
        if worktrees::of_row(id).is_some() {
            self.artifact_command(id, w, cx);
            return true;
        }
        match text {
            Some(text) if branches::handles(id) => self.branch_command(id, Some(text), w, cx),
            _ => self.git_command(id, w, cx),
        }
        true
    }
}

#[test]
fn calls_name_a_file_or_a_repository() {
    let uri = json!({"scheme": "file", "path": "/a", "fsPath": "/a"});
    let resource = json!({"resourceUri": uri});
    for arg in [
        &uri,
        &json!([uri]),
        &resource,
        &json!([resource]),
        &json!({"rootUri": uri}),
    ] {
        assert_eq!(place(arg), Some("/a".into()), "{arg}");
    }
    assert_eq!(place(&json!("/a")), Some("/a".into()));
    assert_eq!(place(&Value::Null), None);
    assert_eq!(place(&json!({"command": "x"})), None);
    let tree = json!([uri, {"id": "/b"}]);
    assert_eq!(
        (place(&tree), row(&tree)),
        (Some("/a".into()), Some("/b".into()))
    );
    assert_eq!(row(&json!([uri])), None);
    assert_eq!(row(&json!("/a")), None);
}
