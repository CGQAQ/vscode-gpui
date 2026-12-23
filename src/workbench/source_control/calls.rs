//! Commands of Git that extensions run. They can name a file or a repository,
//! and they are done when Git is.
use super::*;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    branches::handles(id) || commits::handles(id) || staging::handles(id)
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
        let path = place(arg);
        cx.spawn_in(w, async move |this, cx| {
            let started = loop {
                let step = this.update_in(cx, |app, w, cx| {
                    if app.git_is_busy(cx) {
                        return None;
                    }
                    let (sender, receiver) = async_channel::bounded::<()>(1);
                    app.git_folders.caller = Some(sender);
                    let ok = app.run_git_call(&id, path.as_deref(), text.clone(), w, cx);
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
        text: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(path) = path {
            let folders = self.workspace.project.folders.iter().enumerate();
            let around = folders.filter(|(_, folder)| path.starts_with(&folder.path));
            let inner = around.max_by_key(|(_, folder)| folder.path.as_os_str().len());
            let Some(ix) = inner.map(|(ix, _)| ix) else {
                return false;
            };
            if ix != self.git_folders.selected {
                self.show_folder(ix, w, cx);
            }
            if self.scm.active.is_some() {
                self.select_provider(None, cx);
            }
            if self.stage_named(id, path, w, cx) {
                return true;
            }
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
}
