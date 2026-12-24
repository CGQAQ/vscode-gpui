//! An extension for the web runs in a process of its own, and so does one
//! that the user moves out. They work together, and one may end alone.
use super::*;
use crate::workbench::developer::{processes, running};
use gpui::AsyncApp;

const NAMES: [&str; 3] = ["main", "web", "apart"];

/// The same extension for each of the hosts. It writes what it finds into a file.
fn source(name: &str) -> String {
    r"const v = require('vscode');
exports.activate = context => {
  const on = (id, run) => context.subscriptions.push(v.commands.registerCommand('NAME.' + id, run));
  const item = v.window.createStatusBarItem('NAME.item');
  item.text = 'NAME is here';
  item.show();
  on('who', () => 'NAME ' + (typeof process) + ' ' + (typeof self) + ' ' + v.env.uiKind);
  on('all', async () => {
    const told = [];
    for (const name of ['main', 'web', 'apart']) {
      told.push(await v.commands.executeCommand(name + '.who').then(text => text, () => name + ' is missing'));
    }
    await v.workspace.fs.writeFile(v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, 'NAME.told'),
      new TextEncoder().encode(told.join()));
  });
  on('end', () => process.kill(process.pid, 'SIGKILL'));
  v.window.createTreeView('NAME.tree', { treeDataProvider: {
    getChildren: node => node ? [] : ['A row of NAME'], getTreeItem: label => new v.TreeItem(label),
  }});
};
"
    .replace("NAME", name)
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("web-extensions");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let settings = json!({"extensions.experimental.affinity":{"fixture.apart":1}});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    let extensions = NAMES.map(|name| {
        let dir = root.with_file_name(format!("extension-{name}"));
        fs::create_dir_all(&dir).unwrap();
        let entry = if name == "web" { "browser" } else { "main" };
        let mut manifest = json!({"name":name,"displayName":format!("The {name} One"),
            "publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
            "activationEvents":["*"],"contributes":{
                "views":{"explorer":[{"id":format!("{name}.tree"),"name":format!("{name} rows")}]}}});
        manifest[entry] = json!("./index.js");
        fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
        fs::write(dir.join("index.js"), source(name)).unwrap();
        dir
    });
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: extensions.to_vec(),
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
    let base = root.with_file_name("web-extensions");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // Asks one of them for an answer of each.
    let ask = |cx: &mut AsyncApp, name: &str| {
        let _ = fs::remove_file(base.join(format!("{name}.told")));
        let id = format!("{name}.all");
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":id,"args":[]}));
        });
    };
    let told = |name: &str| fs::read_to_string(base.join(format!("{name}.told")));
    let full = "main object undefined 1,web undefined object 1,apart object undefined 1";
    let shows = |app: &Workbench, name: &str| {
        let text = format!("{name} is here");
        app.status.iter().any(|item| item.entry.text == text)
    };
    let hosts = |app: &Workbench| {
        let of = |name: &str| {
            let id = format!("fixture.{name}");
            let mut list = app.developer.running.list.iter();
            list.find(|ext| ext.id == id).map(|ext| ext.host.clone())
        };
        NAMES.map(of)
    };
    let expected = [
        Some(None),
        Some(Some("Extension Host (Worker)".to_owned())),
        Some(Some("Extension Host 2".to_owned())),
    ];

    wait_for!(|app: &Workbench, _: &App| NAMES.iter().all(|name| shows(app, name)));
    for name in NAMES {
        ask(cx, name);
        wait_for!(|_: &Workbench, _: &App| told(name).is_ok_and(|text| text == full));
    }

    // The user sees where they run.
    run(cx, running::OPEN);
    wait_for!(|app: &Workbench, _: &App| hosts(app) == expected);
    draw(cx, "web-extensions-running");
    run(cx, processes::OPEN);
    let names = ["extension-host", "extension-host-web", "extension-host-2"];
    wait_for!(|app: &Workbench, cx: &App| {
        let rows = app.process_rows(cx);
        names.map(|name| rows.iter().any(|row| row.name == name)) == [true; 3]
    });
    draw(cx, "web-extensions-processes");

    // The end of one host leaves the others alone, until the user restarts.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"apart.end","args":[]}));
    });
    let mut notice = None;
    wait_for!(|app: &Workbench, _: &App| {
        let start = "Extension Host 2 terminated unexpectedly";
        let mut list = app.notices.list.items().iter();
        notice = list
            .find(|item| item.text.shown.starts_with(start))
            .map(|item| item.id);
        notice.is_some()
    });
    draw(cx, "web-extensions-ended");
    ask(cx, "web");
    let less = "main object undefined 1,web undefined object 1,apart is missing";
    wait_for!(|_: &Workbench, _: &App| told("web").is_ok_and(|text| text == less));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.press_notice(notice.unwrap(), 0, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !shows(app, "apart"));
    wait_for!(|app: &Workbench, _: &App| NAMES.iter().all(|name| shows(app, name)));
    ask(cx, "main");
    wait_for!(|_: &Workbench, _: &App| told("main").is_ok_and(|text| text == full));

    // Without a host for the web its extensions stay, but don't run.
    let settings = json!({"extensions.webWorker":false});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    wait_for!(
        |app: &Workbench, _: &App| app.settings.workspace.get("extensions.webWorker")
            == Some(&json!(false))
    );
    run(cx, "workbench.action.restartExtensionHost");
    wait_for!(|app: &Workbench, _: &App| {
        let web = app.extension_runtime.get("fixture.web");
        web.is_some_and(|web| web.status.starts_with("Does not run"))
            && shows(app, "main")
            && shows(app, "apart")
            && !shows(app, "web")
    });
    println!(
        "Verified extensions for the web and moved extensions in processes of their own, and the end of one of them."
    );
}
