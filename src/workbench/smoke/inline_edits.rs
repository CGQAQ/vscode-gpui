//! Changes that an extension suggests elsewhere than at the cursor: what they
//! look like, how Tab goes there and accepts them one after the other, and the
//! colors of suggested text.
use super::*;
use gpui::AsyncApp;
use host::InlineLook as Look;
use inline::edits::Step;

const START: &str = "let one = 1;\nlet two = one;\nuse(two);\n\n";
const OTHER: &str = "// The other file.\nfunction again(one) {\n  return one;\n}\n";
const END: &str = "function last() {\n  old(1);\n  old(2);\n}\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("inline-edits");
    fs::create_dir_all(&base).unwrap();
    let text = format!("{START}{}{END}", "// More.\n".repeat(80));
    fs::write(base.join("main.js"), text).unwrap();
    fs::write(base.join("other.js"), OTHER).unwrap();
    let extension = root.with_file_name("inline-edits-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"edits","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "enabledApiProposals":["inlineCompletionsAdditions"],
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    // Each change makes the text for the next one.
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { languages, DocumentSymbol, InlineCompletionItem, Position, Range, SymbolKind, Uri } = require('vscode');
exports.activate = context => context.subscriptions.push(
  languages.registerDocumentSymbolProvider('javascript', {
    provideDocumentSymbols(doc) {
      const from = doc.getText().split('\n').indexOf('function last() {');
      const whole = new Range(from, 0, doc.lineCount - 1, 0);
      return [new DocumentSymbol('last', '', SymbolKind.Function, whole, new Range(from, 9, from, 13))];
    },
  }),
  languages.registerInlineCompletionItemProvider('javascript', {
    provideInlineCompletionItems(doc, position) {
      const text = doc.getText();
      const change = (range, text) => {
        const item = new InlineCompletionItem(text, range);
        item.isInlineEdit = true;
        return [item];
      };
      if (doc.lineAt(position).text === 'go') {
        const [item] = change(new Range(2, 2, 2, 13), 'return one + 1;');
        item.uri = Uri.joinPath(doc.uri, '..', 'other.js');
        return [item];
      }
      const line = text => doc.getText().split('\n').indexOf(text);
      if (doc.lineAt(position).text === 'hel') {
        return [new InlineCompletionItem("lo('you', 1); // Hi\nreturn 2;", new Range(position, position))];
      }
      if (/one = 10;\nlet two/.test(text)) return change(new Range(1, 4, 1, 7), 'second');
      if (/let second = one;\nuse\(two\)/.test(text)) return change(new Range(2, 0, 2, 9), 'use(second);');
      if (/use\(second\);\n\n/.test(text)) return change(new Range(2, 12, 2, 12), '\nlog(one, "one");\nlog(second);');
      const old = line('  old(1);');
      if (old > 0 && text.includes('log(second);')) {
        return change(new Range(old, 0, old + 1, 9), '  const all = [1, 2];\n  all.forEach(old);');
      }
      if (line('  all.forEach(old);') > 0 && position.line > 9) {
        const item = change(new Range(position, position), '')[0];
        item.jumpToPosition = new Position(1, 4);
        return [item];
      }
      if (text.startsWith('let one = 105;')) return change(new Range(0, 13, 0, 14), ', zero = 0;');
      return [];
    },
  }));
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.js").into()],
        extensions: vec![extension],
    }
}

fn doc(app: &Workbench) -> &Document {
    app.tabs[app.active].doc().unwrap()
}

fn seen(app: &Workbench, cx: &App) -> Option<(Look, Option<Step>, bool)> {
    let (change, step, is_collapsed) = app.change_in(&doc(app).editor, cx)?;
    Some((change.what.look, step, is_collapsed))
}

fn rows(app: &Workbench, cx: &App) -> Option<(usize, usize)> {
    app.next_edit_rows(&doc(app).editor, cx)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let pause = async |cx: &mut AsyncApp, time| {
        cx.background_executor()
            .timer(Duration::from_millis(time))
            .await;
    };
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    let place = |cx: &mut AsyncApp, line: usize, character: usize| {
        view.update(cx, |app, cx| {
            let at = Pos { line, character };
            app.set_selection(app.active, at, at, cx);
        });
        draw(cx, "");
    };
    let caret = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = doc(app).editor.read(cx);
            let at = Pos::at(state.text(), state.cursor());
            (at.line, at.character)
        })
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.edits"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    // The provider is known.
    pause(cx, 500).await;

    // The host doesn't hear of it, so that it asks for no new suggestions.
    let sound = "accessibility.signals.nextEditSuggestion";
    view.update(cx, |app, _| {
        app.settings.user[sound] = json!({"sound":"on"});
        app.signals.heard();
    });
    // A key within a line asks too. The new word is below the old one.
    place(cx, 0, 11);
    key(cx, "0");
    wait_for!(
        |app: &Workbench, cx: &App| seen(app, cx) == Some((Look::Words, Some(Step::Accept), false))
    );
    draw(cx, "edits-word");
    let heard = view.update(cx, |app, _| app.signals.heard());
    assert_eq!(heard, ["nextEditSuggestion"]);
    let area =
        |app: &Workbench, cx: &App| app.change_in(&doc(app).editor, cx).unwrap().0.area.get();
    assert!(view.read_with(cx, |app, cx| area(app, cx).is_some()));

    // The change stays when the cursor goes elsewhere, and then Tab comes back.
    place(cx, 6, 0);
    let far = Some((Look::Words, Some(Step::Jump), false));
    assert_eq!(view.read_with(cx, seen), far);
    key(cx, "tab");
    draw(cx, "");
    assert_eq!(caret(cx), (1, 4));
    assert_eq!(
        view.read_with(cx, seen),
        Some((Look::Words, Some(Step::Accept), false))
    );
    key(cx, "tab");
    wait_for!(|app: &Workbench, _: &App| doc(app)
        .text
        .starts_with("let one = 10;\nlet second = one;\nuse(two);"));
    assert_eq!(caret(cx), (1, 10));

    // The next ones come by themselves, and need no jump while they are visible.
    wait_for!(
        |app: &Workbench, cx: &App| seen(app, cx) == Some((Look::Words, Some(Step::Accept), false))
    );
    key(cx, "tab");
    wait_for!(|app: &Workbench, cx: &App| rows(app, cx) == Some((2, 2)));
    draw(cx, "edits-below");
    assert_eq!(
        view.read_with(cx, seen),
        Some((Look::Below, Some(Step::Accept), false))
    );
    key(cx, "escape");
    draw(cx, "");
    assert_eq!(view.read_with(cx, seen), None);
    run(cx, "inline.trigger");
    wait_for!(|app: &Workbench, cx: &App| seen(app, cx).is_some_and(|seen| seen.0 == Look::Below));

    // A click right after it came doesn't count.
    draw(cx, "");
    let at = view.read_with(cx, |app, cx| area(app, cx).unwrap().center());
    let at = (f32::from(at.x), f32::from(at.y));
    pause(cx, 400).await;
    click(cx, at.0, at.1);
    wait_for!(|app: &Workbench, _: &App| doc(app)
        .text
        .contains("log(one, \"one\");\nlog(second);\n"));

    // The last change is outside of the screen.
    wait_for!(
        |app: &Workbench, cx: &App| seen(app, cx) == Some((Look::Wide, Some(Step::Jump), false))
    );
    draw(cx, "edits-far");
    // A box near the cursor shows it, with the symbol around it.
    let far = |app: &Workbench, cx: &App| {
        let change = app.change_in(&doc(app).editor, cx);
        change.and_then(|(change, ..)| change.far.get())
    };
    wait_for!(|app: &Workbench, cx: &App| far(app, cx).is_some());
    let mut tall = vec![];
    for (is_on, around) in [(true, 0), (true, 2), (false, 2), (true, 0)] {
        view.update(cx, |app, cx| {
            for (name, value) in [
                (inline::edits::FAR, json!(is_on)),
                (inline::edits::AROUND, json!(around)),
            ] {
                app.write_preference(false, name, value, cx).unwrap();
            }
        });
        pause(cx, 1_000).await;
        wait_for!(|app: &Workbench, cx: &App| {
            seen(app, cx).is_some_and(|seen| seen.0 == Look::Wide)
        });
        draw(
            cx,
            if around == 2 && is_on {
                "edits-far-lines"
            } else {
                ""
            },
        );
        tall.push(view.read_with(cx, far).map(|area| area.size.height));
    }
    // Lines around the change make the box taller.
    assert!(tall[0].is_some() && tall[1] > tall[0]);
    assert_eq!(tall[2..], [None, tall[0]]);
    let at = view.read_with(cx, |app, cx| far(app, cx).unwrap().center());
    click(cx, at.x.into(), at.y.into());
    draw(cx, "");
    draw(cx, "edits-beside");
    assert!(view.read_with(cx, far).is_none());
    let old = view
        .read_with(cx, |app, _| {
            doc(app).text.lines().position(|line| line == "  old(1);")
        })
        .unwrap();
    assert_eq!(caret(cx).0, old);
    assert_eq!(view.read_with(cx, rows), None);
    // Without room beside it, or if the setting says so, it is below.
    view.update(cx, |app, cx| {
        for (name, value) in [
            (sound, json!({"sound":"on"})),
            (inline::edits::BESIDE, json!("never")),
        ] {
            app.write_preference(false, name, value, cx).unwrap();
        }
        app.signals.heard();
    });
    wait_for!(|app: &Workbench, cx: &App| rows(app, cx) == Some((old + 1, 2)));
    draw(cx, "edits-lines");
    view.update(cx, |app, cx| {
        app.write_preference(false, inline::edits::SHIFTING, json!("never"), cx)
            .unwrap();
    });
    wait_for!(|app: &Workbench, cx: &App| seen(app, cx).is_some() && rows(app, cx).is_none());
    pause(cx, 1_000).await;
    wait_for!(|app: &Workbench, cx: &App| seen(app, cx).is_some());
    // The same change came again after each setting, which is nothing new.
    let heard = view.update(cx, |app, _| app.signals.heard());
    assert_eq!(heard, [""; 0]);
    draw(cx, "edits-over");
    view.update(cx, |app, cx| {
        for key in [inline::edits::BESIDE, inline::edits::SHIFTING] {
            app.write_preference(false, key, Value::Null, cx).unwrap();
        }
    });
    pause(cx, 1_000).await;
    wait_for!(|app: &Workbench, cx: &App| seen(app, cx).is_some_and(|seen| seen.0 == Look::Wide));
    key(cx, "tab");
    wait_for!(|app: &Workbench, _: &App| doc(app).text.contains("  all.forEach(old);"));

    // Only a place to go to.
    wait_for!(
        |app: &Workbench, cx: &App| seen(app, cx) == Some((Look::Jump, Some(Step::Jump), false))
    );
    draw(cx, "edits-place");
    key(cx, "tab");
    draw(cx, "");
    assert_eq!(caret(cx), (1, 4));

    // Collapsed, a change only has a sign until Tab goes there.
    run(cx, inline::edits::TOGGLE);
    pause(cx, 1_000).await;
    place(cx, 0, 12);
    key(cx, "5");
    let collapsed = Some((Look::Inline, Some(Step::Jump), true));
    wait_for!(|app: &Workbench, cx: &App| seen(app, cx) == collapsed);
    draw(cx, "edits-collapsed");
    key(cx, "tab");
    draw(cx, "");
    assert_eq!(
        view.read_with(cx, seen),
        Some((Look::Inline, Some(Step::Accept), false))
    );
    pause(cx, 200).await;
    draw(cx, "edits-inline");
    // Typing something else ends it.
    key(cx, "x");
    draw(cx, "");
    assert_eq!(view.read_with(cx, seen), None);
    run(cx, inline::edits::TOGGLE);
    pause(cx, 1_000).await;

    // Text at the cursor has the colors of its language.
    place(cx, 5, 0);
    for letter in ["h", "e", "l"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, cx: &App| {
        let lines = app.inline.tinted_lines(&doc(app).editor);
        let _ = cx;
        lines.is_some_and(|lines| lines == ["hello('you', 1); // Hi", "return 2;"])
    });
    pause(cx, 300).await;
    draw(cx, "edits-grey");

    // A change in another file. Tab opens that and brings the change along.
    key(cx, "escape");
    place(cx, 5, 3);
    for letter in ["enter", "g", "o"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, cx: &App| {
        let change = app.change_in(&doc(app).editor, cx);
        change.is_some_and(|(change, ..)| change.what.file.is_some())
    });
    pause(cx, 300).await;
    draw(cx, "edits-file");
    assert_eq!(
        view.read_with(cx, seen),
        Some((Look::Jump, Some(Step::Jump), false))
    );
    assert!(view.read_with(cx, far).is_some());
    key(cx, "tab");
    let arrived = Some((Look::Inline, Some(Step::Accept), false));
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_path()
            .is_some_and(|path| path.ends_with("other.js"))
            && seen(app, cx) == arrived
    });
    pause(cx, 300).await;
    draw(cx, "edits-arrived");
    key(cx, "tab");
    wait_for!(|app: &Workbench, _: &App| doc(app).text.contains("  return one + 1;\n"));
    assert_eq!(view.read_with(cx, seen), None);
    println!(
        "Verified changes elsewhere than at the cursor: words, lines, places, Tab, clicks, one after the other, in another file, their settings and colors."
    );
}
