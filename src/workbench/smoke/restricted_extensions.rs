//! Extensions in a folder that nobody trusts: which ones run, what stays
//! closed for them, and what changes when trust comes and goes.
use super::*;
use crate::{
    host::restricted::SUPPORT,
    installed::{self, plan::Plan},
    workbench::gallery::{manage, shelves::Shelf},
};
use gpui::AsyncApp;

const FREE: &str = "local.free";
const CAREFUL: &str = "local.careful";
const VIEW: &str = "free.view";

/// Writes what it sees next to the folder, and does what a command says.
const FREE_CODE: &str = r"
const v = require('vscode');
const { writeFileSync } = require('node:fs');
exports.activate = context => {
  const look = () => [v.workspace.isTrusted ? 'trusted' : 'restricted', v.workspace.getConfiguration().get('free.path')];
  const tell = value => writeFileSync(SAYS, JSON.stringify(value));
  const command = (id, run) => context.subscriptions.push(v.commands.registerCommand('free.' + id, run));
  const changed = new v.EventEmitter();
  context.subscriptions.push(v.window.registerTreeDataProvider('free.view', {
    onDidChangeTreeData: changed.event, getChildren: item => item ? [] : look(), getTreeItem: name => new v.TreeItem(name),
  }));
  v.workspace.onDidGrantWorkspaceTrust(() => { changed.fire(); tell({ granted: look() }); });
  command('tell', () => tell({ look: look(), cwd: process.cwd() }));
  command('terminal', () => v.window.createTerminal('mine').show());
  command('late', () => {
    v.window.createTerminal('late').show();
    setTimeout(() => v.window.showInformationMessage('Asked for a terminal'), 1500);
  });
  command('ask', () => v.workspace.requestWorkspaceTrust());
  command('make', async () => {
    const edit = new v.WorkspaceEdit(), uri = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, 'made.txt');
    edit.createFile(uri, { contents: Buffer.from('made') });
    tell({ made: await v.workspace.applyEdit(edit) });
  });
};
";

fn says(root: &Path) -> PathBuf {
    root.with_file_name("free-says.json")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("untrusted");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    // What the folder would like: none of it counts.
    let wish = json!({"free.path": "of the folder", SUPPORT: {CAREFUL: {"supported": true}}});
    fs::write(base.join(".vscode/settings.json"), wish.to_string()).unwrap();
    fs::write(
        base.join("main.lua"),
        "local count = 12 -- a comment\nprint(\"hello\", count)\n",
    )
    .unwrap();
    let project = workspace::Project::open(vec![base.clone()]).unwrap();
    let dir = installed::for_workspace(&base).unwrap();
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    fs::write(dir.with_extension("trust"), "restricted-v1\n").unwrap();
    let trust = |says: Value| json!({"untrustedWorkspaces": says});
    let own = |name: &str| base.with_file_name(name);
    let code = format!("const SAYS = {};\n{FREE_CODE}", json!(says(root)));
    let quiet = "exports.activate = () => {};";
    for (name, more, code) in [
        (
            "free",
            json!({"activationEvents": ["*"], "enabledApiProposals": ["workspaceTrust"],
                "capabilities": trust(json!({"supported": true})),
                "contributes": {
                    "configuration": {"properties": {"free.path": {"type": "string", "default": "plain"}}},
                    "viewsContainers": {"activitybar": [{"id": "free", "title": "Free", "icon": "$(key)"}]},
                    "views": {"free": [{"id": VIEW, "name": "Free"}]}}}),
            code.as_str(),
        ),
        (
            "partly",
            json!({"capabilities": trust(json!({"supported": "limited",
                "restrictedConfigurations": ["partly.path"],
                "description": "Programs of the workspace don't run."}))}),
            quiet,
        ),
        (
            "careful",
            json!({"contributes": {"commands": [{"command": "careful.run", "title": "Careful Run"}]}}),
            quiet,
        ),
        (
            "needy",
            json!({"extensionDependencies": [CAREFUL],
                "capabilities": trust(json!({"supported": true}))}),
            quiet,
        ),
        (
            "late",
            json!({"capabilities": trust(json!({"supported": true}))}),
            quiet,
        ),
    ] {
        let mut manifest = json!({"publisher": "local", "name": name, "version": "1.0.0",
            "displayName": format!("The {name} One"), "main": "./index.js", "engines": {"vscode": "*"}});
        let all = manifest.as_object_mut().unwrap();
        all.extend(more.as_object().unwrap().clone());
        let file = own(&format!("{name}.vsix"));
        let mut zip = ZipWriter::new(fs::File::create(&file).unwrap());
        let options = SimpleFileOptions::default();
        zip.start_file("extension/package.json", options).unwrap();
        zip.write_all(manifest.to_string().as_bytes()).unwrap();
        zip.start_file("extension/index.js", options).unwrap();
        zip.write_all(code.as_bytes()).unwrap();
        zip.finish().unwrap();
        // The user only gets the last one offered.
        if name != "late" {
            installed::stage(&file, &dir).unwrap().install().unwrap();
        }
    }
    // One that comes with the folder, whatever it says about itself.
    let near = base.join("near");
    fs::create_dir(&near).unwrap();
    let manifest = json!({"publisher": "local", "name": "near", "version": "1.0.0", "main": "./index.js",
        "engines": {"vscode": "*"}, "capabilities": trust(json!({"supported": true}))});
    fs::write(near.join("package.json"), manifest.to_string()).unwrap();
    fs::write(near.join("index.js"), quiet).unwrap();
    crate::registry::mock_requests(|url| panic!("Unexpected registry request {url}"));
    Launch {
        project,
        disable_extensions: false,
        files: vec![base.join("main.lua").into()],
        extensions: vec![near],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            let done = view.downgrade().update_in(cx, |app, w, cx| run(app, w, cx));
            done.unwrap();
            draw(cx, "");
        };
    let heard = |key: &str| {
        let text = fs::read_to_string(says(root)).unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or_default();
        value[key].clone()
    };
    let rows = |app: &Workbench| -> Vec<String> {
        let rows = app.visible_tree(VIEW).map_or(&[][..], |tree| &tree.rows);
        rows.iter().map(|row| row.label.clone()).collect()
    };
    let off = |app: &Workbench, id: &str| app.disabled_reason(id).unwrap_or_default();
    let has_terminal = |app: &Workbench| app.active_terminal().is_some();
    let toast = |app: &Workbench| app.toast.as_ref().map_or("", |(_, text)| text).to_owned();
    cx.update(answers::install);

    // Only those that say so run, from the first start on. The folder can't
    // speak for the others.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(FREE));
    view.read_with(cx, |app, _| {
        assert!(!app.trust.trusted && app.host.is_some());
        let mut ids: Vec<_> = app.extensions.iter().map(|ext| &*ext.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, [FREE, "local.partly"]);
        assert_eq!(app.count_restricted(), 3);
        assert_eq!(off(app, CAREFUL), "Off in Restricted Mode");
        assert_eq!(
            off(app, "local.needy"),
            "Requires local.careful, which is off here"
        );
        assert!(off(app, "local.near").contains("don't trust"));
        assert_eq!(off(app, "local.partly"), "");
        assert!(app.settings.workspace.get("free.path").is_none());
        assert!(!app.builtin_languages().git);
    });
    update(cx, &|app, w, cx| app.show_side(Sidebar::Extensions, w, cx));
    draw(cx, "restricted-extensions-list");
    for id in ["local.partly", CAREFUL] {
        update(cx, &|app, w, cx| {
            app.open_shelf_row(Shelf::Installed, id, w, cx)
        });
        draw(cx, &format!("restricted-extensions-{}", &id[6..]));
    }
    view.read_with(cx, |app, _| {
        let notes = app.extension_card(Shelf::Installed, "local.partly").notes;
        let text = "Programs of the workspace don't run.";
        assert!(notes.iter().any(|(_, note)| note == text), "{notes:?}");
    });

    // Its view works. It sees nothing of the folder's settings, and programs
    // don't come from there.
    update(cx, &|app, w, cx| app.present_view(VIEW, false, w, cx));
    wait_for!(|app: &Workbench, _: &App| rows(app) == ["restricted", "plain"]);
    draw(cx, "restricted-extensions-view");
    update(cx, &|app, _, _| app.execute("free.tell"));
    wait_for!(|_: &Workbench, _: &App| heard("look") == json!(["restricted", "plain"]));
    let folder = view.read_with(cx, |app, _| app.workspace.root.clone());
    let place = PathBuf::from(heard("cwd").as_str().unwrap());
    assert!(
        !workspace::canonicalize(&place)
            .unwrap()
            .starts_with(&folder)
    );
    // Languages that the host knows have colors here, too.
    update(cx, &|app, w, cx| app.activate(0, w, cx));
    let wait = cx.background_executor().timer(Duration::from_secs(1));
    wait.await;
    draw(cx, "restricted-extensions-file");
    update(cx, &|app, _, _| app.execute("free.make"));
    wait_for!(|_: &Workbench, _: &App| heard("made") == true);
    assert_eq!(fs::read(folder.join("made.txt")).unwrap(), b"made");

    // Nothing starts for it, and nothing new comes in.
    update(cx, &|app, _, _| app.execute("free.terminal"));
    wait_for!(|app: &Workbench, _: &App| toast(app)
        == "Extensions can't open terminals in Restricted Mode.");
    update(cx, &|app, w, cx| {
        assert!(!has_terminal(app));
        app.task_command("buildTask", w, cx);
        app.debug_action("start", w, cx);
        assert!(!app.can_restart_host(cx));
        assert!(toast(app).contains("Manage Workspace Trust"));
    });
    // Also not after a yes that came too late, whatever the extension says.
    let folder = folder.as_path();
    update(cx, &|app, w, cx| {
        let dir = installed::for_workspace(folder).unwrap();
        let late = installed::stage(&folder.with_file_name("late.vsix"), &dir).unwrap();
        let session = app.session_ids();
        let plan = Plan::new(&dir, &app.installed, session, late, "local".into(), None).unwrap();
        app.test_install(plan, w, cx).unwrap();
        assert!(app.gallery.pending_install.is_none() && app.is_loaded(FREE));
    });

    // The user can still turn one off and on.
    for (word, on) in [("Disable", false), ("Enable", true)] {
        let question = format!("{word} {FREE} for this workspace?");
        cx.update(|cx| answers::expect(cx, &question, word));
        update(cx, &|app, w, cx| app.request_enablement(FREE, w, cx));
        wait_for!(|app: &Workbench, cx: &App| answers::done(cx)
            && app.is_loaded(FREE) == on
            && app.is_loaded("local.partly"));
        view.read_with(cx, |app, _| {
            assert!(!app.trust.trusted && !app.is_loaded(CAREFUL));
        });
    }

    // Its commands are there as soon as its view has something to show.
    update(cx, &|app, w, cx| app.present_view(VIEW, false, w, cx));
    wait_for!(|app: &Workbench, _: &App| rows(app) == ["restricted", "plain"]);

    // Yes to its question starts the others, and they see everything.
    let question = "Do you trust the authors of this workspace?";
    cx.update(|cx| answers::expect(cx, question, "Restricted Mode"));
    update(cx, &|app, _, _| app.execute("free.ask"));
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    view.read_with(cx, |app, _| assert!(!app.trust.trusted));
    cx.update(|cx| answers::expect(cx, question, "Trust Workspace"));
    update(cx, &|app, _, _| app.execute("free.ask"));
    let all = [FREE, CAREFUL, "local.needy", "local.near"];
    wait_for!(
        |app: &Workbench, _: &App| app.trust.trusted && all.iter().all(|id| app.is_loaded(id))
    );
    assert_eq!(view.read_with(cx, |app, _| app.count_restricted()), 0);
    update(cx, &|app, w, cx| app.present_view(VIEW, false, w, cx));
    wait_for!(|app: &Workbench, _: &App| rows(app) == ["trusted", "of the folder"]);

    // The window itself refuses, too, if an extension host asks for something
    // that the folder may not have.
    draw(cx, "restricted-extensions-trusted");
    update(cx, &|app, _, _| {
        app.trust.trusted = false;
        app.execute("free.late");
        app.execute("free.tell");
    });
    wait_for!(|app: &Workbench, _: &App| toast(app) == "Asked for a terminal");
    assert_eq!(heard("look"), json!(["trusted", "of the folder"]));
    draw(cx, "");
    update(cx, &|app, _, _| {
        assert!(!has_terminal(app));
        app.trust.trusted = true;
        app.execute("free.terminal");
    });
    wait_for!(|app: &Workbench, _: &App| has_terminal(app));

    // Without trust the same ones as before stay.
    update(cx, &|app, w, cx| app.set_trust(false, w, cx));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(FREE));
    view.read_with(cx, |app, _| {
        assert!(!has_terminal(app) && !app.is_loaded(CAREFUL));
        assert_eq!(app.count_restricted(), 3);
        assert!(app.settings.workspace.get("free.path").is_none());
    });

    // As soon as it runs again.
    update(cx, &|app, w, cx| app.present_view(VIEW, false, w, cx));
    wait_for!(|app: &Workbench, _: &App| rows(app) == ["restricted", "plain"]);

    // While extensions can't restart, those that run learn about the trust.
    // The others wait for the restart.
    update(cx, &|app, w, cx| {
        app.testing.running = true;
        app.set_trust(true, w, cx);
        assert!(toast(app).starts_with("Stop active tasks"));
    });
    wait_for!(|_: &Workbench, _: &App| heard("granted") == json!(["trusted", "of the folder"]));
    update(cx, &|app, w, cx| {
        assert!(!app.is_loaded(CAREFUL));
        app.testing.running = false;
        app.manage_extensions(manage::RESTART, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(CAREFUL));

    // The user can say that one needs no trust. The one in the folder stays off.
    update(cx, &|app, w, cx| {
        let wish = json!({"Local.Careful": {"supported": true, "version": "1.0.0"}});
        app.set_preference(false, SUPPORT, wish, cx);
        app.set_trust(false, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("local.needy"));
    view.read_with(cx, |app, _| {
        assert!(app.is_loaded(CAREFUL) && !app.is_loaded("local.near"));
        assert_eq!(app.count_restricted(), 1);
    });
    println!(
        "Verified extensions in Restricted Mode: only those that say so run, without settings, terminals or programs of the folder, until the user trusts it."
    );
}
