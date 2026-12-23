//! Views that extensions add below the content of Explorer, Source Control,
//! Run and Debug or Testing. They go where that container goes.
use super::*;

impl Builtin {
    /// What the extension host calls a container that takes other views.
    pub fn container(self) -> Option<&'static str> {
        match self {
            Self::Explorer => Some("workbench.view.explorer"),
            Self::Git => Some("workbench.view.scm"),
            Self::Debug => Some("workbench.view.debug"),
            Self::Testing => Some("workbench.view.extension.test"),
            Self::Search | Self::Extensions => None,
        }
    }

    pub fn named(container: &str) -> Option<Self> {
        let named = |kind: &Self| kind.container() == Some(container);
        Self::ALL.into_iter().find(named)
    }

    /// Its own content among the views of extensions.
    pub fn content(self) -> &'static str {
        match self {
            Self::Explorer => "workbench.explorer.fileView",
            Self::Search => "workbench.view.search",
            Self::Git => "workbench.scm",
            Self::Debug => "workbench.debug.content",
            Self::Extensions => "workbench.extensions.content",
            Self::Testing => "workbench.view.testing",
        }
    }

    /// The header above that content. Explorer and Run and Debug have headers
    /// inside of it.
    pub fn heading(self) -> Option<&'static str> {
        match self {
            Self::Git => Some("Changes"),
            Self::Testing => Some("Test Explorer"),
            _ => None,
        }
    }

    pub(super) fn with_content(view: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.content() == view)
    }

    /// How much more room its content has than another view.
    pub(super) fn share(self) -> f32 {
        if self == Self::Git { 2. } else { 4. }
    }
}

impl Locations {
    /// The built-in container that an extension chose for its view.
    fn chosen(record: &Record) -> Option<Builtin> {
        Builtin::named(record.view.container.as_deref()?)
    }

    fn placement(&self, record: &Record) -> Option<Side> {
        let moved = self.moved.iter().find(|p| p.key == record.key);
        moved.map(|p| p.side)
    }

    /// Where a view is that nobody moved.
    pub(super) fn usual(&self, record: &Record) -> Side {
        Self::chosen(record).map_or(record.original, |kind| self.native.side(kind))
    }

    pub(super) fn current(&self, record: &Record) -> Side {
        self.placement(record).unwrap_or_else(|| self.usual(record))
    }

    /// Whether the user gave a view a place of its own.
    pub(super) fn away(&self, record: &Record) -> bool {
        match Self::chosen(record) {
            Some(_) => self.placement(record).is_some(),
            None => self.current(record) != record.original,
        }
    }

    /// The built-in container that shows a view.
    pub fn within(&self, view: &str) -> Option<Builtin> {
        let record = self.record(view)?;
        Self::chosen(record).filter(|_| !self.away(record))
    }

    /// The built-in container that a moved view came from.
    pub fn came_from(&self, view: &str) -> Option<Builtin> {
        let record = self.record(view)?;
        Self::chosen(record).filter(|_| self.away(record))
    }

    /// The views of extensions in a built-in container.
    pub fn guests(&self, kind: Builtin) -> Stack {
        let here = |record: &&Record| Self::chosen(record) == Some(kind) && !self.away(record);
        Stack {
            id: kind.container().unwrap_or_default().to_owned(),
            views: (self.available.iter().filter(here))
                .map(|record| record.key.id.clone())
                .collect(),
        }
    }
}

impl Workbench {
    pub(super) fn shown_builtin(&self, side: Side) -> Option<Builtin> {
        match side {
            Side::Primary => self.sidebar.builtin(),
            Side::Secondary => self.secondary_builtin()?.builtin(),
            Side::Panel => None,
        }
    }

    /// The view in a built-in container that had the keyboard last.
    pub(super) fn last_guest(&self, kind: Builtin) -> Option<&str> {
        let layout = &self.view_locations;
        let id = layout.last.as_ref()?.id.as_str();
        let here = layout.native.last == Some(kind) && layout.within(id) == Some(kind);
        (here && !layout.hidden(id)).then_some(id)
    }

    pub(super) fn note_guest_focus(&mut self, id: &str) {
        if let Some(kind) = self.view_locations.within(id) {
            self.view_locations.last = self.view_locations.selected(Some(id));
            self.view_locations.native.last = Some(kind);
        }
    }

    /// Open the built-in container of a view and go to the view in it.
    pub(super) fn show_guest(
        &mut self,
        kind: Builtin,
        id: &str,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = w.focused(cx);
        if !self.side_visible(kind.sidebar()) {
            self.show_side(kind.sidebar(), w, cx);
        }
        if self.on_screen(id) {
            self.request_view(id, preserve);
        }
        self.load_views();
        if !preserve {
            self.note_guest_focus(id);
            self.focus_extension_view(id, w, cx);
        } else if let Some(before) = before {
            w.focus(&before, cx);
        }
        self.sync_panels();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Locations {
        let view = |id: &str, container: &str| {
            let view = json!({"viewId":id, "extensionId":"a.b", "title":id, "tree":true,
                "container":container, "collapsed":true});
            serde_json::from_value(view).unwrap()
        };
        let mut layout = Locations::default();
        let files = "workbench.view.explorer";
        let views = vec![view("one", files), view("two", files), view("test", "")];
        layout.replace([views, vec![], vec![]]);
        layout
    }

    fn key(layout: &Locations, view: &str) -> Key {
        layout.record(view).unwrap().key.clone()
    }

    #[test]
    fn views_follow_a_built_in_container_until_they_are_moved() {
        let mut layout = layout();
        let explorer = |layout: &Locations| layout.guests(Builtin::Explorer).views.join(" ");
        let alone = |layout: &Locations, side| {
            let stacks = layout.stacks(side).into_iter();
            stacks.map(|stack| stack.id).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(explorer(&layout), "one two");
        assert_eq!(alone(&layout, Side::Primary), "test");
        assert_eq!(layout.place("one"), "workbench.view.explorer");
        layout.native.moved.insert(Builtin::Explorer);
        assert!(layout.secondary("one") && !layout.moved_away("one"));
        assert_eq!(explorer(&layout), "one two");
        assert_eq!(alone(&layout, Side::Secondary), "");
        // A view that left stays where it is when its container comes back.
        let one = key(&layout, "one");
        layout.assign(one.clone(), Side::Primary);
        assert_eq!(explorer(&layout), "two");
        assert_eq!(layout.came_from("one"), Some(Builtin::Explorer));
        layout.native.moved.clear();
        assert!(layout.moved_away("one") && layout.in_primary("one"));
        assert_eq!(alone(&layout, Side::Primary), "one test");
        layout.assign(one.clone(), Side::Secondary);
        assert_eq!(alone(&layout, Side::Secondary), "one");
        layout.assign(one, Side::Primary);
        assert_eq!(explorer(&layout), "one two");
        assert_eq!(layout.came_from("one"), None);
    }

    #[test]
    fn a_view_below_built_in_content_starts_closed_also_when_it_is_the_only_one() {
        let mut layout = layout();
        layout.hidden.insert("two".into(), true);
        let stack = layout.guests(Builtin::Explorer);
        assert_eq!(layout.shown(&stack), ["one"]);
        assert!(layout.open(&stack).is_empty());
        layout.collapse("one", false);
        assert_eq!(layout.open(&stack), ["one"]);
        // The files have more room.
        assert_eq!(layout.share(Builtin::Explorer.content()), 4.);
        assert_eq!(layout.share("one"), 1.);
    }

    #[test]
    fn every_container_has_one_name() {
        for kind in Builtin::ALL {
            assert_eq!(Builtin::with_content(kind.content()), Some(kind));
            if let Some(name) = kind.container() {
                assert_eq!(Builtin::named(name), Some(kind));
            }
        }
        assert_eq!(Builtin::named("workbench.view.search"), None);
    }
}
