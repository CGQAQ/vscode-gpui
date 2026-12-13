use super::*;
use gpui::AsyncApp;
use menus::TitleArt;
use std::sync::Arc;

pub(super) fn star(color: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="{color}" d="M8 0 10 5 16 6 12 10 13 16 8 13 3 16 4 10 0 6 6 5Z"/></svg>"#
    )
}

// A page-local message listener makes a reload observable even when the
// extension reuses the same panel handle and restores the same markup.
pub(super) const MAIN: &[u8] = br#"exports.activate = context => {
    const { commands, window, Uri, ViewColumn, ThemeIcon } = require('vscode');
    const file = name => Uri.joinPath(context.extensionUri, 'art', name);
    let panel, loads = 0;
    context.subscriptions.push(commands.registerCommand('gpui.inspectDocument', op => {
        if (op === 'open') {
            panel = window.createWebviewPanel('gpui.iconPreview', 'Icon Preview', ViewColumn.One,
                { enableScripts: true, retainContextWhenHidden: true, localResourceRoots: [] });
            context.subscriptions.push(panel, panel.webview.onDidReceiveMessage(event => {
                if (event === 'ready') loads++;
                window.showInformationMessage('Panel icon ' + event + ' ' + loads);
            }));
            panel.iconPath = new ThemeIcon('history');
            panel.webview.html = `<main>Icon Preview</main><script>
                const api = acquireVsCodeApi();
                addEventListener('message', e => { if (e.data === 'ping') api.postMessage('pong'); });
                api.postMessage('ready');
            </script>`;
        } else if (op === 'pair') panel.iconPath = { light: file('day.svg'), dark: file('night.svg') };
        else if (op === 'single') panel.iconPath = file('day.svg');
        else if (op === 'png') panel.iconPath = file('icon.png');
        else if (op === 'missing') panel.iconPath = file('missing.png');
        else if (op === 'replace') {
            panel.iconPath = file('night.svg');
            panel.iconPath = new ThemeIcon('add');
        } else if (op === 'clear') panel.iconPath = undefined;
        else if (op === 'ping') return panel.webview.postMessage('ping');
    }));
};"#;

fn pane(app: &Workbench) -> Option<&WebPane> {
    match app.tabs.get(1)? {
        Tab::Web(pane) => Some(pane),
        _ => None,
    }
}

fn art(app: &Workbench) -> Option<TitleArt> {
    pane(app)?.icon.art(&app.product_icons)
}

fn images(app: &Workbench) -> Option<[Arc<gpui::Image>; 2]> {
    match art(app)? {
        TitleArt::Images(pair) => Some(pair),
        _ => None,
    }
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let send = |cx: &mut AsyncApp, op: &str| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"gpui.inspectDocument","args":[op]}));
        });
    };
    let activate = |cx: &mut AsyncApp, index| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.activate(index, false, w, cx))
            .unwrap();
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("code-gpui.workbench-extension"));
    let history = icons::codicon('\u{ea82}').unwrap();
    send(cx, "open");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active == 1 && matches!(art(app), Some(TitleArt::Glyph(svg)) if svg == history)
    });
    draw(cx, "");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.output.iter().any(|s| s.contains("Panel icon ready 1"))
    });
    let id = view.read_with(cx, |app, _| pane(app).unwrap().id.clone());
    activate(cx, 0);
    send(cx, "pair");
    wait_until!(view, cx, |app: &Workbench, _: &App| images(app).is_some());
    let [day, night] = view.read_with(cx, |app, _| images(app).unwrap());
    assert_ne!(day.bytes, night.bytes);
    for (kind, expected) in [("Light", &day), ("Dark", &night)] {
        view.update(cx, |app, cx| {
            app.set_preference(
                true,
                "workbench.colorTheme",
                json!(format!("Default {kind} Modern")),
                cx,
            );
        });
        draw(cx, &format!("panel-icon-{}", kind.to_lowercase()));
        view.read_with(cx, |app, cx| {
            assert_eq!(app.active, 0, "An icon update revealed the hidden panel");
            let selected = view::toolbar_image(images(app).unwrap(), cx);
            assert_eq!(selected.bytes, expected.bytes);
        });
    }
    send(cx, "single");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        images(app).is_some_and(|pair| pair.iter().all(|i| i.bytes == day.bytes))
    });
    send(cx, "png");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        images(app).is_some_and(|[a, b]| a.bytes == b.bytes && a.bytes != day.bytes)
    });
    send(cx, "missing");
    wait_until!(view, cx, |app: &Workbench, _: &App| art(app).is_none());
    send(cx, "replace");
    let add = icons::codicon('\u{ea60}').unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        matches!(art(app), Some(TitleArt::Glyph(svg)) if svg == add)
    });
    send(cx, "clear");
    wait_until!(view, cx, |app: &Workbench, _: &App| art(app).is_none());
    view.read_with(cx, |app, _| assert_eq!(app.active, 0));
    activate(cx, 1);
    draw(cx, "panel-icon-fallback");
    send(cx, "ping");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.output.iter().any(|s| s.contains("Panel icon pong 1"))
    });
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(pane(app).unwrap().id, id);
        assert!(art(app).is_none());
    });
    println!(
        "Verified early webview icon, hidden tab updates, theme variants, PNG, SVG, fallback and page continuity."
    );
}
