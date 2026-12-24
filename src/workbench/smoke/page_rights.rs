//! What a page of an extension may use: no camera, no microphone and no
//! location, and nobody is asked about them.
use super::*;
use crate::installed;
use gpui::AsyncApp;

const ID: &str = "local.rights";
const MAIN: &str = r#"
const { commands, window, ViewColumn } = require('vscode');
exports.activate = context => {
  const out = window.createOutputChannel('Rights');
  context.subscriptions.push(out, commands.registerCommand('rights.open', () => {
    const page = window.createWebviewPanel('rights', 'Rights', ViewColumn.One, { enableScripts: true });
    page.webview.onDidReceiveMessage(line => out.appendLine(line));
    page.webview.html = `<h1>Rights</h1><pre></pre><script>
      const api = acquireVsCodeApi();
      const media = wanted => navigator.mediaDevices.getUserMedia(wanted);
      const asks = {
        microphone: () => media({ audio: true }),
        camera: () => media({ video: true }),
        both: () => media({ audio: true, video: true }),
        location: () => new Promise((found, failed) => navigator.geolocation.getCurrentPosition(found,
          error => failed({ name: error.code === error.PERMISSION_DENIED ? 'NotAllowedError' : error.message }))),
      };
      (async () => {
        for (const [what, ask] of Object.entries(asks)) {
          let answer = 'given';
          try { await ask(); } catch (error) { answer = error.name; }
          document.querySelector('pre').append(what + ': ' + answer + '\\n');
          api.postMessage(what + ': ' + answer);
        }
      })();
    </script>`;
  }));
};
"#;

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let manifest = json!({
        "publisher":"local", "name":"rights", "displayName":"Rights", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./main.js", "activationEvents":["onCommand:rights.open"],
        "contributes":{"commands":[{"command":"rights.open", "title":"Rights: Open"}]}
    });
    let file = root.with_file_name("rights.vsix");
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
        let channel = channels.find(|channel| channel.label == "Rights");
        let text = channel.map(|channel| channel.text().to_string());
        let lines = text.as_deref().unwrap_or_default().lines();
        lines.map(str::to_owned).collect()
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(ID));
    view.read_with(cx, |app, _| app.execute("rights.open"));
    draw(cx, "");
    // A question of the system would stop the page here.
    wait_until!(view, cx, |app: &Workbench, _: &App| told(app).len() == 4);
    draw(cx, "page-rights");
    let told = view.read_with(cx, |app, _| told(app));
    if cfg!(windows) {
        let refused = ["microphone", "camera", "both", "location"];
        assert_eq!(told, refused.map(|what| format!("{what}: NotAllowedError")));
    } else {
        // WebKit offers less to pages without an address in the web.
        assert!(!told.iter().any(|line| line.ends_with("given")), "{told:?}");
    }
    println!(
        "Verified a page of an extension that gets no camera, microphone or location, without a question."
    );
}
