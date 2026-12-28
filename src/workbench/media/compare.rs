//! Comparisons of pictures, sounds and videos: which files are compared that
//! way, and their tabs. A file on the disk is followed, all other versions stay
//! as they are.
use super::*;
use crate::workbench::custom::compared::Pages;
use base64::prelude::*;
use pair::{Event, Origin, Sides};

const ASSOCIATIONS: &str = "workbench.diffEditorAssociations";
/// The most that a version from Git or an extension can have.
pub(in crate::workbench) const MAX_KEPT: usize = 64 * 1024 * 1024;
const MAX_TEXT: usize = 16 * 1024 * 1024;

/// Two versions of a picture, a sound or a video.
pub(in crate::workbench) struct Versions {
    pub title: String,
    pub addresses: [String; 2],
    /// A version is missing if the file is new or was deleted.
    pub sources: [Option<Source>; 2],
    pub origin: Origin,
}

/// A side as an extension sends it.
fn source(uri: &str, data: Option<String>) -> Option<Source> {
    let Some(data) = data else {
        // Other addresses can look like a path on macOS and Linux.
        return crate::address::file(uri).map(Source::File);
    };
    let uri = crate::address::parts(uri)?;
    let bytes = BASE64_STANDARD.decode(data).ok()?;
    let name = uri.path().rsplit('/').next().unwrap_or_default();
    Some(Source::Kept(name.into(), bytes.into()))
}

/// The path in an address, which can be one of Git or of an extension.
pub(in crate::workbench) fn compared_path(uri: &str) -> PathBuf {
    let path = || Some(crate::address::parts(uri)?.path().into());
    diff::commands::place(uri).or_else(path).unwrap_or_default()
}

impl Workbench {
    /// Whether a comparison shows pictures, sounds or videos. The file on the
    /// right decides.
    pub(in crate::workbench) fn compares_images(&self, path: &Path) -> bool {
        self.compared_kind(path).is_some()
    }

    pub(in crate::workbench) fn compared_kind(&self, path: &Path) -> Option<Kind> {
        let plays = |kind: &Kind| *kind != Kind::Pdf;
        let wanted = [ASSOCIATIONS, super::ASSOCIATIONS].iter().find_map(|key| {
            associated(&self.settings.merged(Some(path), key), path)
                .filter(|id| id == "default" || Kind::named(id).is_some_and(|kind| plays(&kind)))
        });
        match wanted {
            Some(id) => Kind::named(&id),
            None => Kind::of(path).filter(plays),
        }
    }

    /// Whether the user wants the text of a file that has another comparison.
    pub(in crate::workbench) fn compares_as_text(&self, path: &Path) -> bool {
        let wanted = [ASSOCIATIONS, super::ASSOCIATIONS]
            .iter()
            .find_map(|key| associated(&self.settings.merged(Some(path), key), path));
        wanted.is_some_and(|id| id == "default")
    }

    /// Compare pictures, sounds or videos, in the tab that compares them already
    /// if there is one.
    pub(in crate::workbench) fn show_images(
        &mut self,
        versions: Versions,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let [original, modified] = &versions.addresses;
        let path = compared_path(modified);
        let kind = self.compared_kind(&path).unwrap_or_default();
        let options = self.player_options(&path, kind, false);
        let shown = |tab: &Tab| {
            matches!(tab, Tab::Images(pair) if pair.pages.is_none()
                && pair.original == *original && pair.modified == *modified)
        };
        if let Some(ix) = self.tabs.iter().position(shown) {
            if let Tab::Images(pair) = &mut self.tabs[ix] {
                (pair.title, pair.origin) = (versions.title, versions.origin);
                pair.given = versions.sources.each_ref().map(Option::is_some);
                pair.sides
                    .update(cx, |sides, cx| sides.replace(versions.sources, options, cx));
            }
            return self.place_tab(ix, placement, w, cx);
        }
        let ix = self.add_pair(versions, None, options, w, cx);
        self.place_tab(ix, placement, w, cx)
    }

    /// Another tab for a comparison. It is in no group yet.
    pub(in crate::workbench) fn add_pair(
        &mut self,
        versions: Versions,
        pages: Option<Pages>,
        options: player::Options,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let Versions {
            title,
            addresses: [original, modified],
            sources,
            origin,
        } = versions;
        self.media.last += 1;
        let id = self.media.last;
        let given = sources.each_ref().map(Option::is_some);
        let sides = cx.new(|cx| Sides::new(sources, options, cx));
        let follow = [
            cx.observe(&sides, |_, _, cx| cx.notify()),
            cx.subscribe_here(&sides, w, move |app, _, event, w, cx| match event {
                Event::AsText(side) => app.side_as_text(id, *side, w, cx),
                Event::Player(event) => {
                    let shows = |tab: &Tab| matches!(tab, Tab::Images(pair) if pair.id == id);
                    if let Some(ix) = app.tabs.iter().position(shows) {
                        app.player_event(ix, event, w, cx);
                    }
                }
            }),
        ];
        self.tabs.push(Tab::Images(Box::new(Pair {
            id,
            title,
            original,
            modified,
            origin,
            sides,
            given,
            pages,
            _follow: follow,
        })));
        self.tabs.len() - 1
    }

    /// An extension wants to compare pictures.
    pub(in crate::workbench) fn open_image_diff(
        &self,
        request: host::ImageDiff,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let sides = [
            (request.original.clone(), request.before),
            (request.modified.clone(), request.after),
        ];
        let sources =
            cx.background_spawn(async move { sides.map(|(uri, data)| source(&uri, data)) });
        let (id, placement) = (request.request_id, request.placement);
        let (title, addresses) = (request.title, [request.original, request.modified]);
        cx.spawn_in(w, async move |this, cx| {
            let sources = sources.await;
            let _ = this.update_here(cx, |app, w, cx| {
                // Another host does not know this request.
                if !(app.host.as_ref()).is_some_and(|host| host.sender.same_channel(&sender)) {
                    return;
                }
                if sources.iter().any(Option::is_none) {
                    return app.reply(id, false, Value::Null);
                }
                let versions = Versions {
                    title,
                    addresses,
                    sources,
                    origin: Origin {
                        provided: true,
                        ..Default::default()
                    },
                };
                app.show_images(versions, placement, w, cx);
                app.reply(id, true, Value::Null);
            });
        })
        .detach();
    }

    /// Show the text of one side in an editor of its own.
    fn side_as_text(&mut self, id: u64, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        let pair = self.tabs.iter().find_map(|tab| match tab {
            Tab::Images(pair) if pair.id == id => Some(pair),
            _ => None,
        });
        let source = pair.and_then(|pair| pair.sides.read(cx).source(side));
        let Some((pair, source)) = pair.zip(source) else {
            return;
        };
        let uri = [&pair.original, &pair.modified][side].clone();
        let placement = host::Placement {
            preview: Some(false),
            ..Default::default()
        };
        let (path, contents) = match source {
            Source::File(path) => {
                self.open_file_as(&path, None, false, placement, w, cx);
                return;
            }
            Source::Kept(path, contents) => (path, contents),
        };
        let title = name(&path);
        let text = match std::str::from_utf8(&contents) {
            Ok(text) if text.len() <= MAX_TEXT && !text.contains('\0') => text,
            _ => {
                let text = format!("{title} can't be shown as text.");
                return self.message("warn", text, cx);
            }
        };
        let document = host::VirtualDocument {
            draft: None,
            draft_history: None,
            crlf: None,
            debug_session: None,
            debug_context: None,
            writable: false,
            request_id: None,
            label: host::VirtualLabel {
                model: 0,
                uri,
                title,
                resource_label: Some(workspace::full_label(&path)),
                description: None,
            },
            language_id: document::language(&path).to_owned(),
            text: local_history::plain(text),
            version: 0,
            anchor: None,
            active_position: None,
            placement,
        };
        self.virtual_document(document, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_have_the_path_that_decides() {
        for uri in ["own:/a/clip.mp4?1", "own://site/a/clip.mp4"] {
            assert_eq!(Kind::of(&compared_path(uri)), Some(Kind::Video), "{uri}");
        }
        assert_eq!(Kind::of(&compared_path("own:/a/b?clip.mp4")), None);
    }

    #[test]
    fn sides_of_extensions_are_files_or_contents() {
        let kept = source("own:/a%20b/old.PNG?1", Some("AQID".into()));
        assert!(matches!(kept, Some(Source::Kept(name, bytes))
            if name == Path::new("old.PNG") && *bytes == [1, 2, 3]));
        assert!(source("own:/a.png", Some("no data".into())).is_none());
        assert!(source("own:/a.png", None).is_none());
        let path = std::env::temp_dir().join("a b.png");
        let uri = url::Url::from_file_path(&path).unwrap();
        assert!(matches!(source(uri.as_str(), None), Some(Source::File(file)) if file == path));
    }
}
