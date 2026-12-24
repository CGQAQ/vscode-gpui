//! Commands of VS Code about one extension. Whoever runs them names its ID,
//! so they aren't in the palette.
use super::*;
use installs::Question;
use registry::versions::{self, Choice};

pub(in crate::workbench) const UNSIGNED: &str = "workbench.extensions.action.installUnsigned";
const SHOW: &str = "workbench.extensions.action.showRecommendedExtension";
const INSTALL: &str = "workbench.extensions.action.installRecommendedExtension";
const SYNC: &str = "workbench.extensions.action.toggleIgnoreExtension";
const NOT_SYNCED: &str = "settingsSync.ignoredExtensions";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, UNSIGNED | SHOW | INSTALL | SYNC | everywhere::TOGGLE)
}

/// Settings Sync leaves these extensions alone. An ID after a minus is one
/// that it takes in any case.
fn toggled(list: &Value, ids: &[String]) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    let list = list.filter_map(|id| Some(id.as_str()?.to_lowercase()));
    let mut list: Vec<_> = list.collect();
    for id in ids {
        let id = id.to_lowercase();
        let ignored = list.contains(&id);
        list.retain(|own| own.strip_prefix('-').unwrap_or(own) != id);
        if !ignored {
            list.push(id);
        }
    }
    list
}

/// What to install, and whether the registry has a signature for it.
fn look_up(id: &str) -> anyhow::Result<(Choice, bool)> {
    let choice = versions::latest(id, false)?;
    let choice =
        choice.with_context(|| format!("Open VSX has no version of {id} for this editor"))?;
    let signed = choice.is_signed(id)?;
    Ok((choice, signed))
}

impl Workbench {
    /// False if the command has nothing to do for this extension.
    pub(in crate::workbench) fn named_request(
        &mut self,
        command: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match command {
            SHOW => self.find_and_show(id, w, cx),
            INSTALL => {
                self.find_and_show(id, w, cx);
                if self.is_installed(id) || self.local_info(id).is_some() {
                    return true;
                }
                let title = "Look up the recommended extension?";
                self.look_up(title, id, vec![id.to_owned()], "", w, cx);
            }
            UNSIGNED => return self.install_unsigned(id, w, cx),
            everywhere::TOGGLE => return self.toggle_everywhere(id, w, cx),
            SYNC if self.is_installed(id) => {
                let mut ids = vec![id.to_owned()];
                ids.extend(self.members_of(id));
                let list = toggled(&self.settings.user[NOT_SYNCED], &ids);
                let list = match list.is_empty() {
                    true => Value::Null,
                    false => json!(list),
                };
                self.set_preference(false, NOT_SYNCED, list, cx);
            }
            _ => return false,
        }
        true
    }

    /// Search for an extension and open its page.
    fn find_and_show(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.search_for_extensions(&format!("@id:{id}"), w, cx);
        if self.is_installed(id) || self.local_info(id).is_some() {
            return self.preview_local(id, w, cx);
        }
        if self.disable_extensions {
            return;
        }
        let id = id.to_owned();
        cx.spawn_in(w, async move |this, cx| {
            // The search in the view says what is wrong if there is no answer.
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let waits = this.update_here(cx, |app, w, cx| {
                    let same = app.gallery.term(cx) == format!("@id:{id}");
                    if !same || app.gallery.searching {
                        return same;
                    }
                    if let Some(item) = app.listing(&id).cloned() {
                        app.preview_listing(item, w, cx);
                    }
                    false
                });
                if !waits.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Ask before anything is sent, and before a package without a signature
    /// is downloaded.
    fn install_unsigned(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || self.is_installed(id)
            || self.local_info(id).is_some()
        {
            return false;
        }
        let id = id.to_owned();
        let (name, known) = match self.listing(&id) {
            Some(item) => (item.display_name.clone(), item.unsigned),
            None => (id.clone(), false),
        };
        let own = id.clone();
        let background = cx.background_executor().clone();
        self.gallery.installing = Some(id.clone());
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let unsigned = format!(
                "'{name}' is an extension from an unknown source. Are you sure you want to install?"
            );
            let unsigned = (&*unsigned, "Extension is not signed.", "Install Anyway");
            let detail = format!(
                "Code GPUI will send this extension ID to Open VSX. If the newest version has a \
                 signature, it is downloaded for review. If not, you are asked first.\n\n{own}"
            );
            let look = ("Look up the extension?", &*detail, "Look Up");
            let answer = async {
                let mut ask = async |(title, detail, yes): (&str, &str, &str)| {
                    let buttons = ["Cancel", yes];
                    let level = PromptLevel::Warning;
                    let prompt = cx.update(|w, cx| w.ask(level, title, Some(detail), &buttons, cx));
                    Ok::<_, anyhow::Error>(matches!(prompt?.await, Ok(1)))
                };
                if !ask(if known { unsigned } else { look }).await? {
                    return Ok(None);
                }
                let found = background.spawn(async move { look_up(&own) });
                let (choice, signed) = found.await?;
                let go = signed || known || ask(unsigned).await?;
                Ok::<_, anyhow::Error>(go.then_some(choice))
            }
            .await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.installing = None;
                cx.notify();
                match answer {
                    Ok(None) => {}
                    Ok(Some(choice)) => {
                        let own = id.clone();
                        let wish = crate::installed::channels::Wish::Next;
                        app.install_as(id, Question::default(), wish, w, cx, move |dir| {
                            let (package, source) = choice.fetch(&own, dir)?;
                            Ok(Some((package, source, None)))
                        });
                    }
                    Err(error) => app.message("error", format!("Install failed. {error:#}"), cx),
                }
            });
        })
        .detach();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_goes_into_the_list_and_out_again() {
        let ids = ["A.pack".to_owned(), "a.member".to_owned()];
        let list = json!(["b.other", "-a.member", "A.Pack", 3]);
        assert_eq!(toggled(&list, &ids), ["b.other", "a.member"]);
        assert_eq!(toggled(&Value::Null, &ids), ["a.pack", "a.member"]);
        assert_eq!(toggled(&json!(["a.pack"]), &ids[..1]), [""; 0]);
    }
}
