//! Commands for extensions in processes of their own, while a window is open.
//! Those processes have a registry that signs its packages.
use super::{
    extension_sets::{ALPHA, BETA, act, archived, installed, page},
    *,
};
use crate::workbench::{
    profiles::{Ask, page::Act},
    smoke::signed_registry::{Release, answer},
};
use std::{ffi::OsString, process::Command};

/// The registry has one more version when this is set.
const LATER: &str = "CODE_GPUI_COMMAND_LINE_LATER";
/// Starts such a process, before the arguments of the command.
const CHILD: &str = "--extension-command";

fn releases(name: &str) -> Vec<Release> {
    let old = Release::old;
    match name {
        "alpha" if std::env::var_os(LATER).is_some() => vec![old("2.0.0"), old("1.0.0")],
        "gone" => vec![],
        "plain" => vec![Release {
            signed: false,
            ..old("1.0.0")
        }],
        _ => vec![old("1.0.0")],
    }
}

fn registry(url: &url::Url) -> Vec<u8> {
    let path = url.path();
    if path == "/api/local/gone/latest" {
        // Nobody can install it any more.
        let entry = json!({"namespace":"local", "name":"gone", "version":"1.0.0"});
        let mut entry = entry.as_object().unwrap().clone();
        entry.insert("deprecated".into(), true.into());
        return serde_json::to_vec(&entry).unwrap();
    }
    // Somebody changed this package after it was signed.
    let changed = path.contains("/broken/") && path.ends_with("/signature");
    answer(
        url,
        |_, name| releases(name),
        |_, name, version| {
            let extra = match name {
                "alpha" => json!({"extensionDependencies": [BETA]}),
                _ if changed => json!({"description": "Another one"}),
                _ => json!({}),
            };
            archived(name, version, extra)
        },
    )
}

/// Be such a process, if the arguments say so.
pub(in crate::workbench) fn child() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != "--smoke-test" || args.next()? != CHILD {
        return None;
    }
    crate::registry::mock_requests(registry);
    let args: Vec<_> = args.collect();
    Some(crate::cli::extensions::run(&args).expect("a command"))
}

/// Run one in the background, as the window goes on.
async fn run(
    cx: &mut AsyncApp,
    data: &Path,
    later: bool,
    args: &[&str],
) -> (String, String, Option<i32>) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--smoke-test", CHILD]).args(args);
    command.env("CODE_GPUI_DATA_DIR", data);
    if later {
        command.env(LATER, "1");
    }
    let done = cx.background_spawn(async move { command.output() });
    let done = done.await.unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap().replace("\r\n", "\n");
    (text(done.stdout), text(done.stderr), done.status.code())
}

fn loaded(app: &Workbench, ids: &[(&str, &str)]) -> bool {
    app.gallery.installing.is_none()
        && installed(app) == ids.iter().map(|(id, _)| *id).collect::<Vec<_>>()
        && ids.iter().all(|(id, version)| {
            app.is_loaded(id)
                && app
                    .local_info(id)
                    .is_some_and(|ext| ext.version == *version)
        })
}

/// Wait for the message about a change, and restart the extensions.
async fn follow(cx: &mut AsyncApp, item: &Item) {
    let notice = |app: &Workbench| {
        let mut all = app.notices.list.items().iter();
        let found = all.find(|notice| notice.text.shown.contains("changed the extensions of"));
        found.map(|notice| notice.id)
    };
    settled(cx, "the message about changed extensions", |cx| {
        notice(item.1.read(cx)).is_some()
    })
    .await;
    with(cx, item, |app, w, cx| {
        let id = notice(app).unwrap();
        app.press_notice(id, 0, w, cx);
    });
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let folder = base.join("one");
    fs::create_dir_all(&folder).unwrap();
    let here = folder.to_str().unwrap();
    let launch = Launch::from_args([OsString::from(&folder)]).unwrap();
    cx.update(|cx| start(launch, Ask::Usual, true, None, cx));
    let first = count(cx, 1, "the window").await.remove(0);
    settled(cx, "a folder without extensions", |cx| {
        let app = first.1.read(cx);
        app.session.is_some() && loaded(app, &[])
    })
    .await;
    // The profiles are in the one, the extensions of this folder in the other.
    let data = settings::profile().unwrap();
    let state = base.join("smoke-state");
    let ok = |(out, err, code): (String, String, Option<i32>)| {
        assert_eq!((&*err, code), ("", Some(0)), "{out}");
        out
    };

    // The words are those of VS Code.
    let list = ["--list-extensions", "--show-versions"];
    assert_eq!(ok(run(cx, &state, false, &list).await), "");
    let text = ok(run(cx, &state, false, &["--install-extension", ALPHA]).await);
    assert_eq!(
        text,
        "Installing extensions...\n\
         Installing extension 'local.alpha'...\n\
         Extension 'local.alpha' needs these extensions, which are installed too: local.beta\n\
         You install something of these publishers for the first time: local\n\
         Extension 'local.beta' v1.0.0 was successfully installed.\n\
         Extension 'local.alpha' v1.0.0 was successfully installed.\n\
         Extensions can run as your user in every folder that you trust.\n"
    );
    let trust = fs::read_to_string(state.join("extension-trust.json")).unwrap();
    assert!(trust.contains("\"local\""));
    let text = ok(run(cx, &state, false, &list).await);
    assert_eq!(text, "local.alpha@1.0.0\nlocal.beta@1.0.0\n");

    // The window waits for the user before it runs them.
    follow(cx, &first).await;
    settled(cx, "both in the window", |cx| {
        loaded(first.1.read(cx), &[(ALPHA, "1.0.0"), (BETA, "1.0.0")])
    })
    .await;

    // A wrong signature is refused, no signature is only said.
    let names = ["local.broken", "local.gone", "local.plain"];
    let args = names.map(|name| ["--install-extension", name]).concat();
    let (out, err, code) = run(cx, &state, false, &args).await;
    assert_eq!(code, Some(1));
    let line = "No signature confirms that these publishers made the packages: local\n";
    assert!(out.contains(line), "{out}");
    let refused =
        "Error while installing extension local.broken: The signature of this package is wrong.";
    assert!(err.starts_with(refused), "{err}");
    assert!(
        err.contains("\nExtension 'local.gone' not found.\n"),
        "{err}"
    );
    let end = "\nFailed Installing Extensions: local.broken, local.gone\n";
    assert!(err.ends_with(end), "{err}");
    let text = ok(run(cx, &state, false, &["--uninstall-extension", names[2]]).await);
    assert_eq!(
        text,
        "Uninstalling local.plain...\nExtension 'local.plain' was successfully uninstalled!\n"
    );

    // An update for all profiles reaches the window too.
    let text = ok(run(cx, &state, true, &["--update-extensions"]).await);
    assert_eq!(
        text,
        "Updating extensions: local.alpha\nExtension 'local.alpha' v2.0.0 was successfully updated.\n"
    );
    follow(cx, &first).await;
    settled(cx, "the update in the window", |cx| {
        loaded(first.1.read(cx), &[(ALPHA, "2.0.0"), (BETA, "1.0.0")])
    })
    .await;

    // The folder has one for itself.
    const GAMMA: &str = "local.gamma";
    let args = ["--install-extension", GAMMA, here];
    let text = ok(run(cx, &data, false, &args).await);
    assert!(text.contains("Extension 'local.gamma' v1.0.0 was successfully installed."));
    follow(cx, &first).await;
    let three = [(ALPHA, "2.0.0"), (BETA, "1.0.0"), (GAMMA, "1.0.0")];
    settled(cx, "one more for the folder", |cx| {
        loaded(first.1.read(cx), &three)
    })
    .await;
    let text = ok(run(cx, &state, false, &["--list-extensions"]).await);
    assert_eq!(text, "local.alpha\nlocal.beta\n");
    let text = ok(run(cx, &data, false, &["--list-extensions", here]).await);
    assert_eq!(text, "local.alpha\nlocal.beta\nlocal.gamma\n");

    // So has a profile.
    let (out, err, code) = run(
        cx,
        &data,
        false,
        &["--list-extensions", "--profile", "Nobody"],
    )
    .await;
    let missing = "Profile 'Nobody' not found.\n";
    assert_eq!((&*out, &*err, code), ("", missing, Some(1)));
    with(cx, &first, |app, w, cx| app.show_profiles(None, w, cx));
    act(cx, &first, Act::New);
    act(cx, &first, Act::Create);
    let name = with(cx, &first, |app, _, _| {
        let id = page(app).chosen.clone().unwrap();
        let text = fs::read_to_string(data.join("profiles/profiles.json")).unwrap();
        let list: Value = serde_json::from_str(&text).unwrap();
        let all = list["profiles"].as_array().unwrap();
        let own = all.iter().find(|profile| profile["id"] == *id).unwrap();
        own["name"].as_str().unwrap().to_owned()
    });
    act(cx, &first, Act::Use);
    let shared = [(ALPHA, "2.0.0"), (BETA, "1.0.0")];
    settled(cx, "a profile with those of all", |cx| {
        loaded(first.1.read(cx), &shared)
    })
    .await;
    let args = ["--profile", &name, "--install-extension", GAMMA, here];
    ok(run(cx, &data, false, &args).await);
    follow(cx, &first).await;
    settled(cx, "one more for the profile", |cx| {
        loaded(first.1.read(cx), &three)
    })
    .await;
    draw(cx, &first, "command-line-extensions");

    let (out, err, code) = run(cx, &state, false, &["--uninstall-extension", BETA]).await;
    let reason = "Cannot uninstall 'The beta' extension. 'The alpha' extension depends on this.\n";
    assert_eq!(
        (&*out, &*err, code),
        ("Uninstalling local.beta...\n", reason, Some(1))
    );
    let args = [
        "--uninstall-extension",
        ALPHA,
        "--uninstall-extension",
        BETA,
    ];
    ok(run(cx, &state, false, &args).await);
    follow(cx, &first).await;
    settled(cx, "only that of the profile", |cx| {
        loaded(first.1.read(cx), &[(GAMMA, "1.0.0")])
    })
    .await;

    command(cx, &first, QUIT);
    drop(first);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    println!(
        "Verified commands that list, install, update and remove extensions for all profiles, a folder and a profile in processes of their own, a wrong signature, and an open window that follows them."
    );
}
