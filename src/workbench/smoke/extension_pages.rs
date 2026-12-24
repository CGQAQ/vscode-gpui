//! Pages of extensions: a server of this computer by another port, files of a
//! file system that the extension provides, no forms, and the state of a view.
use super::{gallery::manage, *};
use gpui::AsyncApp;
use menus::TitleArt;

fn picture(root: &Path) -> PathBuf {
    root.with_file_name("pages").join("mark.svg")
}

pub(super) fn launch(root: &Path) -> Launch {
    let icon = picture(root);
    let base = icon.parent().unwrap();
    fs::create_dir_all(base).unwrap();
    fs::write(&icon, super::panel_icon_probe::star("#e51400")).unwrap();
    Launch {
        project: workspace::Project::open(vec![base.to_owned()]).unwrap(),
        files: vec![],
        extensions: vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/pages-fixture")],
        disable_extensions: false,
    }
}

/// What the pages and their extension told.
fn told(app: &Workbench) -> &str {
    let mut texts = app.status.iter().map(|item| item.entry.text.as_str());
    let found = texts.find(|text| text.starts_with("pages: "));
    found.unwrap_or_default()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    root: &Path,
) {
    macro_rules! tells {
        ($($text:expr),+) => {{
            for text in [$($text),+] {
                wait_until!(view, cx, |app: &Workbench, _: &App| told(app).contains(text));
            }
            draw(cx, "");
        }};
    }
    let icon = picture(root);
    let loaded = |app: &Workbench| app.is_loaded("fixture.pages");
    wait_until!(view, cx, |app: &Workbench, _: &App| loaded(app));

    for (forms, form) in [(json!(null), "form true"), (json!(false), "form false")] {
        view.read_with(cx, |app, _| {
            app.send(json!({"type": "command", "id": "pages.open", "args": [forms, icon]}));
        });
        wait_until!(view, cx, |app: &Workbench, _: &App| {
            matches!(app.tabs.get(app.active), Some(Tab::Web(_)))
        });
        draw(cx, "");
        tells!(
            form,
            "picture 120",
            "secret missing",
            "style rgb(1, 128, 64)"
        );
        // WebKit can't send requests to another port.
        if cfg!(windows) {
            tells!(
                "served /there?from=localhost",
                "served /there?from=127.0.0.1"
            );
        }
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let Some(Tab::Web(pane)) = app.tabs.get(app.active) else {
            return false;
        };
        let art = pane.icon.art(&app.product_icons);
        matches!(art, Some(TitleArt::Images([light, _])) if light.bytes == fs::read(&icon).unwrap())
    });
    draw(cx, "extension-pages");

    // A view finds what its page saved, also after a new start of the host.
    let show = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.execute("pages.view.focus"));
    };
    show(cx);
    tells!("resolved nothing", "had 0");
    draw(cx, "extension-pages-view");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(manage::RESTART), w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| !loaded(app));
    wait_until!(view, cx, |app: &Workbench, _: &App| loaded(app));
    show(cx);
    tells!(r#"resolved {"count":1}"#, "had 1");
    draw(cx, "extension-pages-again");
    println!(
        "Verified pages of extensions: another port of this computer, files that only an extension has, no forms, a picture of the folder and the state of a view after a restart."
    );
}
