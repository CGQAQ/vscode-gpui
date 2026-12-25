//! Commands of Git that extensions run. They can name a file or a repository,
//! and they are done when Git is.
use super::*;
use crate::remote;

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

/// A path as an extension writes it. In a folder of another computer it is one
/// over there, and never one of this computer.
fn named(text: &str, authority: Option<&str>) -> Option<PathBuf> {
    let Some(authority) = authority else {
        return Some(text.into());
    };
    let drive = matches!(text.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    remote::parse(text).or_else(|| match drive {
        true => remote::path(authority, &format!("/{}", text.replace('\\', "/"))),
        false => remote::path(authority, text),
    })
}

/// The file or folder that a call names. An error if that isn't where Git runs.
fn place(arg: &Value, authority: Option<&str>) -> Result<Option<PathBuf>, ()> {
    let arg = arg.get(0).unwrap_or(arg);
    let path = if let Some(path) = arg.as_str() {
        named(path, authority)
    } else {
        let all = [arg, &arg["resourceUri"], &arg["rootUri"]];
        let Some(uri) = all.into_iter().find(|uri| uri["fsPath"].is_string()) else {
            return Ok(None);
        };
        let field = |name: &str| uri[name].as_str();
        match authority {
            Some(_) if field("scheme") == Some("file") => None,
            Some(authority) => field("path").and_then(|path| remote::path(authority, path)),
            None => field("fsPath").map(PathBuf::from),
        }
    };
    path.map(Some).ok_or(())
}

/// The worktree below a repository that a call names.
fn row(arg: &Value, authority: Option<&str>) -> Option<PathBuf> {
    named(arg.get(1)?["id"].as_str()?, authority)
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
        let place = match is_new {
            true => Ok(None),
            false => place(arg, self.authority()),
        };
        let Ok(path) = place else {
            return self.reply(request, false, Value::Null);
        };
        let row = row(arg, self.authority());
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
            let own = match staging::handles(id) || files::handles(id) {
                true => self.repositories.holder(path),
                false => self.repositories.around(path),
            };
            let Some(own) = own.map(|known| known.id) else {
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
        assert_eq!(place(arg, None), Ok(Some("/a".into())), "{arg}");
    }
    assert_eq!(place(&json!("/a"), None), Ok(Some("/a".into())));
    assert_eq!(place(&Value::Null, None), Ok(None));
    assert_eq!(place(&json!({"command": "x"}), None), Ok(None));
    let tree = json!([uri, {"id": "/b"}]);
    assert_eq!(place(&tree, None), Ok(Some("/a".into())));
    assert_eq!(row(&tree, None), Some("/b".into()));
    assert_eq!(row(&json!([uri]), None), None);
    assert_eq!(row(&json!("/a"), None), None);
}

#[test]
fn calls_never_lead_from_another_computer_to_this_one() {
    let box_ = Some("ssh+box");
    let at = |path| remote::path("ssh+box", path);
    let far = json!({"scheme": "vscode-remote", "path": "/a/b", "fsPath": "\\a\\b"});
    let git = json!({"scheme": "git", "path": "/a/b", "fsPath": "\\a\\b"});
    for arg in [&far, &git, &json!([far]), &json!({"rootUri": far})] {
        assert_eq!(place(arg, box_), Ok(at("/a/b")), "{arg}");
    }
    for (text, path) in [
        ("/a/b", "/a/b"),
        ("C:\\a\\b", "/c:/a/b"),
        ("vscode-remote://ssh%2Bbox/a/b", "/a/b"),
    ] {
        assert_eq!(place(&json!(text), box_), Ok(at(path)), "{text}");
        assert_eq!(row(&json!([far, {"id": text}]), box_), at(path), "{text}");
    }
    let here = json!({"scheme": "file", "path": "/a", "fsPath": "/a"});
    for arg in [here, json!("a/b"), json!("main")] {
        assert_eq!(place(&arg, box_), Err(()), "{arg}");
    }
    assert_eq!(place(&Value::Null, box_), Ok(None));
}
