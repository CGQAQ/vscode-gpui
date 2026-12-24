//! Links that other programs open: to an extension, back to the window that
//! made them, and to a file. The programs are processes of their own.
use super::{starting::call, *};
use crate::workbench::{app_links, notices::model::Act, profiles::Ask};

const FILE: &str = "An external application wants to open '{}' in Code GPUI. Do you want to open this file or folder?";
const EXTENSION: &str = "Allow 'Link Owner' extension to open this URI?";

fn extension(folder: &Path) -> PathBuf {
    let dir = folder.join("owner");
    fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name":"owner", "displayName":"Link Owner", "publisher":"local", "version":"1.0.0",
        "main":"./index.cjs", "engines":{"vscode":"^1.90.0"}, "activationEvents":["onUri", "onStartupFinished"]});
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    let code = "const v = require('vscode');
        exports.activate = async context => {
            context.subscriptions.push(v.window.registerUriHandler({
                handleUri: uri => { v.window.setStatusBarMessage('Got ' + uri.path + ' ' + new URLSearchParams(uri.query).get('n')); },
            }));
            const own = v.Uri.parse(v.env.uriScheme + '://local.owner/back?n=2');
            v.window.setStatusBarMessage((await v.env.asExternalUri(own)).toString(true));
        };";
    fs::write(dir.join("index.cjs"), code).unwrap();
    dir
}

fn status(cx: &App, item: &Item) -> String {
    let app = item.1.read(cx);
    let texts = app.status.iter().map(|item| item.entry.text.clone());
    texts.collect::<Vec<_>>().join("\n")
}

fn link(url: &str) -> Vec<std::ffi::OsString> {
    ["--open-url", "--", url].map(Into::into).into()
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let [one, two] = ["one", "two"].map(|name| base.join(name));
    for folder in [&one, &two] {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("a b.txt"), "first\nsecond\n").unwrap();
    }
    let owner = extension(&base);
    let launch = |folder: &Path| Launch {
        project: workspace::Project::open(vec![folder.to_owned()]).unwrap(),
        extensions: vec![owner.clone()],
        ..Launch::empty(false)
    };
    cx.update(|cx| start(launch(&one), Ask::Usual, false, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "a link of the first window", |cx| {
        status(cx, &first).contains("windowId=")
    })
    .await;
    let back = cx.update(|cx| status(cx, &first));
    let back = back.lines().find(|line| line.contains("windowId="));
    let back = back.unwrap().to_owned();
    assert!(
        back.starts_with("code-gpui://local.owner/back?n=2&windowId="),
        "{back}"
    );

    let next = launch(&two);
    cx.update(|cx| open(next, Ask::Usual, None, None, cx));
    let mut second = count(cx, 2, "the second window").await;
    second.retain(|item| item.0 != first.0);
    let second = second.remove(0);
    settled(cx, "the extension of the second window", |cx| {
        status(cx, &second).contains("windowId=")
    })
    .await;
    // The window that was used last gets a link that names none.
    cx.update(|cx| {
        let windows = cx.global_mut::<Windows>();
        let at = windows.open.iter().position(|open| open.handle == second.0);
        let last = windows.open.remove(at.unwrap());
        windows.open.push(last);
    });
    expect(cx, &[(EXTENSION, "Open")]);
    let url = "code-gpui://Local.Owner/sign-in?n=1";
    let (out, err) = call(cx, "", link(url)).await;
    assert_eq!((&*out, &*err), ("", ""));
    settled(cx, "the first link", |cx| {
        asked(cx) && status(cx, &second).contains("Got /sign-in 1")
    })
    .await;
    // The other one comes back to the window that asked for it.
    expect(cx, &[(EXTENSION, "Open and Don't Ask Again")]);
    call(cx, "", link(&back)).await;
    settled(cx, "the way back", |cx| {
        asked(cx) && status(cx, &first).contains("Got /back 2")
    })
    .await;
    assert!(!cx.update(|cx| status(cx, &second)).contains("Got /back"));
    call(cx, "", link("code-gpui://local.owner/again?n=3")).await;
    settled(cx, "a link without a question", |cx| {
        let mut all = items(cx).into_iter();
        all.any(|item| status(cx, &item).contains("Got /again 3"))
    })
    .await;

    // Nobody handles this one.
    call(cx, "", link("code-gpui://local.nobody/x")).await;
    settled(cx, "the message about an extension", |cx| {
        items(cx).iter().any(|item| {
            let mut all = item.1.read(cx).notices.list.items().iter();
            all.any(|notice| {
                notice
                    .text
                    .shown
                    .contains("'local.nobody', which is not installed")
                    && notice.buttons[0].act == Act::Find("local.nobody".into())
            })
        })
    })
    .await;

    // A file goes to the window that has its folder, on the line of the link.
    let file = one.join("a b.txt");
    let plain = url::Url::from_file_path(&file).unwrap();
    let url = format!("code-gpui://file{}:2:3", plain.path());
    let Some(app_links::Link::Path { text, .. }) = app_links::Link::read(&url) else {
        panic!("{url}");
    };
    assert!(text.ends_with("a b.txt:2:3"), "{text}");
    let question = FILE.replace("{}", &text);
    for (answer, opens) in [("No", 0), ("Yes, and Don't Ask Again", 1)] {
        cx.update(|cx| answers::expect(cx, &question, answer));
        call(cx, "", link(&url)).await;
        settled(cx, "the question about a file", asked).await;
        settled(cx, "the file", |cx| first.1.read(cx).tabs.len() == opens).await;
    }
    draw(cx, &first, "app-links-file");
    first.1.read_with(cx, |app, cx| {
        let editor = app.tabs[0].editor().unwrap().read(cx);
        assert_eq!(editor.cursor_position().line, 1);
        assert!(app.toast.is_none(), "{:?}", app.toast);
    });
    assert!(second.1.read_with(cx, |app, _| app.tabs.is_empty()));
    let settings = cx.update(|cx| preferences(cx));
    assert_eq!(settings[app_links::SETTING], false);
    // These only show something, in the window that was used last.
    call(cx, "", link("code-gpui://settings/editor.fontSize")).await;
    call(cx, "", link("code-gpui:extension/local.owner")).await;
    settled(cx, "the settings and the page of the extension", |cx| {
        items(cx).iter().any(|item| {
            let app = item.1.read(cx);
            let has = |shown: &dyn Fn(&Tab) -> bool| app.tabs.iter().any(shown);
            has(&|tab| match tab {
                Tab::Settings(page) => page.filter.read(cx).value() == "editor.fontSize",
                _ => false,
            }) && has(&|tab| tab.title().contains("Link Owner"))
        })
    })
    .await;
    // Now without a question, and in a window of its own.
    call(cx, "", link(&format!("{url}?windowId=_blank"))).await;
    let mut all = count(cx, 3, "a window for the file").await;
    all.retain(|item| item.0 != first.0 && item.0 != second.0);
    settled(cx, "the file in it", |cx| {
        texts(all[0].1.read(cx)) == ["first\nsecond\n"]
    })
    .await;
    command(cx, &first, QUIT);
    drop((first, second, all));
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified links of other programs to an extension after a question, back to the window that made them, to a missing extension, and to a line of a file."
    );
}
