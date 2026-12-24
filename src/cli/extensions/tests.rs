//! Commands with a registry of their own and folders of the test.
use super::*;
use crate::{
    installed::{
        self, Staged, channels, enablement, everywhere,
        profiles::{Review, Selection, Source},
    },
    registry::versions::Choice,
};
use anyhow::{Context as _, anyhow};
use registry::{Found, Want};
use semver::Version;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, sync::Mutex};
use tempfile::TempDir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn pack(manifest: &Value) -> Vec<u8> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(vec![]));
    let options = SimpleFileOptions::default();
    zip.start_file("extension/package.json", options).unwrap();
    zip.write_all(manifest.to_string().as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

fn manifest(id: &str, version: &str, more: Value) -> Value {
    let (publisher, name) = id.split_once('.').unwrap();
    let mut all = json!({
        "publisher":publisher, "name":name, "version":version, "engines":{"vscode":"*"}
    });
    for (key, value) in more.as_object().unwrap() {
        all[key] = value.clone();
    }
    all
}

/// All versions of some extensions. Those with a minus are pre-releases.
#[derive(Default)]
struct Fake {
    all: Mutex<BTreeMap<String, Vec<Value>>>,
}

impl Fake {
    fn add(&self, id: &str, version: &str, more: Value) {
        let mut all = self.all.lock().unwrap();
        let list = all.entry(id.to_ascii_lowercase()).or_default();
        list.push(manifest(id, version, more));
    }
}

fn version_of(manifest: &Value) -> Version {
    Version::parse(manifest["version"].as_str().unwrap()).unwrap()
}

impl Registry for Fake {
    fn find(&self, id: &str, want: &Want) -> Result<Found> {
        if id == "a.offline" {
            return Err(anyhow!("Could not reach Open VSX"));
        }
        let all = self.all.lock().unwrap();
        let Some(list) = all.get(id) else {
            return Ok(Found::Nothing);
        };
        let mut fits: Vec<_> = list.iter().map(version_of).collect();
        fits.sort();
        let found = fits.iter().rev().find(|version| match want {
            Want::Newest { previews } => *previews || version.pre.is_empty(),
            Want::Exactly(wanted) => *version == wanted,
        });
        Ok(match (found, want) {
            (Some(version), _) => Found::Version(Choice {
                version: version.clone(),
                target: "universal",
                pre_release: false,
                published: None,
            }),
            (None, Want::Exactly(_)) => Found::Nothing,
            _ => Found::NoRelease,
        })
    }

    fn fetch(&self, id: &str, choice: &Choice, dir: &Path) -> Result<Staged> {
        let all = self.all.lock().unwrap();
        let mut list = all[id].iter();
        let found = list.find(|own| version_of(own) == choice.version);
        let file = tempfile::NamedTempFile::new()?;
        fs::write(file.path(), pack(found.context("no such version")?))?;
        installed::stage(file.path(), dir)
    }
}

struct Test {
    temp: TempDir,
    registry: Fake,
}

impl Test {
    fn new() -> Self {
        Self {
            temp: tempfile::tempdir().unwrap(),
            registry: Fake::default(),
        }
    }

    fn workspace(&self, name: &str) -> PathBuf {
        self.temp.path().join("installed").join(name)
    }

    /// What a command prints, what it complains about, and its exit code.
    fn run_at(&self, place: Place, args: &[&str]) -> (String, String, i32) {
        let args: Vec<_> = args.iter().map(OsString::from).collect();
        let (mut out, mut err) = (vec![], vec![]);
        let mut run = Run {
            place,
            registry: &self.registry,
            out: &mut out,
            err: &mut err,
            news: false,
        };
        let done = run.command(&Args::parse(&args));
        let code = match done {
            Ok(done) => i32::from(!done),
            Err(error) => {
                writeln!(err, "{error:#}").unwrap();
                1
            }
        };
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (text(out), text(err), code)
    }

    fn run(&self, args: &[&str]) -> (String, String, i32) {
        self.run_at(Place::at(self.workspace("empty-window"), None), args)
    }

    /// The same without a problem.
    fn good(&self, args: &[&str]) -> String {
        let (out, err, code) = self.run(args);
        assert_eq!((&*err, code), ("", 0), "{args:?}: {out}");
        out
    }

    fn list(&self) -> String {
        let text = self.good(&["--list-extensions", "--show-versions"]);
        text.trim_end().replace('\n', " ")
    }

    fn file(&self, name: &str, manifest: &Value) -> String {
        let path = self.temp.path().join(name);
        fs::write(&path, pack(manifest)).unwrap();
        path.into_os_string().into_string().unwrap()
    }
}

const RUNS: &str = "Extensions can run as your user in every folder that you trust.\n";

fn unsigned(publisher: &str) -> String {
    format!("No signature confirms that these publishers made the packages: {publisher}\n")
}

#[test]
fn an_id_brings_the_newest_release_or_the_version_behind_it() {
    let test = Test::new();
    for version in ["1.0.0", "1.1.0", "2.0.0-beta.1"] {
        test.registry.add("Pub.Tool", version, json!({}));
    }
    let text = test.good(&["--install-extension", "Pub.Tool"]);
    let expected = format!(
        "Installing extensions...\nInstalling extension 'pub.tool'...\n{}\
         Extension 'Pub.Tool' v1.1.0 was successfully installed.\n{RUNS}",
        unsigned("pub")
    );
    assert_eq!(text, expected);
    assert_eq!(test.list(), "Pub.Tool@1.1.0");

    let text = test.good(&["--install-extension", "pub.tool"]);
    let known = "Extension 'pub.tool' v1.1.0 is already installed. Use '--force' option to update to latest version or provide '@<version>' to install a specific version, for example: 'pub.tool@1.2.3'.";
    assert_eq!(text, format!("Installing extensions...\n{known}\n"));
    let text = test.good(&["--force", "--install-extension", "pub.tool"]);
    assert!(text.ends_with("\nExtension 'pub.tool' is already installed.\n"));

    // An older version, which later commands don't leave by themselves.
    let text = test.good(&["--install-extension", "pub.tool@1.0.0"]);
    assert_eq!(
        text,
        "Installing extensions...\nUpdating the extension 'pub.tool' to the version 1.0.0\n\
         Installing extension 'pub.tool' v1.0.0...\n\
         Extension 'Pub.Tool' v1.0.0 was successfully installed.\n"
    );
    let store = test.workspace("everywhere");
    assert!(channels::read(&store).unwrap().pinned("pub.tool"));
    let text = test.good(&["--install-extension=pub.tool@1.0.0"]);
    assert!(text.ends_with("\nExtension 'pub.tool@1.0.0' is already installed.\n"));

    test.good(&["--install-extension", "pub.tool@prerelease", "--force"]);
    assert_eq!(test.list(), "Pub.Tool@2.0.0-beta.1");
    let kept = channels::read(&store).unwrap();
    assert!(kept.previews("pub.tool") && !kept.pinned("pub.tool"));
    // Without the option it goes back to releases.
    test.good(&["--install-extension", "pub.tool", "--force"]);
    assert_eq!(test.list(), "Pub.Tool@1.1.0");
    assert!(!channels::read(&store).unwrap().previews("pub.tool"));
}

#[test]
fn a_failure_is_named_at_the_end_and_the_others_are_installed() {
    let test = Test::new();
    test.registry.add("a.good", "1.0.0", json!({}));
    test.registry.add("a.beta", "1.0.0-beta", json!({}));
    test.registry
        .add("a.future", "1.0.0", json!({"engines":{"vscode":"^9.0.0"}}));
    test.registry.add(
        "a.needy",
        "1.0.0",
        json!({"extensionDependencies":["a.away"]}),
    );
    let names = [
        "a.away",
        "a.good",
        "a.beta",
        "a.future",
        "a.needy",
        "a.offline",
        "a.good@7.0.0",
    ];
    let mut args = vec![];
    names
        .iter()
        .for_each(|name| args.extend(["--install-extension", name]));
    let (out, err, code) = test.run(&args);
    assert_eq!(code, 1);
    assert!(out.contains("Extension 'a.good' v1.0.0 was successfully installed."));
    let lines: Vec<_> = err.lines().collect();
    assert_eq!(lines[0], "Extension 'a.away' not found.");
    assert_eq!(lines[1], USE_ID);
    let beta = "Error while installing extension a.beta: Can't install release version of 'a.beta' extension because it has no release version.";
    assert_eq!(lines[2], beta);
    assert!(lines[3].starts_with("Error while installing extension a.future: Can't install 'a.future' extension because it is not compatible"));
    assert!(lines[4].contains("Cannot download a.away: Extension 'a.away' not found."));
    assert!(lines[5].ends_with("a.offline: Could not reach Open VSX"));
    assert_eq!(lines[6], "Extension 'a.good@7.0.0' not found.");
    let all = "Failed Installing Extensions: a.away, a.beta, a.future, a.needy, a.offline, a.good";
    assert_eq!(lines[8], all);
    assert_eq!(test.list(), "a.good@1.0.0");
    // Nothing is left behind.
    let left = fs::read_dir(test.workspace("everywhere")).unwrap();
    let left = left.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    assert!(left.filter(|name| name.starts_with(".tmp")).count() == 0);
}

#[test]
fn an_extension_comes_with_what_it_needs_and_a_pack_with_its_members() {
    let test = Test::new();
    test.registry.add(
        "a.top",
        "1.0.0",
        json!({"extensionDependencies":["a.base"]}),
    );
    test.registry.add(
        "a.base",
        "1.0.0",
        json!({"extensionDependencies":["a.deep"]}),
    );
    test.registry.add("a.deep", "1.0.0", json!({}));
    let members = ["a.top", "b.one", "b.gone", "b.beta"];
    test.registry
        .add("b.pack", "1.0.0", json!({"extensionPack":members}));
    test.registry.add(
        "b.one",
        "1.0.0",
        json!({"extensionPack":["b.inner", "b.pack"]}),
    );
    test.registry.add("b.inner", "1.0.0", json!({}));
    test.registry.add("b.beta", "1.0.0-beta", json!({}));
    let text = test.good(&["--install-extension", "a.top"]);
    let expected = format!(
        "Installing extensions...\nInstalling extension 'a.top'...\n\
         Extension 'a.top' needs these extensions, which are installed too: a.base\n\
         Extension 'a.top' needs these extensions, which are installed too: a.deep\n{}\
         Extension 'a.deep' v1.0.0 was successfully installed.\n\
         Extension 'a.base' v1.0.0 was successfully installed.\n\
         Extension 'a.top' v1.0.0 was successfully installed.\n{RUNS}",
        unsigned("a")
    );
    assert_eq!(text, expected);
    let text = test.good(&["--install-extension", "b.pack"]);
    assert!(text.contains("\nSkipping 'b.gone' of the pack. It was not found.\n"));
    assert!(text.contains("\nSkipping 'b.beta' of the pack. Can't install release version"));
    let all = "a.base@1.0.0 a.deep@1.0.0 a.top@1.0.0 b.inner@1.0.0 b.one@1.0.0 b.pack@1.0.0";
    assert_eq!(test.list(), all);

    let (out, err, code) = test.run(&["--uninstall-extension", "a.base"]);
    let reason = "Cannot uninstall 'base' extension. 'top' extension depends on this.\n";
    assert_eq!(
        (&*out, &*err, code),
        ("Uninstalling a.base...\n", reason, 1)
    );
    let args = [
        "--uninstall-extension",
        "b.pack",
        "--uninstall-extension",
        "A.base",
    ];
    let text = test.good(&args);
    let expected = "Uninstalling b.pack...\nExtension 'b.pack' was successfully uninstalled!\n\
         Uninstalling A.base...\nExtension 'A.base' was successfully uninstalled!\n";
    assert_eq!(text, expected);
    assert_eq!(test.list(), "a.deep@1.0.0");
    let (_, err, code) = test.run(&["--uninstall-extension", "a.base"]);
    let missing = format!("Extension 'a.base' is not installed.\n{USE_ID}\n");
    assert_eq!((err, code), (missing, 1));
}

#[test]
fn a_file_is_installed_as_it_is() {
    let test = Test::new();
    test.registry.add("a.base", "1.0.0", json!({}));
    let new = manifest(
        "My.Tool",
        "2.0.0",
        json!({"extensionDependencies":["a.base"]}),
    );
    let new = test.file("new one.vsix", &new);
    let old = test.file("old.VSIX", &manifest("my.tool", "1.0.0", json!({})));
    let text = test.good(&["--install-extension", &new]);
    assert!(text.contains("\nExtension 'new one.vsix' was successfully installed.\n"));
    assert_eq!(test.list(), "a.base@1.0.0 My.Tool@2.0.0");
    let text = test.good(&["--install-extension", &old]);
    let newer = "A newer version of extension 'My.Tool' v2.0.0 is already installed. Use '--force' option to downgrade to older version.";
    assert_eq!(text, format!("Installing extensions...\n{newer}\n"));
    test.good(&["--install-extension", &old, "--force"]);
    assert_eq!(test.list(), "a.base@1.0.0 my.tool@1.0.0");
    // The same version can have other files.
    let again = manifest(
        "my.tool",
        "1.0.0",
        json!({"categories":["Themes", "Other"]}),
    );
    let again = test.file("again.vsix", &again);
    test.good(&["--install-extension", &again]);
    test.good(&["--install-extension", &again]);
    assert_eq!(
        test.good(&["--list-extensions", "--category", "themes"]),
        "my.tool\n"
    );
    assert_eq!(test.good(&["--list-extensions", "--category=Azure"]), "");
    let text = test.good(&["--list-extensions", "--category=x"]);
    assert!(text.starts_with("Invalid category please enter"));
    let text = test.good(&["--category", "--list-extensions"]);
    assert!(text.starts_with("Possible Categories: \nai\nazure\n") && text.lines().count() == 21);

    let path = test.workspace("everywhere").join("my.tool.vsix");
    let text = test.good(&[
        "--locate-extension",
        "my.tool",
        "--locate-extension",
        "a.away",
    ]);
    assert_eq!(text, format!("{}\n", path.display()));
    let future = manifest("a.b", "1.0.0", json!({"engines":{"vscode":"^9.0.0"}}));
    let future = test.file("future.vsix", &future);
    let missing = test.temp.path().join("missing.vsix");
    let missing = missing.to_str().unwrap();
    let args = [
        "--install-extension",
        &future,
        "--install-extension",
        missing,
    ];
    let (_, err, code) = test.run(&args);
    assert_eq!(code, 1);
    assert!(err.contains("Unable to install extension 'a.b' as it is not compatible with VS Code"));
    assert!(err.ends_with(&format!("Extensions: {future}, {missing}\n")));
    test.good(&["--uninstall-extension", &again]);
    assert_eq!(test.list(), "a.base@1.0.0");
}

#[test]
fn updates_follow_releases_or_previews_and_leave_removed_members_out() {
    let test = Test::new();
    test.registry.add(
        "a.pack",
        "1.0.0",
        json!({"extensionPack":["a.one", "a.two"]}),
    );
    test.registry.add("a.one", "1.0.0", json!({}));
    test.registry.add("a.two", "1.0.0", json!({}));
    assert_eq!(
        test.good(&["--update-extensions"]),
        "No extension to update\n"
    );
    test.good(&["--install-extension", "a.pack"]);
    let own = test.file("own.vsix", &manifest("my.own", "1.0.0", json!({})));
    test.good(&[
        "--install-extension",
        &own,
        "--uninstall-extension",
        "a.one",
    ]);
    test.good(&["--uninstall-extension", "a.one"]);
    assert_eq!(
        test.good(&["--update-extensions"]),
        "No extension to update\n"
    );
    let more = json!({"extensionPack":["a.one", "a.two", "a.three"]});
    test.registry.add("a.pack", "2.0.0", more);
    test.registry.add("a.two", "2.0.0-beta", json!({}));
    test.registry.add("a.three", "1.0.0", json!({}));
    let text = test.good(&["--update-extensions"]);
    assert!(text.starts_with("Updating extensions: a.pack\n"));
    assert!(text.contains("\nExtension 'a.pack' v2.0.0 was successfully updated.\n"));
    let all = "a.pack@2.0.0 a.three@1.0.0 a.two@1.0.0 my.own@1.0.0";
    assert_eq!(test.list(), all);
    test.good(&["--install-extension", "a.two", "--pre-release", "--force"]);
    test.registry
        .add("a.two", "2.0.0", json!({"engines":{"vscode":"^9.0.0"}}));
    let (_, err, code) = test.run(&["--update-extensions"]);
    assert!(err.starts_with("Error while updating extension a.two: Can't install"));
    // VS Code says that all went well too.
    assert_eq!(code, 0);
}

#[test]
fn folders_and_profiles_have_their_own_and_those_of_all() -> Result<()> {
    let test = Test::new();
    test.registry.add("a.all", "1.0.0", json!({}));
    test.registry.add("a.own", "1.0.0", json!({}));
    let dir = test.temp.path().join("profiles/work/extensions");
    let folder = test.workspace("folder");
    let profile = || {
        let set = Selection::of_profile("Work", dir.clone());
        Place::at(test.workspace("empty-window"), Some(set))
    };
    let own = || Place::at(folder.clone(), Some(Selection::default()));
    let list = |place: Place| {
        let args = ["--list-extensions", "--show-versions"];
        test.run_at(place, &args).0.trim_end().replace('\n', " ")
    };
    assert_eq!(list(profile()), "");
    assert_eq!(list(own()), "");
    test.good(&["--install-extension", "a.all@1.0.0"]);
    for place in [profile(), own()] {
        let (_, err, code) = test.run_at(place, &["--install-extension", "a.own"]);
        assert_eq!((&*err, code), ("", 0));
    }
    for place in [profile(), own()] {
        assert_eq!(list(place), "a.all@1.0.0 a.own@1.0.0");
    }
    assert_eq!(test.list(), "a.all@1.0.0");
    // The choice of one version goes along.
    assert!(channels::read(&folder)?.pinned("a.all") && channels::read(&dir)?.pinned("a.all"));

    // An update of an extension that all have is for all.
    test.registry
        .add("a.all", "1.1.0", json!({"extensionDependencies":["a.new"]}));
    test.registry.add("a.new", "1.0.0", json!({}));
    let update = ["--install-extension", "a.all", "--force"];
    assert_eq!(test.run_at(profile(), &update).2, 0);
    assert_eq!(test.list(), "a.all@1.1.0 a.new@1.0.0");
    let all = "a.all@1.1.0 a.new@1.0.0 a.own@1.0.0";
    assert_eq!(list(own()), all);
    assert!(!channels::read(&folder)?.pinned("a.all"));
    // It arrived without an installation in this folder, which is fine.
    test.registry.add("a.all", "1.2.0", json!({}));
    let (_, err, code) = test.run_at(own(), &["--update-extensions"]);
    assert_eq!((&*err, code), ("", 0));
    assert_eq!(test.list(), "a.all@1.2.0 a.new@1.0.0");

    // The folder keeps nothing that it only had from all.
    enablement::change(&folder, &Default::default(), "a.own", false)?;
    let args = [
        "--uninstall-extension",
        "a.own",
        "--uninstall-extension",
        "a.all",
    ];
    assert_eq!(test.run_at(own(), &args).2, 0);
    assert!(enablement::read(&folder)?.is_empty());
    assert_eq!(test.list(), "a.new@1.0.0");
    // This one had come with the update, so the profile has it anyway.
    test.good(&["--uninstall-extension", "a.new"]);
    assert_eq!(list(profile()), "a.new@1.0.0 a.own@1.0.0");
    assert_eq!(list(own()), "");
    assert!(everywhere::ids(&folder)?.is_empty());
    Ok(())
}

#[test]
fn only_these_options_need_no_window() {
    let run = |args: &str| {
        let args: Vec<_> = args.split(' ').map(OsString::from).collect();
        let (mut out, mut err) = (vec![], vec![]);
        run_with(&args, &Fake::default(), &mut out, &mut err)
    };
    for start in [
        ". file --goto",
        "-- --list-extensions",
        "--help --list-extensions",
        "--version --install-extension a.b",
        "--smoke-test",
    ] {
        assert_eq!(run(start), None, "{start}");
    }
}

#[test]
fn a_package_for_all_replaces_the_own_one_of_a_folder() -> Result<()> {
    let test = Test::new();
    let folder = test.workspace("folder");
    let own = || Place::at(folder.clone(), Some(Selection::default()));
    let run = |place: Place, args: &[&str]| {
        let (out, err, code) = test.run_at(place, args);
        assert_eq!((&*err, code), ("", 0), "{args:?}: {out}");
        out
    };
    test.registry.add("a.tool", "1.0.0", json!({}));
    run(own(), &["--install-extension", "a.tool"]);
    test.registry.add("a.tool", "2.0.0", json!({}));
    test.good(&["--install-extension", "a.tool"]);
    test.registry.add("a.tool", "3.0.0", json!({}));
    let out = run(own(), &["--update-extensions"]);
    assert!(out.ends_with("Extension 'a.tool' v3.0.0 was successfully updated.\n"));
    assert_eq!(test.list(), "a.tool@3.0.0");
    // After the one for all is gone, the folder still has its own.
    test.good(&["--uninstall-extension", "a.tool"]);
    let out = run(own(), &["--list-extensions", "--show-versions"]);
    assert_eq!(out, "a.tool@3.0.0\n");
    Ok(())
}

#[test]
fn an_approved_profile_only_changes_in_a_window() -> Result<()> {
    let test = Test::new();
    let file = test.file("tool.vsix", &manifest("a.tool", "1.0.0", json!({})));
    let folder = test.workspace("folder");
    let source = Source::Create {
        name: "Shared".to_owned(),
        copy: false,
    };
    let mut review = Review::prepare(&folder, &Selection::default(), source)?;
    review.publish(&folder)?;
    let place = Place::at(folder, Some(review.next));
    let (_, err, code) = test.run_at(place, &["--install-extension", &file]);
    assert_eq!(code, 1);
    assert!(
        err.starts_with("This folder uses the extension profile 'Shared'."),
        "{err}"
    );
    Ok(())
}
