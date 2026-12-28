//! A page of an extension that changes its own address, as pages with several
//! views do. It still reaches its extension, and it can load itself again.
use super::*;
use crate::installed;
use gpui::AsyncApp;

const ID: &str = "local.address";
const MAIN: &str = r#"
const { commands, window, ViewColumn } = require('vscode');
exports.activate = context => {
  const out = window.createOutputChannel('Address');
  context.subscriptions.push(out, commands.registerCommand('address.open', () => {
    const page = window.createWebviewPanel('address', 'Address', ViewColumn.One, { enableScripts: true });
    page.webview.onDidReceiveMessage(line => {
      out.appendLine(line);
      if (!line.startsWith('heard')) page.webview.postMessage(line);
    });
    page.webview.html = `<h1>Address</h1><pre></pre><script>
      const api = acquireVsCodeApi();
      const say = text => {
        document.querySelector('pre').append(text + '\\n');
        api.postMessage(text);
      };
      // The next step begins when the extension has answered.
      const steps = [
        () => say('opened'),
        () => { history.replaceState({}, '', '?session=1'); say('replaced'); },
        () => { location.hash = 'part'; say('part'); },
        () => { history.pushState({}, '', '/another/place'); say('pushed'); },
        ${process.platform === 'win32'} ? () => { history.replaceState({}, '', '?' + 'a'.repeat(70000)); say('long'); } : undefined,
        () => { history.replaceState({}, '', first + '?session=1#part'); api.setState('again'); location.reload(); },
      ].filter(Boolean);
      const first = location.href;
      window.addEventListener('message', ({ data }) => {
        api.postMessage('heard ' + data);
        steps.shift()?.();
      });
      if (api.getState() !== 'again') steps.shift()();
      else {
        steps.length = 0;
        say('again at ' + location.search + location.hash);
      }
    </script>`;
  }));
};
"#;

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let manifest = json!({
        "publisher":"local", "name":"address", "displayName":"Address", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./main.js", "activationEvents":["onCommand:address.open"],
        "contributes":{"commands":[{"command":"address.open", "title":"Address: Open"}]}
    });
    let file = root.with_file_name("address.vsix");
    let mut zip = ZipWriter::new(fs::File::create(&file).unwrap());
    for (name, text) in [
        ("package.json", manifest.to_string().as_str()),
        ("main.js", MAIN),
    ] {
        zip.start_file(format!("extension/{name}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let dir = installed::for_workspace(root).unwrap();
    installed::stage(&file, &dir).unwrap().install().unwrap();
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    fn told(app: &Workbench) -> Vec<String> {
        let mut channels = app.channels.items.values();
        let channel = channels.find(|channel| channel.label == "Address");
        let text = channel.map(|channel| channel.text().to_string());
        let lines = text.as_deref().unwrap_or_default().lines();
        lines.map(str::to_owned).collect()
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(ID));
    view.read_with(cx, |app, _| app.execute("address.open"));
    draw(cx, "");
    let last = "again at ?session=1#part";
    let steps = ["opened", "replaced", "part", "pushed", "long", last];
    let steps = steps
        .iter()
        .filter(|step| cfg!(windows) || **step != "long");
    let expected: Vec<_> = steps
        .flat_map(|step| [step.to_string(), format!("heard {step}")])
        .collect();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        told(app).len() == expected.len()
    });
    draw(cx, "page-address");
    assert_eq!(view.read_with(cx, |app, _| told(app)), expected);
    println!(
        "Verified a page of an extension that changes its own address, loads itself again and still talks to its extension."
    );
}
