//! Views below the content of Explorer, Source Control and other containers
//! that Code has without extensions. They go where that container goes.
use super::*;

impl Builtin {
    /// What extensions call the container.
    pub fn container(self) -> &'static str {
        match self {
            Self::Explorer => "workbench.view.explorer",
            Self::Search => "workbench.view.search",
            Self::Git => "workbench.view.scm",
            Self::Debug => "workbench.view.debug",
            Self::Extensions => "workbench.view.extensions",
            Self::Testing => "workbench.view.extension.test",
        }
    }

    pub fn named(container: &str) -> Option<Self> {
        (Self::ALL.into_iter()).find(|kind| kind.container() == container)
    }

    /// Extensions has no room for other views.
    pub fn takes_views(self) -> bool {
        self != Self::Extensions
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
            Self::Git => Some(say("Changes")),
            Self::Testing => Some(say("Test Explorer")),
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
    /// The built-in container that shows a view.
    pub fn within(&self, view: &str) -> Option<Builtin> {
        self.record(view)?;
        Builtin::named(&self.place(view))
    }

    /// The built-in container that a moved view came from.
    pub fn came_from(&self, view: &str) -> Option<Builtin> {
        let home = self.home(self.record(view)?);
        Builtin::named(home).filter(|_| self.moved_away(view))
    }

    /// The views below the content of a built-in container.
    pub fn guests(&self, kind: Builtin) -> Stack {
        self.stack(kind.container())
    }
}

impl Workbench {
    pub(in crate::workbench) fn shown_builtin(&self, side: Side) -> Option<Builtin> {
        match side {
            Side::Primary => self.sidebar.builtin(),
            Side::Secondary => self.secondary_builtin()?.builtin(),
            Side::Panel => (self.view_locations.native.panel)
                .filter(|_| self.bottom == Bottom::Views && self.view_locations.panel.is_none()),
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
        if let Some(tab) = Bottom::of_view(id).filter(|_| !preserve) {
            return self.show_bottom(tab, w, cx);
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

    fn go(layout: &mut Locations, view: &str, side: Side) -> String {
        let to = layout.places.make(side);
        let own = layout.home(layout.record(view).unwrap()).to_owned();
        layout.places.move_view(view, &to, &own);
        to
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
        let files = Builtin::Explorer.container();
        let to = |layout: &mut Locations, side| {
            (layout.places).move_container(files, side, Side::Primary);
        };
        to(&mut layout, Side::Secondary);
        assert!(layout.side("one") == Side::Secondary && !layout.moved_away("one"));
        assert_eq!(explorer(&layout), "one two");
        assert_eq!(alone(&layout, Side::Secondary), "");
        // A view that left stays where it is when its container comes back.
        let own = go(&mut layout, "one", Side::Primary);
        assert_eq!(explorer(&layout), "two");
        assert_eq!(layout.came_from("one"), Some(Builtin::Explorer));
        to(&mut layout, Side::Primary);
        assert!(layout.moved_away("one") && layout.in_primary("one"));
        assert_eq!(alone(&layout, Side::Primary), format!("{own} test"));
        let own = go(&mut layout, "one", Side::Panel);
        assert_eq!(alone(&layout, Side::Panel), own);
        assert_eq!(alone(&layout, Side::Primary), "test");
        layout.places.move_view("one", files, files);
        assert_eq!(explorer(&layout), "one two");
        assert_eq!(layout.came_from("one"), None);
        assert!(layout.places.is_empty());
    }

    #[test]
    fn other_containers_take_views_except_extensions() {
        let mut layout = layout();
        layout.places.move_view("test", "workbench.view.search", "");
        assert_eq!(layout.within("test"), Some(Builtin::Search));
        assert_eq!(layout.guests(Builtin::Search).views, ["test"]);
        // The place of someone's list may be from another version.
        layout
            .places
            .move_view("test", "workbench.view.extensions", "");
        layout.places.move_view("one", "gone", "");
        assert_eq!(layout.within("test"), None);
        assert_eq!(layout.guests(Builtin::Explorer).views, ["one", "two"]);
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
            assert_eq!(Builtin::named(kind.container()), Some(kind));
        }
        assert_eq!(Builtin::named(""), None);
    }
}
