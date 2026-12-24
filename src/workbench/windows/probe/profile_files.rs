//! Profiles that go to a file and come back, also from a file that VS Code
//! could have written.
use super::{
    files::{choose, newest, told},
    *,
};
use crate::workbench::profiles::{
    self, Ask, Part,
    page::{Act, Origin, Page, Source},
    share::Piece,
};

fn page(app: &Workbench) -> &Page {
    let mut pages = app.tabs.iter().filter_map(|tab| match tab {
        Tab::Profiles(page) => Some(&**page),
        _ => None,
    });
    pages.next().expect("no page for profiles")
}

fn act(cx: &mut AsyncApp, item: &Item, act: Act) {
    with(cx, item, |app, w, cx| app.profile_action(act, w, cx));
    draw(cx, item, "");
}

fn name(cx: &mut AsyncApp, item: &Item, text: &'static str) {
    with(cx, item, |app, w, cx| {
        let input = page(app).name.clone();
        input.update(cx, |input, cx| input.replace_all(text, w, cx));
    });
    draw(cx, item, "");
}

fn json_of(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Parts of a profile are texts in the text of the file.
fn inner(file: &Value, part: &str) -> Value {
    serde_json::from_str(file[part].as_str().unwrap()).unwrap()
}

async fn exporting(cx: &mut AsyncApp, item: &Item, pieces: &[(Piece, bool)]) {
    settled(cx, "the parts", |cx| page(item.1.read(cx)).export.is_some()).await;
    let found = with(cx, item, |app, _, _| {
        let export = page(app).export.as_ref().unwrap();
        let rows = export.rows.iter().map(|row| (row.piece, row.on));
        rows.collect::<Vec<_>>()
    });
    assert_eq!(found, pieces);
}

async fn drafted(cx: &mut AsyncApp, item: &Item, path: &Path) {
    command(cx, item, profiles::IMPORT);
    choose(cx, item, path).await;
    settled(cx, "the parts of the file", |cx| {
        let draft = page(item.1.read(cx)).draft.as_ref();
        draft.is_some_and(|draft| draft.from.is_file())
    })
    .await;
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    // Nothing here may ask a registry.
    crate::registry::mock_requests(|url| panic!("A request for {url}"));
    let base = workspace::canonicalize(tmp).unwrap();
    let folder = base.join("project");
    fs::create_dir_all(&folder).unwrap();
    let data = settings::profile().unwrap();
    configure(
        cx,
        json!({"files.simpleDialog.enable":true, "editor.fontSize":15, "git.path":"mine"}),
    );
    fs::write(
        data.join("keybindings.json"),
        "// Mine\n[{\"key\":\"ctrl+alt+f9\", \"command\":\"workbench.action.files.save\"}]\n",
    )
    .unwrap();
    fs::write(
        data.join("tasks.json"),
        r#"{"version":"2.0.0", "tasks":[{"label":"build", "command":"echo"}]}"#,
    )
    .unwrap();
    fs::create_dir_all(data.join("snippets")).unwrap();
    let snippet = "{ \"Main\": {\"prefix\":\"main\", \"body\":\"fn main() {}\"} }";
    fs::write(data.join("snippets/rust.json"), snippet).unwrap();
    let project = workspace::Project::open(vec![folder.clone()]).unwrap();
    let launch = Launch {
        project,
        ..Launch::empty(false)
    };
    cx.update(|cx| start(launch, Ask::Usual, true, None, cx));
    let item = count(cx, 1, "the window").await.remove(0);
    settled(cx, "the session", |cx| item.1.read(cx).session.is_some()).await;

    // The default profile needs a name. The user leaves something out.
    command(cx, &item, "workbench.action.alignPanelLeft");
    command(cx, &item, profiles::EXPORT);
    let part = Piece::Part;
    let all = [
        (part(Part::Settings), true),
        (part(Part::Keys), true),
        (part(Part::Snippets), true),
        (part(Part::Tasks), true),
        (Piece::Look, true),
    ];
    exporting(cx, &item, &all).await;
    let problem = |cx: &mut AsyncApp| {
        let look = |app: &Workbench, cx: &App| app.export_problem(page(app), cx);
        item.1.read_with(cx, look)
    };
    assert_eq!(problem(cx), Some("Profile name must be provided."));
    name(cx, &item, "Work/Rust");
    act(cx, &item, Act::Pick(part(Part::Tasks)));
    assert_eq!(problem(cx), None);
    draw(cx, &item, "profile-files-export");
    act(cx, &item, Act::Save);
    let file = base.join("Work.code-profile");
    let offered = item.1.read_with(cx, |app, cx| app.query.read(cx).value());
    assert!(offered.ends_with("Work-Rust.code-profile"), "{offered}");
    choose(cx, &item, &file).await;
    told(cx, &item, "Profile 'Work/Rust' was exported successfully.").await;
    let saved = json_of(&file);
    assert_eq!(saved["name"], "Work/Rust");
    assert!(saved["tasks"].is_null() && saved["extensions"].is_null());
    let text = inner(&saved, "settings")["settings"].clone();
    let own: Value = serde_json::from_str(text.as_str().unwrap()).unwrap();
    assert_eq!(own["editor.fontSize"], 15);
    // This one is about the computer.
    assert!(own["git.path"].is_null());
    let keys = inner(&saved, "keybindings")["keybindings"].clone();
    assert!(keys.as_str().unwrap().starts_with("// Mine\n"));
    let snippets = inner(&saved, "snippets");
    assert_eq!(snippets["snippets"], json!({"rust.json":snippet}));
    let look = inner(&saved, "globalState");
    assert_eq!(look["storage"]["workbench.panel.alignment"], "left");

    // VS Code writes more than the app knows. The page tells what comes along.
    let mut theirs = saved.clone();
    theirs["name"] = "Team".into();
    theirs["icon"] = "rocket".into();
    let settings =
        "{\n  // Ours\n  \"editor.fontSize\": 21,\n  \"files.simpleDialog.enable\": true,\n}\n";
    theirs["settings"] = json!({"settings":settings}).to_string().into();
    theirs["tasks"] = json!({"tasks":null}).to_string().into();
    theirs["mcp"] = json!({"mcp":"{\"servers\":{}}"}).to_string().into();
    let storage = json!({"workbench.panel.alignment":"justify", "workbench.other":"1"});
    theirs["globalState"] = json!({ "storage": storage }).to_string().into();
    let extensions = json!([
        {"identifier":{"id":"local.alpha", "uuid":"1"}, "displayName":"The alpha",
         "applicationScoped":false},
        {"identifier":{"id":"local.beta"}, "displayName":"The beta", "disabled":true},
        {"identifier":{"id":"vscode.git"}, "displayName":"Git", "disabled":true},
    ]);
    theirs["extensions"] = extensions.to_string().into();
    let other = base.join("Team.code-profile");
    fs::write(&other, theirs.to_string()).unwrap();
    drafted(cx, &item, &other).await;
    with(cx, &item, |app, _, _| {
        let draft = page(app).draft.as_ref().unwrap();
        assert_eq!(draft.name, "Team");
        assert_eq!(draft.icon.as_deref(), Some("rocket"));
        let taken = Part::ALL.map(|part| draft.source(part) == Source::Copy);
        let has = |part: Part| draft.from.has(part);
        assert_eq!(taken, Part::ALL.map(has));
        // It has a part for tasks, but none are in it.
        assert!(has(Part::Tasks) && has(Part::Extensions) && !draft.look);
    });
    act(cx, &item, Act::Take(Part::Snippets, Source::Default));
    act(cx, &item, Act::Look(true));
    draw(cx, &item, "profile-files-import");
    act(cx, &item, Act::Create);
    let team = with(cx, &item, |app, _, _| {
        assert!(page(app).draft.is_none() && page(app).problem.is_none());
        let look = app.window_look();
        assert_eq!(look["workbench.panel.alignment"], "justify");
        page(app).chosen.clone().unwrap()
    });
    let own = data.join("profiles").join(&team);
    let read = |name: &str| fs::read_to_string(own.join(name));
    assert_eq!(read("settings.json").unwrap(), settings);
    assert!(read("keybindings.json").unwrap().starts_with("// Mine\n"));
    assert!(read("tasks.json").is_err() && read("snippets/rust.json").is_err());
    // The default profile keeps its own.
    assert_eq!(json_of(&data.join("settings.json"))["editor.fontSize"], 15);

    // The extensions wait until the user wants them.
    let wanted = |cx: &App| page(item.1.read(cx)).extensions.wanted.clone();
    settled(cx, "the names of extensions", |cx| {
        wanted(cx) == ["local.alpha"]
    })
    .await;
    act(cx, &item, Act::Use);
    settled(cx, "the settings of the file", |cx| {
        let app = item.1.read(cx);
        app.settings.user["editor.fontSize"] == 21 && app.gallery.installing.is_none()
    })
    .await;
    draw(cx, &item, "profile-files-imported");
    expect(cx, &[("Look up the extensions of this profile?", "Cancel")]);
    act(cx, &item, Act::LookUp);
    settled(cx, "the question about extensions", asked).await;
    act(cx, &item, Act::ForgetWanted);
    settled(cx, "no names", |cx| wanted(cx).is_empty()).await;
    assert!(read("wanted-extensions.json").is_err());

    // A file can replace what the profile with its name has.
    let settings = json!({"files.simpleDialog.enable":true, "editor.fontSize":23});
    theirs["settings"] = json!({"settings":settings.to_string()}).to_string().into();
    fs::write(&other, theirs.to_string()).unwrap();
    drafted(cx, &item, &other).await;
    assert!(with(cx, &item, |app, _, _| page(app).problem.is_none()));
    draw(cx, &item, "profile-files-replace");
    let question = "Profile with name 'Team' already exists. Do you want to replace its contents?";
    for (answer, size) in [("Cancel", 21), ("Replace", 23)] {
        expect(cx, &[(question, answer)]);
        act(cx, &item, Act::Create);
        settled(cx, "the question about the name", asked).await;
        settled(cx, "the answer", |cx| {
            item.1.read(cx).settings.user["editor.fontSize"] == size
        })
        .await;
    }
    with(cx, &item, |app, _, cx| {
        assert_eq!(page(app).chosen.as_ref(), Some(&team));
        assert_eq!(app.profile_names(cx).len(), 2);
    });

    // The profile has everything that came in. Another file is no profile.
    act(cx, &item, Act::Export);
    let [settings, keys, snippets, _, look] = all;
    // Git is off in it.
    let extensions = (part(Part::Extensions), true);
    exporting(cx, &item, &[settings, keys, snippets, look, extensions]).await;
    act(cx, &item, Act::Back);
    fs::write(&other, "{\"name\":1}").unwrap();
    command(cx, &item, profiles::IMPORT);
    choose(cx, &item, &other).await;
    told(cx, &item, "This profile is not valid.").await;
    let kept = with(cx, &item, |app, _, _| {
        matches!(
            page(app).draft.as_ref().map(|draft| &draft.from),
            None | Some(Origin::Nothing)
        )
    });
    assert!(kept);
    let level = item.1.read_with(cx, |app, _| newest(app).unwrap().1);
    assert!(level.is_empty(), "{level:?}");

    command(cx, &item, QUIT);
    drop(item);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified a profile in a file with the parts that the user chose, a file with more parts, the names of its extensions, and a file in place of a profile."
    );
}
