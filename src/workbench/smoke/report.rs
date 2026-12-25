//! Report Issue: the form, its whole text, and that nothing leaves the
//! computer before a click. No browser opens here.
use super::*;
use crate::{
    installed,
    workbench::developer::{
        hunt,
        report::{self, Class, Part},
        tool::Kind,
    },
};
use gpui::AsyncApp;

const QUESTION: &str = "Copy the report and open the page?";

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let dir = installed::for_workspace(root).unwrap();
    let ask = r"
const { commands } = require('vscode');
exports.activate = context => context.subscriptions.push(commands.registerCommand('one.report', () =>
  commands.executeCommand('workbench.action.openIssueReporter', {
    extensionId: 'local.one', issueTitle: 'Lines are red', issueBody: 'I opened a file with lines.', data: 'color: red',
  })));
";
    for (name, code, place) in [
        (
            "one",
            ask,
            json!({"bugs":{"url":"https://github.com/local/one/issues"}}),
        ),
        (
            "two",
            "exports.activate = () => {};",
            json!({"repository":"https://code.example.org/two"}),
        ),
        ("three", "exports.activate = () => {};", json!({})),
    ] {
        let mut manifest = json!({
            "publisher":"local", "name":name, "displayName":format!("Local {name}"),
            "version":"1.2.0", "engines":{"vscode":"*"}, "main":"./main.cjs",
            "activationEvents":["*"]
        });
        for (key, value) in place.as_object().unwrap() {
            manifest[key] = value.clone();
        }
        let file = root.with_file_name(format!("{name}.vsix"));
        let mut zip = ZipWriter::new(fs::File::create(&file).unwrap());
        let options = SimpleFileOptions::default();
        zip.start_file("extension/package.json", options).unwrap();
        zip.write_all(&serde_json::to_vec(&manifest).unwrap())
            .unwrap();
        zip.start_file("extension/main.cjs", options).unwrap();
        zip.write_all(code.as_bytes()).unwrap();
        zip.finish().unwrap();
        installed::stage(&file, &dir).unwrap().install().unwrap();
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.developer.report.as_ref().unwrap().text(cx)
        })
    };
    let opened = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.developer.report.as_ref().unwrap().opened.clone()
        })
    };
    let open_page = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_report_page(w, cx))
            .unwrap();
        draw(cx, "");
    };
    let class = |cx: &mut AsyncApp, class: Class| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.set_report_class(class, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let toggle = |cx: &mut AsyncApp, part: Part| {
        view.update(cx, |app, cx| app.toggle_report_part(part, cx));
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, title: &'static str, words: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let form = app.developer.report.as_ref().unwrap();
                let (first, second) = (form.title.clone(), form.words.clone());
                first.update(cx, |input, cx| input.set_value(title, w, cx));
                second.update(cx, |input, cx| input.set_value(words, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let copied = |cx: &mut AsyncApp| {
        let item = cx.update(|cx| clipboard::get(cx));
        item.and_then(|item| item.text()).unwrap_or_default()
    };

    cx.update(answers::install);
    view.update(cx, |app, cx| {
        let place = "issueReporter.wizard.openLocation";
        app.write_preference(false, place, json!("editor"), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("local.one")
        && app.is_loaded("local.two")
        && app.is_loaded("local.three"));
    view.update(cx, |app, _| {
        let home = std::env::home_dir().unwrap();
        // Enough lines for a report that no address can hold.
        for ix in 0..150 {
            let file = home.join(format!("some notes {ix} and more.txt"));
            app.log(format!("Read {}", file.display()));
        }
    });
    run(cx, report::OPEN);
    wait_for!(|app: &Workbench, cx: &App| {
        let text = app.developer.report.as_ref().unwrap().text(cx);
        text.contains("VS Code API version: 1.")
    });
    // The first field is ready to type in.
    let title = view.read_with(cx, |app, _| {
        app.developer.report.as_ref().unwrap().title.clone()
    });
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            assert!(title.focus_handle(cx).is_focused(w));
        })
        .unwrap();
    let first = text(cx);
    for part in [
        "Type: <b>Bug</b>",
        "|Memory (System)|",
        "Local one|local.one|local|1.2.0",
    ] {
        assert!(first.contains(part), "{part}: {first}");
    }
    let count = view.read_with(cx, |app, _| app.extensions.len());
    assert!(first.contains(&format!("Extensions ({count})")), "{first}");
    assert!(!first.contains("<summary>Log</summary>"));

    // Missing words are named, and nothing opens.
    open_page(cx);
    assert_eq!(opened(cx), None);
    view.read_with(cx, |app, cx| {
        let form = app.developer.report.as_ref().unwrap();
        assert!(form.tried);
        assert_eq!(
            form.missing(cx),
            [
                Some("A title is required."),
                Some("A description is required.")
            ]
        );
    });
    draw(cx, "report-missing");
    write(
        cx,
        "Colors & lines",
        "I opened a file. Its lines are red + blue.",
    );
    draw(cx, "report");

    // The log is there on request, without the name of the home folder.
    toggle(cx, Part::Log);
    let with_log = text(cx);
    assert!(with_log.contains("<summary>Log</summary>"));
    let home = std::env::home_dir().unwrap();
    assert!(!with_log.contains(&*home.to_string_lossy()), "{with_log}");
    assert!(with_log.contains("some notes 149 and"));
    assert!(!with_log.contains("some notes 49 and"), "The last 100 only");

    // A long report goes through the clipboard, after a question.
    class(cx, Class::Slow);
    wait_for!(|app: &Workbench, cx: &App| {
        let text = app.developer.report.as_ref().unwrap().text(cx);
        text.contains("extension-host") && text.contains("File types: ")
    });
    draw(cx, "report-slow");
    let whole = text(cx);
    assert!(copied(cx).is_empty());
    for button in ["Cancel", "Copy and Open Page"] {
        assert_eq!(opened(cx), None);
        cx.update(|cx| answers::expect(cx, QUESTION, button));
        open_page(cx);
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
    wait_for!(|app: &Workbench, _: &App| app.developer.report.as_ref().unwrap().opened.is_some());
    let address = opened(cx).unwrap();
    assert!(
        address.starts_with(
            "https://github.com/CGQAQ/vscode-gpui/issues/new?title=Colors+%26+lines&body=We+have"
        ),
        "{address}"
    );
    assert_eq!(copied(cx), whole);

    // A short one is in the address.
    class(cx, Class::Feature);
    open_page(cx);
    let address = opened(cx).unwrap();
    assert!(address.contains("Feature+Request"), "{address}");
    assert!(address.contains("red+%2B+blue"), "{address}");
    view.update(cx, |app, cx| app.copy_report(cx));
    let short = text(cx);
    assert_eq!(copied(cx), short);
    assert!(!short.contains("<details>"));

    // The form stays while its tab is closed.
    run(cx, "close");
    assert!(view.read_with(cx, |app, _| app.tool_page(Kind::Report).is_none()));
    run(cx, report::SLOW);
    view.read_with(cx, |app, cx| {
        let form = app.developer.report.as_ref().unwrap();
        assert!(form.class == Class::Slow);
        assert_eq!(form.title.read(cx).value(), "Colors & lines");
    });

    // An extension fills in a report about itself, if the user lets it.
    let replace = "Replace the report that you have begun?";
    for button in ["Cancel", "Replace"] {
        view.read_with(cx, |app, cx| {
            let form = app.developer.report.as_ref().unwrap();
            assert_eq!(form.title.read(cx).value(), "Colors & lines");
        });
        cx.update(|cx| answers::expect(cx, replace, button));
        view.read_with(cx, |app, _| app.execute("one.report"));
        wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
    wait_for!(
        |app: &Workbench, _: &App| app.developer.report.as_ref().unwrap().subject() == "Local one"
    );
    class(cx, Class::Bug);
    wait_for!(|app: &Workbench, cx: &App| {
        let text = app.developer.report.as_ref().unwrap().text(cx);
        text.contains("VS Code API version: 1.")
    });
    draw(cx, "report-extension");
    let own = text(cx);
    for part in [
        "I opened a file with lines.",
        "Extension version: 1.2.0",
        "<summary>Extension Data</summary>\n\n```\ncolor: red\n```",
    ] {
        assert!(own.contains(part), "{part}: {own}");
    }
    assert!(!own.contains("local.two"));
    assert!(!own.contains("<summary>Log</summary>"), "Off again");

    // The list of extensions, with one whose page can't be filled in and one
    // without a page.
    let choose = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.pick_report_target(w, cx))
            .unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.query
                    .update(cx, |input, cx| input.replace_all(query, w, cx));
            })
            .unwrap();
        draw(cx, "");
        key(cx, "enter");
        draw(cx, "");
    };
    choose(cx, "Local two");
    cx.update(|cx| answers::expect(cx, QUESTION, "Copy and Open Page"));
    open_page(cx);
    wait_for!(|app: &Workbench, _: &App| {
        let form = app.developer.report.as_ref().unwrap();
        form.opened.as_deref() == Some("https://code.example.org/two")
    });
    assert_eq!(copied(cx), text(cx));
    assert!(
        !copied(cx).contains("color: red"),
        "That was for another one"
    );
    choose(cx, "Local three");
    view.read_with(cx, |app, _| {
        let form = app.developer.report.as_ref().unwrap();
        assert_eq!((form.subject(), form.address()), ("Local three", None));
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.clear_report(w, cx))
        .unwrap();
    view.read_with(cx, |app, cx| {
        let form = app.developer.report.as_ref().unwrap();
        assert_eq!(form.subject(), "Code GPUI");
        assert!(form.title.read(cx).value().is_empty() && form.opened.is_none());
    });

    // A search that ends at Code GPUI leads here. The extensions are back in
    // the text when they are on again.
    run(cx, "close");
    let ready =
        |app: &Workbench, _: &App| app.extensions.len() + app.gallery.inactive.len() == count;
    let title = "Troubleshoot Issue";
    cx.update(|cx| answers::expect(cx, title, title));
    run(cx, hunt::TROUBLE);
    wait_for!(|app: &Workbench, _: &App| app.developer.is_troubleshooting());
    cx.update(|cx| answers::expect(cx, title, "Report Issue…"));
    for plain in [false, true] {
        wait_for!(ready);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert_eq!(app.developer.is_plain(), plain);
                app.answer_tool_card("hunt-bad", w, cx);
            })
            .unwrap();
        draw(cx, "");
    }
    wait_for!(|app: &Workbench, cx: &App| {
        let text = app.developer.report.as_ref().unwrap().text(cx);
        app.tool_page(Kind::Report).is_some()
            && !app.developer.is_hunting()
            && text.contains("Local one|local.one|local|1.2.0")
            && text.contains("VS Code API version: 1.")
    });
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified the issue report with all its text, its questions, reports about extensions, and that nothing opens or is copied before a click."
    );
}
