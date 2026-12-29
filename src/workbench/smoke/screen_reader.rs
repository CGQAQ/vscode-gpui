//! What a screen reader finds in the window, and what else helps to see where
//! the keyboard is. The tree is asked for as a screen reader does it.
use super::*;
use gpui::AsyncApp;

#[path = "reader_changes.rs"]
mod changes;
#[path = "reader_pages.rs"]
mod pages;
#[path = "reader_views.rs"]
mod views;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("reader");
    fs::create_dir_all(base.join("app")).unwrap();
    fs::write(base.join("app/inner.steps"), "inner\n").unwrap();
    fs::write(base.join("main.steps"), "start\nbad\nodd\n").unwrap();
    fs::write(base.join("other.steps"), "other start\n").unwrap();
    // An empty file would be compared as a notebook without cells.
    fs::write(base.join("zoo.cells"), "birds").unwrap();
    fs::write(base.join("zoo.new.cells"), "birds").unwrap();
    views::files(root, &base);
    let extension = root.with_file_name("reader-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"reader","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "languages":[{"id":"steps","extensions":[".steps"]}],
            "notebooks":[{"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}],
            "viewsContainers":{"activitybar":[{"id":"zoo","title":"Zoo","icon":"$(eye)"}]},
            "views":{"zoo":[{"id":"zoo.birds","name":"Birds"}]}
        }}"#,
    )
    .unwrap();
    let script = r"
const { languages, window, workspace, CompletionItem, CompletionItemKind, Diagnostic, DiagnosticSeverity,
  DocumentSymbol, FileDecoration, NotebookCellData, NotebookCellKind, NotebookCellOutput, NotebookCellOutputItem: Item,
  NotebookData, Range, StatusBarAlignment, SymbolKind } = require('vscode');
exports.activate = context => {
  exports.more(context);
  const problems = languages.createDiagnosticCollection('reader');
  const check = doc => {
    if (doc.languageId !== 'steps') return;
    const found = [];
    for (const [text, level] of [['bad', 'Error'], ['odd', 'Warning']]) {
      const at = doc.getText().indexOf(text);
      if (at >= 0) found.push(new Diagnostic(new Range(doc.positionAt(at), doc.positionAt(at + 3)),
        'A ' + text + ' step', DiagnosticSeverity[level]));
    }
    problems.set(doc.uri, found);
  };
  workspace.textDocuments.forEach(check);
  const count = window.createStatusBarItem('count', StatusBarAlignment.Left, 5);
  count.name = 'Animals';
  count.text = '$(eye) 3';
  count.accessibilityInformation = { label: '3 animals' };
  count.show();
  const birds = {
    Owls: { label: 'Owls', collapsibleState: 2 },
    Barn: { label: 'Barn', description: 'white', accessibilityInformation: { label: 'A white barn owl' } },
    Snowy: { label: 'Snowy', description: 'whiter', checkboxState: 1 },
  };
  const code = new NotebookCellData(NotebookCellKind.Code, 'count', 'steps');
  code.outputs = [Item.text('3 birds'), Item.error(new Error('no more birds')), Item.text('<b>Birds</b>', 'text/html')]
    .map(item => new NotebookCellOutput([item]));
  context.subscriptions.push(problems, count, workspace.onDidOpenTextDocument(check),
    workspace.registerNotebookSerializer('cells', {
      deserializeNotebook: () => new NotebookData([
        new NotebookCellData(NotebookCellKind.Markup, '# Birds', 'markdown'),
        code]),
      serializeNotebook: () => Buffer.from(''),
    }),
    window.registerTreeDataProvider('zoo.birds', {
      getChildren: item => item ? ['Barn', 'Snowy'] : ['Owls'],
      getTreeItem: item => birds[item],
    }),
    window.registerFileDecorationProvider({
      provideFileDecoration: uri => uri.path.endsWith('main.steps') ? new FileDecoration('W', 'Watched') : undefined,
    }),
    languages.registerDocumentSymbolProvider('steps', { provideDocumentSymbols(doc) {
      const { range, text } = doc.lineAt(0);
      const symbol = new DocumentSymbol(text, 'a step', SymbolKind.Function, range, range);
      symbol.children.push(new DocumentSymbol('part', '', SymbolKind.Constant, range, range));
      return [symbol];
    } }),
    languages.registerCompletionItemProvider('steps', { provideCompletionItems: () => {
      const first = new CompletionItem('walk', CompletionItemKind.Function);
      first.detail = 'step by step';
      return [first, new CompletionItem('wander', CompletionItemKind.Keyword)];
    } }));
};
";
    fs::write(
        extension.join("extension.cjs"),
        format!("{script}{}", views::MORE),
    )
    .unwrap();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test");
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.steps").into()],
        extensions: vec![
            extension,
            fixtures.join("comments-view-fixture"),
            fixtures.join("coverage-view-fixture"),
        ],
    }
}

/// Ask for the tree as a screen reader does, and wait until it is there.
pub(super) async fn ask_for_tree(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
) -> bool {
    #[cfg(windows)]
    view.downgrade()
        .update_in(cx, |_, w, _| signals_probe::ask_for_tree(w))
        .unwrap();
    for _ in 0..100 * usize::from(cfg!(windows)) {
        let timer = cx.background_executor().timer(Duration::from_millis(40));
        timer.await;
        draw(cx, "");
        let view = view.downgrade();
        if view.update_in(cx, |_, w, _| w.is_a11y_active()).unwrap() {
            return true;
        }
    }
    false
}

/// Everything that can be clicked needs a name. While a program reads the
/// window, each workflow comes here with each frame.
pub(super) fn check_names(w: &Window) {
    if !w.is_a11y_active() {
        return;
    }
    let tree = Tree(serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap());
    for node in tree.0["nodes"].as_object().unwrap().values() {
        let aria = &node["aria"];
        let actions = aria["on_action"].as_array();
        let clicks = actions.is_some_and(|all| all.iter().any(|action| action == "Click"));
        let named = ["label", "value"].iter().any(|key| {
            let text = aria[*key].as_str();
            text.is_some_and(|text| !text.trim().is_empty())
        });
        assert!(
            !clicks || named,
            "{} {} at {} has no name",
            aria["role"],
            node["element_id"],
            node["source_location"]
        );
    }
}

/// Lets a program read the window, and returns what it finds. From now on the
/// window also says things by itself.
pub(super) async fn read(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
) -> Tree {
    view.update(cx, |app, cx| {
        app.settings.user["editor.accessibilitySupport"] = json!("on");
        app.apply_settings(cx);
    });
    assert!(ask_for_tree(view, cx, draw).await || !cfg!(windows));
    told(view, cx, draw)
}

fn told(view: &Entity<Workbench>, cx: &mut AsyncApp, draw: &impl Fn(&mut AsyncApp, &str)) -> Tree {
    draw(cx, "");
    draw(cx, "");
    let tree = view
        .downgrade()
        .update_in(cx, |_, w, _| w.debug_a11y_tree_json().unwrap());
    Tree(serde_json::from_str(&tree.unwrap()).unwrap())
}

fn name_of(node: Option<&Value>) -> &str {
    let name = node.and_then(|node| node["label"].as_str());
    name.unwrap_or("nothing")
}

/// What the window told last.
pub(super) struct Tree(Value);

impl Tree {
    fn all(&self) -> impl Iterator<Item = &Value> {
        let nodes = self.0["nodes"].as_object().unwrap();
        nodes.values().map(|node| &node["aria"])
    }

    pub(super) fn at(&self, key: &str) -> Option<&Value> {
        let id = self.0[key].as_str()?;
        Some(&self.0["nodes"][id]["aria"])
    }

    pub(super) fn find(&self, role: &str, name: &str) -> &Value {
        let mut all = self.all();
        let found = all.find(|node| node["role"] == role && node["label"] == name);
        found.unwrap_or_else(|| {
            let names: Vec<_> = (self.all().filter(|node| node["role"] == role))
                .map(|node| node["label"].to_string())
                .collect();
            panic!("no {role} {name:?} in {names:?}")
        })
    }

    /// The row that is read. The Explorer has the keyboard outside of its rows
    /// and shows the row as a part of what has it.
    fn cursor(&self) -> Option<&Value> {
        let part = || {
            let focus = &self.0["nodes"][self.0["gpui_focus"].as_str()?];
            let mut parts = focus["children"].as_array()?.iter();
            parts.find_map(|id| {
                let part = &self.0["nodes"][id.as_str()?];
                (part["synthetic"] == true).then_some(&part["aria"])
            })
        };
        self.at("active_descendant_focus").or_else(part)
    }

    pub(super) fn count(&self, role: &str, name: &str) -> usize {
        let all = self.all();
        all.filter(|node| node["role"] == role && node["label"] == name)
            .count()
    }

    /// What empty fields say.
    pub(super) fn hints(&self) -> impl Iterator<Item = &str> {
        self.all().filter_map(|node| node["placeholder"].as_str())
    }

    /// The list with the keyboard, and the row in it that is read.
    pub(super) fn row(&self) -> (&str, &str) {
        (name_of(self.at("gpui_focus")), name_of(self.cursor()))
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("reader");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let show = |cx: &mut AsyncApp, side: Sidebar| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_side(side, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        draw(cx, "");
    };
    let rest = async |cx: &mut AsyncApp, time: u64| {
        let timer = cx.background_executor().timer(Duration::from_millis(time));
        timer.await;
        draw(cx, "");
    };
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&path, None, w, cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let title = |cx: &mut AsyncApp| {
        let title = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
            app.window_title(app.active, w, cx)
        };
        view.downgrade().update_in(cx, title).unwrap()
    };

    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.reader") && app.active_path().is_some() && app.problems.len() == 2
    });
    draw(cx, "");
    // Hints about help are checked elsewhere.
    for name in ["editor", "find", "terminal", "keybindingsEditor", "debug"] {
        set(cx, &format!("accessibility.verbosity.{name}"), json!(false));
    }

    // Without a screen reader nothing is said, and the title is the usual one.
    assert!(!title(cx).contains("Watched"));
    press(cx, &["ctrl-alt-shift-g"]);
    assert_eq!(said(cx), [""; 0]);
    set(cx, "editor.accessibilitySupport", json!("on"));
    wait_for!(|app: &Workbench, _: &App| !app.file_decorations.entries.is_empty());
    assert!(title(cx).ends_with("Watched"), "{}", title(cx));
    set(cx, "accessibility.windowTitleOptimized", json!(false));
    assert!(!title(cx).contains("Watched"));
    set(cx, "accessibility.windowTitleOptimized", json!(true));

    // The place of the cursor.
    open(cx, "main.steps");
    press(cx, &["down", "right"]);
    said(cx);
    command(cx, "editor.action.announceCursorPosition");
    assert_eq!(said(cx), ["Line 2, Column 2"]);

    // The rows of lists that leave the keyboard in a text.
    command(cx, "commands");
    rest(cx, 60).await;
    for letter in ["a", "n", "n", "o", "u", "n", "c", "e"] {
        press(cx, &[letter]);
    }
    rest(cx, 200).await;
    let texts = said(cx);
    let last = texts.last().unwrap();
    assert!(last.contains("Announce Cursor Position"), "{texts:?}");
    assert!(last.contains(", 1 of "), "{texts:?}");
    press(cx, &["escape"]);
    press(cx, &["end", "enter", "w"]);
    wait_for!(|app: &Workbench, _: &App| app.completion.menu().is_some());
    rest(cx, 60).await;
    let texts = said(cx);
    assert_eq!(
        texts.last().unwrap(),
        "walk, function, step by step, 1 of 2"
    );
    press(cx, &["down"]);
    assert_eq!(said(cx).last().unwrap(), "wander, keyword, 2 of 2");
    draw(cx, "reader-suggestions");
    press(cx, &["escape", "cmd-z", "cmd-z", "cmd-z"]);
    said(cx);

    // Watched expressions while a program stops.
    let watch = |cx: &mut AsyncApp, value: &str| {
        let item = json!({"name":"steps", "value":value, "reference":0});
        for update in [
            json!({"kind":"state", "exception":null, "name":"Steps", "status":"paused", "reason":"step"}),
            json!({"kind":"stack", "context":value, "selected":1,
                "frames":[{"id":1, "name":"walk", "path":null, "line":1, "column":1}]}),
            json!({"kind":"watch", "context":value, "item":item}),
        ] {
            let update = serde_json::from_value(update).unwrap();
            view.downgrade()
                .update_in(cx, |app, w, cx| app.handle_debug(update, w, cx))
                .unwrap();
        }
        draw(cx, "");
        let texts = said(cx).into_iter();
        texts
            .filter(|text| text.starts_with("steps"))
            .collect::<Vec<_>>()
    };
    assert_eq!(watch(cx, "1"), ["steps = 1"]);
    assert_eq!(watch(cx, "1"), [""; 0]);
    assert_eq!(watch(cx, "2"), ["steps = 2"]);
    set(
        cx,
        "accessibility.debugWatchVariableAnnouncements",
        json!(false),
    );
    assert_eq!(watch(cx, "3"), [""; 0]);

    changes::exercise(view, cx, &base, &draw, &key).await;

    // The tree of the window. Two elements with the same id or two cursors in
    // one list would stop the program here.
    if ask_for_tree(view, cx, &draw).await {
        let tree = |cx: &mut AsyncApp| told(view, cx, &draw);
        let row = |cx: &mut AsyncApp, list: &str, name: &str| {
            let tree = tree(cx);
            assert_eq!(tree.row(), (list, name));
        };

        // Bars and editors.
        open(cx, "main.steps");
        press(cx, &["cmd-home"]);
        let found = tree(cx);
        found.find("TabList", "Editor Group 1");
        assert_eq!(found.find("Tab", "main.steps")["selected"], true);
        found.find("Status", "Status Bar");
        // Only something that does something is a button.
        found.find("Paragraph", "3 animals");
        found.find("Button", "Line 1, Column 1");
        found.find("Button", "Screen Reader Optimized");
        found.find("TabList", "Activity Bar");
        let text = found.at("gpui_focus").unwrap();
        assert_eq!(text["label"], "main.steps");
        for (key, value, name) in [
            ("editor.ariaLabel", json!("Text"), "Text"),
            ("[steps]", json!({"editor.ariaLabel":"Steps"}), "Steps"),
            ("[steps]", json!({}), "Text"),
            ("editor.ariaLabel", json!(""), "main.steps"),
        ] {
            set(cx, key, value);
            assert_eq!(tree(cx).at("gpui_focus").unwrap()["label"], name);
        }

        // The Explorer.
        show(cx, Sidebar::Explorer);
        command(cx, "workbench.files.action.focusFilesExplorer");
        press(cx, &["home"]);
        row(cx, "Files Explorer", "app");
        press(cx, &["right"]);
        let found = tree(cx);
        let app = found.cursor().unwrap();
        assert_eq!(app["expanded"], true);
        assert_eq!(app["position_in_set"], 0);
        assert_eq!(found.find("Tree", "Files Explorer")["size_of_set"], 13);
        press(cx, &["down"]);
        row(cx, "Files Explorer", "inner.steps");
        press(cx, &["down", "down", "down", "down"]);
        row(
            cx,
            "Files Explorer",
            "main.steps, 2 problems in this file, Watched",
        );
        draw(cx, "reader-explorer");

        // The outline, and the rows of an extension.
        command(cx, "outline.focus");
        wait_for!(|app: &Workbench, _: &App| !app.outline.rows.is_empty());
        press(cx, &["home"]);
        let found = tree(cx);
        assert_eq!(found.row().0, "Outline");
        assert!(found.row().1.starts_with("start"), "{:?}", found.row());
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_view("zoo.birds", false, w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app
            .trees
            .iter()
            .any(|(tree, _)| tree.rows.len() == 3));
        let found = tree(cx);
        found.find("Region", "Side Bar, Zoo: Birds");
        assert_eq!(found.find("TreeItem", "Owls")["expanded"], true);
        found.find("TreeItem", "A white barn owl");
        found.find("TreeItem", "Snowy, whiter, checked");
        press(cx, &["home", "down"]);
        row(cx, "Birds", "A white barn owl");

        // The other views. Nothing in there may come twice.
        for (side, name) in [
            (Sidebar::Search, "Search"),
            (Sidebar::Git, "Source Control"),
            (Sidebar::Debug, "Run and Debug"),
            (Sidebar::Extensions, "Extensions"),
            (Sidebar::Testing, "Testing"),
        ] {
            show(cx, side);
            command(cx, "workbench.action.focusSideBar");
            tree(cx).find("Region", &format!("Side Bar, {name}"));
        }
        show(cx, Sidebar::Debug);
        command(cx, "workbench.debug.action.focusCallStackView");
        let found = tree(cx);
        assert_eq!(found.row().0, "Call Stack");
        assert!(found.row().1.starts_with("walk"), "{:?}", found.row());
        command(cx, "workbench.debug.action.focusWatchView");
        assert_eq!(tree(cx).row().0, "Watch");

        // Problems, and the views of the panel.
        command(cx, "problems");
        press(cx, &["home"]);
        row(cx, "Problems", "main.steps, 2 problems");
        press(cx, &["down"]);
        row(cx, "Problems", "Error: A bad step, line 2, column 1");
        let found = tree(cx);
        found.find("Region", "Panel, Problems, 2 problems");
        assert_eq!(found.find("Tab", "Problems, 2 problems")["selected"], true);
        for bottom in [
            Bottom::Output,
            Bottom::Debug,
            Bottom::Comments,
            Bottom::Tasks,
        ] {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.show_bottom(bottom, w, cx))
                .unwrap();
            tree(cx);
        }

        // Breadcrumbs and notebooks.
        open(cx, "main.steps");
        wait_for!(|app: &Workbench, _: &App| {
            let pane = app.crumbs.pane(app.groups.focused());
            pane.is_some_and(|pane| pane.parts.len() == 3)
        });
        command(cx, "breadcrumbs.focus");
        let found = tree(cx);
        found.find("Button", "start");
        assert_eq!(found.row(), ("Breadcrumbs", "part"));
        press(cx, &["left"]);
        row(cx, "Breadcrumbs", "start");
        press(cx, &["escape"]);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_notebook(&base.join("zoo.cells"), w, cx)
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| matches!(
            app.tabs.get(app.active), Some(Tab::Notebook(book)) if book.code().count() == 2
        ));
        press(cx, &["escape"]);
        row(cx, "Notebook", "Cell 1, Markdown, # Birds");
        press(cx, &["down"]);
        row(cx, "Notebook", "Cell 2, steps, count");
        press(cx, &["enter"]);
        let found = tree(cx);
        assert_eq!(found.at("gpui_focus").unwrap()["label"], "Cell 2, steps");

        // Pages of the app.
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_settings(Some("@id:accessibility.underlineLinks"), w, cx);
            })
            .unwrap();
        rest(cx, 300).await;
        press(cx, &["down"]);
        let found = tree(cx);
        assert_eq!(found.row().0, "Settings");
        let name = "Accessibility · Underline Links, Off, Links have a line";
        assert!(found.row().1.starts_with(name), "{:?}", found.row());
        assert_eq!(found.find("Button", "Off")["selected"], true);
        command(cx, crate::workbench::menus::shortcuts::OPEN);
        rest(cx, 300).await;
        press(cx, &["down"]);
        let found = tree(cx);
        assert_eq!(found.row().0, "Keyboard Shortcuts");
        assert_ne!(found.row().1, "nothing");

        // Bars that have the keyboard.
        command(cx, "workbench.action.focusActivityBar");
        press(cx, &["home"]);
        let found = tree(cx);
        assert_eq!(found.row(), ("Activity Bar", "Explorer"));
        command(cx, "workbench.action.focusStatusBar");
        assert_eq!(tree(cx).row().0, "Status Bar");
        views::exercise(view, cx, &base, &draw, &key, &tree).await;
        pages::exercise(view, cx, &base, &draw, &key, &tree).await;
    }

    // Views without the keyboard fade.
    set(cx, "accessibility.dimUnfocused.enabled", json!(true));
    set(cx, "accessibility.dimUnfocused.opacity", json!(0.4));
    open(cx, "main.steps");
    command(cx, "workbench.action.splitEditorRight");
    draw(cx, "reader-faded-group");
    let left = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let tab = |group| &app.tabs[app.groups.selected(group).unwrap()];
            [0, 1].map(|group| app.editor_opacity(group, tab(group)))
        })
    };
    assert_eq!(left(cx), [Some(0.4), None]);
    command(cx, "workbench.files.action.focusFilesExplorer");
    assert_eq!(left(cx), [Some(0.4), Some(0.4)]);
    draw(cx, "reader-faded");
    set(cx, "accessibility.dimUnfocused.enabled", json!(false));
    assert_eq!(left(cx), [None, None]);

    // Links have a line all the time.
    command(cx, "workbench.action.closeAllEditors");
    draw(cx, "reader-links-usual");
    set(cx, "accessibility.underlineLinks", json!(true));
    draw(cx, "reader-links");

    // The item in the status bar turns the mode off.
    command(cx, "editor.action.toggleScreenReaderAccessibilityMode");
    assert!(view.read_with(cx, |app, _| !app.reader_optimized()));
    println!(
        "Verified names, places and states of tabs, bars, lists and problems for a screen reader, the row and the cursor that it says, watched values, the title, faded views and lines below links."
    );
}
