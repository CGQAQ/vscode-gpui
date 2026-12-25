//! Hints of extensions between the letters, in the colors of their kinds. Each
//! part of one can say something, start a command or lead to a place.
use super::*;
use look::Length;

/// By which the extension host finds a part of a hint: a request, the number of
/// the hint in its answer and the number of the part.
pub(crate) type Key = (u64, usize, usize);

/// What the extension host tells about a hint next to its text.
#[derive(Clone, Debug, Deserialize)]
struct Source {
    session: u64,
    index: usize,
    /// The number and the length of each part.
    parts: Vec<(usize, usize)>,
}

/// How the settings want hints to look.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Style {
    size: f32,
    family: Option<String>,
    padding: bool,
    /// Whether they look different from the text around them.
    is_apart: bool,
}

impl Style {
    /// `size` is the one of the letters around them.
    pub fn new(get: impl Fn(&str) -> Value, size: f32) -> Self {
        let own = get("editor.inlayHints.fontSize").as_f64().unwrap_or(0.) as f32;
        let own = if (5. ..=size).contains(&own) {
            own
        } else {
            size
        };
        let family = get("editor.inlayHints.fontFamily");
        let family = family.as_str().map(str::trim);
        let family = family.filter(|name| !name.is_empty()).map(str::to_owned);
        let padding = get("editor.inlayHints.padding") == true;
        Self {
            size: own,
            is_apart: padding || family.is_some() || own < size,
            family,
            padding,
        }
    }

    /// The parts of a hint, or none if it is not from an extension.
    pub fn parts(&self, hint: &InlayHint) -> Option<Vec<Arc<Content>>> {
        let source = Source::deserialize(hint.data.as_ref()?).ok()?;
        let InlayHintLabel::String(label) = &hint.label else {
            return None;
        };
        let kind = match hint.kind {
            Some(InlayHintKind::TYPE) => "type",
            Some(InlayHintKind::PARAMETER) => "parameter",
            _ => "",
        };
        let color = |of: &str| match kind {
            "" => format!("editorInlayHint.{}", of.to_lowercase()),
            _ => format!("editorInlayHint.{kind}{of}"),
        };
        let last = source.parts.len().saturating_sub(1);
        let beside = (self.size / 3.).floor();
        let (side, round) = ((self.size / 4.).floor().max(1.), (self.size / 4.).floor());
        let when = |on: bool, value: f32| Length::Pixels(if on { value } else { 0. });
        let mut from = 0;
        let parts = source.parts.iter().enumerate().map(|(at, (part, length))| {
            let text = label.get(from..from + length)?;
            from += length;
            let (first, last) = (at == 0, at == last);
            let (left, right) = (self.padding && first, self.padding && last);
            Some(Arc::new(Content {
                text: Some(text.to_owned().into()),
                skin: look::Skin {
                    background: Some(color("Background")),
                    color: Some(color("Foreground")),
                    radius: Some([
                        when(left, round),
                        when(right, round),
                        when(right, round),
                        when(left, round),
                    ]),
                    ..Default::default()
                },
                size: Some(Length::Pixels(self.size)),
                family: self.family.clone(),
                margin: Some([
                    Length::default(),
                    when(last && hint.padding_right == Some(true), beside),
                    Length::default(),
                    when(first && hint.padding_left == Some(true), beside),
                ]),
                padding: Some([
                    when(self.padding, 1.),
                    when(right, side),
                    when(self.padding, 1.),
                    when(left, side),
                ]),
                align: self.is_apart.then(|| look::Align::Named("middle".into())),
                hint: Some((source.session, source.index, *part)),
                ..Default::default()
            }))
        });
        parts.collect()
    }
}

/// What a click on a part of a hint does.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Known {
    /// Whether it leads to a place.
    pub location: bool,
    /// The title of a command that it starts.
    pub command: Option<String>,
    /// Whether a double click inserts the hint into the file.
    pub edits: bool,
}

/// The part of a hint under the mouse.
pub(super) struct Aimed {
    editor: EntityId,
    key: Key,
    /// Whether the key is held down with which a click follows it.
    follows: bool,
    /// Its extension can take a moment to tell.
    known: Option<Known>,
}

/// Something in the menu of a hint.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct HintAction {
    pub key: Key,
    pub what: &'static str,
}

const PLACES: [(&str, &str); 5] = [
    ("definition", "Go to Definition"),
    ("declaration", "Go to Declaration"),
    ("typeDefinition", "Go to Type Definition"),
    ("implementation", "Go to Implementations"),
    ("references", "Go to References"),
];

impl Decorations {
    /// The part of a hint under the mouse.
    pub(in crate::workbench) fn hint_at(
        &self,
        editor: EntityId,
        mouse: Point<Pixels>,
    ) -> Option<Key> {
        self.of(editor)?.rooms.borrow().under(mouse)?.hint
    }

    /// The middles of the parts on the screen.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn hint_places(&self, editor: EntityId) -> Vec<Point<Pixels>> {
        let owner = self
            .of(editor)
            .filter(|owner| owner.rooms.borrow().has_contents());
        let places = |owner: &EditorLayers| {
            let rooms = owner.rooms.borrow();
            let hints = rooms.places.iter().filter(|place| place.hint.is_some());
            hints.map(|place| place.bounds.center()).collect()
        };
        owner.map_or_else(Vec::new, places)
    }

    /// Whether a hint looks like a link, and whether a click follows it.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn hint_link(&self, editor: EntityId) -> Option<bool> {
        let link = self.of(editor)?.rooms.borrow().link;
        link.map(|(_, follows)| follows)
    }

    /// The hint under the mouse if it leads somewhere, and whether a click
    /// follows it.
    pub(in crate::workbench) fn lit(&self, editor: EntityId) -> Option<(Key, bool)> {
        let aimed = self.aimed.as_ref();
        let aimed = aimed.filter(|aimed| aimed.editor == editor)?;
        let known = aimed.known.as_ref()?;
        (known.location || known.command.is_some()).then_some((aimed.key, aimed.follows))
    }

    /// Draws the hint under the mouse like a link if it leads somewhere.
    fn mark_link(&self) {
        if let Some(aimed) = &self.aimed
            && let Some(owner) = self.of(aimed.editor)
        {
            owner.rooms.borrow_mut().link = self.lit(aimed.editor);
        }
    }

    fn aim(&mut self, aimed: Option<Aimed>) {
        if let Some(old) = self.aimed.take()
            && let Some(owner) = self.of(old.editor)
        {
            owner.rooms.borrow_mut().link = None;
        }
        self.aimed = aimed;
        self.mark_link();
    }
}

impl Workbench {
    /// The part of a hint under the mouse, also in a side of a comparison.
    pub(in crate::workbench) fn hint_under(
        &self,
        editor: EntityId,
        mouse: Point<Pixels>,
    ) -> Option<Key> {
        let own = self.decorations.hint_at(editor, mouse);
        own.or_else(|| {
            let mut compared = self.tabs.iter().flat_map(Tab::comparisons);
            compared.find_map(|diff| diff.hint_under(editor, mouse))
        })
    }

    /// Whether a click follows links with these keys.
    pub(in crate::workbench) fn follows_links(&self, held: gpui::Modifiers, cx: &App) -> bool {
        match self.adds_with_secondary() {
            true => held.alt,
            false => held.secondary(cx),
        }
    }

    /// The mouse is at another place in an editor, or has left it.
    pub(in crate::workbench) fn aim_hint(
        &mut self,
        editor: EntityId,
        mouse: Option<Point<Pixels>>,
        held: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let follows = self.follows_links(held, cx);
        let key = mouse.and_then(|at| self.hint_under(editor, at));
        let decorations = &mut self.decorations;
        let old = decorations.aimed.as_mut();
        let old = old.filter(|aimed| aimed.editor == editor);
        match (old, key) {
            (None, None) => return,
            (Some(old), Some(key)) if old.key == key => {
                if old.follows == follows {
                    return;
                }
                old.follows = follows;
                decorations.mark_link();
            }
            (_, None) => decorations.aim(None),
            (_, Some(key)) => {
                decorations.aim(Some(Aimed {
                    editor,
                    key,
                    follows,
                    known: None,
                }));
                self.send(json!({"type":"aimInlayHint", "key":key}));
            }
        }
        cx.notify();
    }

    pub(in crate::workbench) fn hint_known(
        &mut self,
        key: Key,
        known: Known,
        cx: &mut Context<Self>,
    ) {
        let aimed = self.decorations.aimed.as_mut();
        if let Some(aimed) = aimed.filter(|aimed| aimed.key == key) {
            aimed.known = Some(known);
            self.decorations.mark_link();
            cx.notify();
        }
    }

    /// Follows a hint or inserts it. Says whether the click was for it.
    pub(in crate::workbench) fn press_hint(
        &mut self,
        editor: EntityId,
        event: &gpui::MouseDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(key) = self.hint_under(editor, event.position) else {
            return false;
        };
        let follows = self.follows_links(event.modifiers, cx);
        if !follows && event.click_count != 2 {
            return false;
        }
        let aimed = self.decorations.aimed.as_ref();
        let known = aimed.filter(|aimed| aimed.key == key);
        let does = known
            .and_then(|aimed| aimed.known.as_ref())
            .is_none_or(|known| match follows {
                true => known.location || known.command.is_some(),
                false => known.edits,
            });
        if does {
            self.hide_hover(cx);
            let what = if follows { "link" } else { "insert" };
            self.send(json!({"type":"pressInlayHint", "key":key, "what":what}));
        }
        does
    }

    pub(in crate::workbench) fn hint_action(
        &mut self,
        action: &HintAction,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.send(json!({"type":"pressInlayHint", "key":action.key, "what":action.what}));
    }

    /// The menu of the text, or that of a hint in it.
    pub(in crate::workbench) fn text_menu(
        &self,
        editor: EntityId,
        w: &Window,
        cx: &App,
    ) -> NativeMenu {
        self.hint_menu(editor)
            .unwrap_or_else(|| self.text_items(w, cx))
    }

    /// The menu of the hint under the mouse if it leads to a place.
    pub(in crate::workbench) fn hint_menu(&self, editor: EntityId) -> Option<NativeMenu> {
        let aimed = self.decorations.aimed.as_ref();
        let aimed = aimed.filter(|aimed| aimed.editor == editor)?;
        // Like in VS Code, one with only a command has none of its own.
        let known = aimed.known.as_ref().filter(|known| known.location)?;
        let key = aimed.key;
        let action = |what| Box::new(HintAction { key, what });
        let menu = NativeMenu::new();
        let menu = PLACES
            .iter()
            .fold(menu, |menu, (what, title)| menu.menu(*title, action(what)));
        Some(match &known.command {
            Some(title) => menu.separator().name(title.clone(), action("command")),
            None => menu,
        })
    }

    /// The key that shows or hides hints for as long as it is held down.
    pub(in crate::workbench) fn hint_keys(
        &mut self,
        held: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let now = held.control && held.alt && !held.shift && !held.platform;
        if now == self.layers.shows_other_hints {
            return;
        }
        self.layers.shows_other_hints = now;
        let key = "editor.inlayHints.enabled";
        let docs = self.tabs.iter().flat_map(Tab::texts);
        let docs = docs.map(|doc| (doc.path.as_deref(), doc.language(), &doc.editor));
        let views = self.linked_views();
        let views = views.map(|view| (view.path.as_deref(), &*view.language, &view.editor));
        for (path, language, editor) in docs.chain(views) {
            let value = self.settings.at(path, key, language);
            if value == "onUnlessPressed" || value == "offUnlessPressed" {
                editor.update(cx, |state, cx| state.refresh(cx));
            }
        }
    }
}

/// Clicks on hints. Place this over the editor and what is drawn there.
pub(in crate::workbench) fn clicks(
    editor: EntityId,
    owner: WeakEntity<Workbench>,
) -> impl IntoElement + use<> {
    let hitbox =
        |bounds, w: &mut Window, _: &mut App| w.insert_hitbox(bounds, gpui::HitboxBehavior::Normal);
    let listen = move |_, area: gpui::Hitbox, w: &mut Window, _: &mut App| {
        w.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, w, cx| {
            if phase.bubble()
                && event.button == gpui::MouseButton::Left
                && !w.default_prevented()
                && area.is_hovered(w)
                && owner
                    .update(cx, |app, cx| app.press_hint(editor, event, cx))
                    .unwrap_or(false)
            {
                w.prevent_default();
                cx.stop_propagation();
            }
        });
    };
    gpui::canvas(hitbox, listen)
        .absolute()
        .inset_0()
        .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hint(more: Value) -> InlayHint {
        let mut hint = json!({
            "position": {"line": 0, "character": 3}, "label": ": Näme", "kind": 1,
            "paddingLeft": true,
            "data": {"session": 4, "index": 2, "parts": [[0, 2], [2, 5]]}
        });
        let more = more.as_object().unwrap().clone();
        hint.as_object_mut().unwrap().extend(more);
        serde_json::from_value(hint).unwrap()
    }

    #[test]
    fn parts_of_a_hint_know_where_they_come_from() {
        let style = Style {
            size: 12.,
            padding: true,
            ..Default::default()
        };
        let parts = style.parts(&hint(json!({}))).unwrap();
        let texts: Vec<_> = parts
            .iter()
            .map(|part| part.text.as_deref().unwrap())
            .collect();
        assert_eq!(texts, [": ", "Näme"]);
        assert_eq!(parts[0].hint, Some((4, 2, 0)));
        assert_eq!(parts[1].hint, Some((4, 2, 2)));
        let color = parts[0].skin.color.as_deref();
        assert_eq!(color, Some("editorInlayHint.typeForeground"));
        // Only the outer edges have room and are round.
        let sides =
            |part: &Arc<Content>| part.padding.unwrap().map(|side| side == Length::Pixels(3.));
        assert_eq!(sides(&parts[0]), [false, false, false, true]);
        assert_eq!(sides(&parts[1]), [false, true, false, false]);
        assert_eq!(parts[0].margin.unwrap()[3], Length::Pixels(4.));
        assert_eq!(parts[1].margin.unwrap()[1], Length::Pixels(0.));
        let plain = style.parts(&hint(json!({"kind": null}))).unwrap();
        let color = plain[0].skin.background.as_deref();
        assert_eq!(color, Some("editorInlayHint.background"));
        assert!(style.parts(&hint(json!({"data": null}))).is_none());
        let wrong = json!({"session": 1, "index": 0, "parts": [[0, 4]]});
        assert!(style.parts(&hint(json!({"data": wrong}))).is_none());
    }

    #[test]
    fn hints_are_never_larger_than_the_text() {
        let size = |own: Value| {
            let get = |key: &str| match key {
                "editor.inlayHints.fontSize" => own.clone(),
                _ => Value::Null,
            };
            let style = Style::new(get, 14.);
            (style.size, style.is_apart)
        };
        for same in [json!(0), json!(4), json!(14), json!(20), Value::Null] {
            assert_eq!(size(same), (14., false));
        }
        assert_eq!(size(json!(11)), (11., true));
    }
}
