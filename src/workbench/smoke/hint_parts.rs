//! Inlay hints of extensions: their colors, hovers over their parts, links to
//! places and commands, their menu, a double click, fonts, and keys that show
//! them.
use super::*;
use decorations::hints::HintAction;
use gpui::{
    AsyncApp, InputEvent, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point,
};
use gpui_kit::component::input::RopeExt;
use hovers_probe::says;

const TEXT: &str = "let size = scale(42)
print(size)
the end
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("hints");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("a.tale"), TEXT.to_owned() + &"\n".repeat(40)).unwrap();
    let extension = root.with_file_name("hinting-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"hints","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"languages":[{"id":"tale","extensions":[".tale"]}]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r##"
const { commands, languages, window, Hover, InlayHint, InlayHintKind: Kind, InlayHintLabelPart: Part, Location,
  MarkdownString, Position, Range, TextEdit } = require('vscode');
const part = (text, more) => Object.assign(new Part(text), more);
const told = arg => ({ title: 'Tell It', command: 'hints.told', arguments: [arg] });
exports.activate = context => {
  const end = new Range(2, 4, 2, 7);
  context.subscriptions.push(
    commands.registerCommand('hints.told', name => window.showInformationMessage('told ' + name)),
    languages.registerHoverProvider('tale', {
      provideHover: (doc, position) => new Hover('hover in line ' + (position.line + 1)),
    }),
    languages.registerDefinitionProvider('tale', { provideDefinition: doc => new Location(doc.uri, end) }),
    languages.registerInlayHintsProvider('tale', {
      provideInlayHints(doc, range) {
        if (!doc.getText().startsWith('let size =')) return [];
        const type = new InlayHint(new Position(0, 8), [part(': '), part('Size')], Kind.Type);
        const name = new InlayHint(new Position(0, 17), [part('factor:', { command: told('factor') })], Kind.Parameter);
        name.paddingRight = true;
        const other = new InlayHint(new Position(1, 11), 'plain');
        other.paddingLeft = true;
        return [type, name, other];
      },
      // The rest comes when somebody wants to know.
      resolveInlayHint(hint) {
        if (hint.kind !== Kind.Type) return hint;
        hint.tooltip = new MarkdownString('from **scale**');
        const [, size] = hint.label;
        Object.assign(size, { tooltip: 'a size', location: new Location(window.activeTextEditor.document.uri, end), command: told('size') });
        hint.textEdits = [TextEdit.insert(new Position(0, 8), ': Size')];
        return hint;
      },
    }),
  );
};
"##,
    )
    .unwrap();
    let file = base.join("a.tale");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..200 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.hints"));
    let editor = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    let id = editor.entity_id();
    wait_for!(|app: &Workbench, _: &App| app.decorations.hint_places(id).len() == 4);
    draw(cx, "hint-parts");
    let place = |cx: &mut AsyncApp, part: usize| {
        view.read_with(cx, |app, _| app.decorations.hint_places(id)[part])
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let mouse = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseMoveEvent {
            position,
            modifiers,
            pressed_button: None,
        };
        send(cx, event.to_platform_input());
    };
    let click = |cx: &mut AsyncApp, position, modifiers, click_count| {
        let button = MouseButton::Left;
        mouse(cx, position, modifiers);
        let down = MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        };
        send(cx, down.to_platform_input());
        let up = MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        };
        send(cx, up.to_platform_input());
    };
    let link = |app: &Workbench| app.decorations.hint_link(id);
    let none = Modifiers::default();
    let held = cx.update(|cx| Modifiers::secondary_key(cx));

    // Each part has its own hover, in the order of VS Code.
    let (size, factor) = (place(cx, 1), place(cx, 2));
    mouse(cx, size, none);
    wait_for!(|app: &Workbench, _: &App| says(app).len() == 5);
    let said = view.read_with(cx, |app, _| says(app));
    assert_eq!(
        said[..3],
        ["from **scale**", "a&nbsp;size", "hover in line 3"]
    );
    assert!(said[3].starts_with("Go to Definition"), "{said:?}");
    assert!(said[4].starts_with("Double"), "{said:?}");
    assert_eq!(view.read_with(cx, |app, _| link(app)), Some(false));
    draw(cx, "hint-parts-hover");

    // With the key held down it is a link to a place.
    mouse(cx, size, held);
    assert_eq!(view.read_with(cx, |app, _| link(app)), Some(true));
    draw(cx, "hint-parts-link");
    click(cx, size, held, 1);
    let row = |cx: &App| editor.read(cx).cursor_position().line;
    wait_for!(|_: &Workbench, cx: &App| row(cx) == 2);

    // One with a command starts it.
    mouse(cx, factor, held);
    wait_for!(|app: &Workbench, _: &App| link(app) == Some(true));
    click(cx, factor, held, 1);
    let told = |app: &Workbench, what: &str| {
        let mut shown = app.notices.list.items().iter();
        shown.any(|notice| notice.text.shown.contains(what))
    };
    wait_for!(|app: &Workbench, _: &App| told(app, "told factor"));

    // The menu has the command, too. The system draws it, so this only takes
    // something from it.
    mouse(cx, size, none);
    wait_for!(|app: &Workbench, _: &App| link(app) == Some(false));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let (key, what) = (app.decorations.hint_at(id, size).unwrap(), "command");
            app.hint_action(&HintAction { key, what }, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| told(app, "told size"));

    // Fonts and room around them.
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    set(cx, "editor.inlayHints.fontSize", json!(9));
    set(cx, "editor.inlayHints.padding", json!(true));
    wait_for!(|app: &Workbench, _: &App| {
        let places = app.decorations.hint_places(id);
        places.len() == 4 && places[1].x != size.x
    });
    draw(cx, "hint-parts-small");

    // Only while keys are held down.
    set(cx, "editor.inlayHints.enabled", json!("offUnlessPressed"));
    wait_for!(|app: &Workbench, _: &App| app.decorations.hint_places(id).is_empty());
    let keys = |cx: &mut AsyncApp, modifiers: Modifiers| {
        let event = ModifiersChangedEvent {
            modifiers,
            capslock: Default::default(),
        };
        send(cx, event.to_platform_input());
    };
    let both = Modifiers {
        control: true,
        alt: true,
        ..none
    };
    keys(cx, both);
    wait_for!(|app: &Workbench, _: &App| app.decorations.hint_places(id).len() == 4);
    keys(cx, none);
    wait_for!(|app: &Workbench, _: &App| app.decorations.hint_places(id).is_empty());
    set(cx, "editor.inlayHints.enabled", json!("on"));
    wait_for!(|app: &Workbench, _: &App| app.decorations.hint_places(id).len() == 4);

    // A double click writes a hint into the file.
    let size = place(cx, 1);
    mouse(cx, size, none);
    wait_for!(|app: &Workbench, _: &App| link(app).is_some());
    click(cx, size, none, 1);
    click(cx, size, none, 2);
    let line = |cx: &App| editor.read(cx).text().slice_line(0).to_string();
    wait_for!(|_: &Workbench, cx: &App| line(cx) == "let size: Size = scale(42)");
    wait_for!(|app: &Workbench, _: &App| app.decorations.hint_places(id).is_empty());
    println!(
        "Verified inlay hints: colors, hovers and links of their parts, commands, their menu, fonts, keys that show them, and a double click that inserts one."
    );
}
