//! Settings that the page once left to the file.
mod look;
mod tasks;
mod written;
use super::*;
use crate::workbench::file_commands::Shell;
use collection::{choice_schema, exclude_schema, switch_schema, text_schema};
use host::{Preference, PreferenceCollection};

/// Encodings that can be told from the bytes of a file.
const ENCODINGS: [&str; 22] = [
    "utf8",
    "utf16le",
    "utf16be",
    "windows1252",
    "windows1250",
    "iso88592",
    "windows1251",
    "cp866",
    "cp1125",
    "iso88595",
    "koi8r",
    "windows1253",
    "iso88597",
    "windows1255",
    "iso88598",
    "gbk",
    "gb18030",
    "cp950",
    "shiftjis",
    "eucjp",
    "euckr",
    "gb2312",
];

/// Kinds of editors that can lock their group, and those that do.
const LOCKING: [(&str, bool); 3] = [
    ("terminalEditor", true),
    ("mainThreadWebview-simpleBrowser.view", true),
    ("mainThreadWebview-browserPreview", true),
];

fn row(key: &str, title: &str, help: &str, default: Value) -> Preference {
    let scope = match key.split('.').next() {
        Some("editor") => "language-overridable",
        _ if key == "http.useLocalProxyConfiguration" => "machine",
        Some("http") => "application",
        _ if key == Shell::SETTING => "application",
        _ => "window",
    };
    Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "native".into(),
        scope: scope.into(),
        default,
        ..Default::default()
    }
}

fn switch(key: &str, title: &str, help: &str, on: bool) -> Preference {
    Preference {
        choices: vec![json!(on), json!(!on)],
        ..row(key, title, help, json!(on))
    }
}

/// One of several values with what each of them does. The first one is usual.
fn choice(key: &str, title: &str, help: &str, values: &[(Value, &str)]) -> Preference {
    Preference {
        choices: values.iter().map(|(value, _)| value.clone()).collect(),
        descriptions: values.iter().map(|(_, note)| (*note).into()).collect(),
        ..row(key, title, help, values[0].0.clone())
    }
}

fn words(key: &str, title: &str, help: &str, default: &str) -> Preference {
    Preference {
        kind: "string".into(),
        ..row(key, title, help, json!(default))
    }
}

fn number(
    key: &str,
    title: &str,
    help: &str,
    default: i64,
    (least, most): (f64, f64),
) -> Preference {
    Preference {
        kind: "integer".into(),
        minimum: Some(least),
        maximum: Some(most),
        ..row(key, title, help, json!(default))
    }
}

fn table(
    key: &str,
    title: &str,
    help: &str,
    default: Value,
    shape: Box<PreferenceCollection>,
) -> Preference {
    Preference {
        kind: if default.is_array() {
            "array"
        } else {
            "object"
        }
        .into(),
        collection: Some(shape),
        ..row(key, title, help, default)
    }
}

/// A value that only the file can show whole.
fn file(key: &str, title: &str, help: &str, default: Value) -> Preference {
    Preference {
        kind: "json".into(),
        ..row(key, title, help, default)
    }
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    editor()
        .into_iter()
        .chain(files())
        .chain(network())
        .chain(parts())
        .chain(tasks::rows())
        .chain(look::rows())
        .chain(written::rows())
        .chain(cfg!(windows).then(alt_gr))
}

fn editor() -> Vec<Preference> {
    let mut old = switch(
        "editor.renameOnType",
        "Editor · Rename On Type",
        "Use `editor.linkedEditing` instead.",
        false,
    );
    old.deprecated = true;
    vec![
        switch(
            "editor.folding",
            "Editor · Folding",
            "Offer to fold parts of a file.",
            true,
        ),
        choice(
            "editor.foldingStrategy",
            "Editor · Folding Strategy",
            "How the parts to fold are found.",
            &[
                (
                    json!("auto"),
                    "Ask the extension for the language, and go by the indentation without one.",
                ),
                (json!("indentation"), "Always go by the indentation."),
            ],
        ),
        number(
            "editor.foldingMaximumRegions",
            "Editor · Folding Maximum Regions",
            "The most parts of a file that can be folded. A large number can make the editor slow in files with many of them.",
            5000,
            (10., 65_000.),
        ),
        choice(
            "editor.indentSize",
            "Editor · Indent Size",
            "How many columns one level of indentation has. The content of a file decides about it while `editor.detectIndentation` is on.",
            &[
                (json!("tabSize"), "As many as `editor.tabSize` says."),
                (json!(2), ""),
                (json!(3), ""),
                (json!(4), ""),
                (json!(8), ""),
            ],
        ),
        file(
            "editor.language.brackets",
            "Editor · Language: Brackets",
            "The pairs of brackets of a language, such as [[\"{\", \"}\"], [\"(\", \")\"]]. Without this the language decides.",
            Value::Null,
        ),
        file(
            "editor.language.colorizedBracketPairs",
            "Editor · Language: Colorized Bracket Pairs",
            "The pairs of brackets that have a color while `editor.bracketPairColorization.enabled` is on. Without this the language decides.",
            Value::Null,
        ),
        choice(
            "editor.occurrencesHighlight",
            "Editor · Occurrences Highlight",
            "Mark all places with the name at the cursor.",
            &[
                (json!("singleFile"), "Only in the same file."),
                (
                    json!("multiFile"),
                    "In all files that can be seen, if the extension for the language can do that.",
                ),
                (json!("off"), "Nowhere."),
            ],
        ),
        words(
            minimap::headers::MARK,
            "Editor · Minimap Mark Section Header Regex",
            "What a mark in a comment looks like. The group label is its name, the group separator draws a line above it.",
            minimap::headers::USUAL_MARK,
        ),
        number(
            "editor.occurrencesHighlightDelay",
            "Editor · Occurrences Highlight Delay",
            "How many milliseconds the cursor rests before the places are marked.",
            0,
            (0., 2000.),
        ),
        switch(
            "editor.occurrencesHighlightFromAllProviders",
            "Editor · Occurrences Highlight From All Providers",
            "Show the places of all extensions for the language together, not only those of the first one that finds some.",
            false,
        ),
        old,
        choice(
            "editor.semanticHighlighting.enabled",
            "Editor · Semantic Highlighting: Enabled",
            "Let extensions for languages color names more precisely.",
            &[
                (json!("configuredByTheme"), "The color theme decides."),
                (json!(true), "With all color themes."),
                (json!(false), "With no color theme."),
            ],
        ),
        words(
            "editor.wordSeparators",
            "Editor · Word Separators",
            "Characters that end a word when you move by words or select one.",
            cursor_motion::words::DEFAULT_SEPARATORS,
        ),
    ]
}

fn files() -> Vec<Preference> {
    let mut encodings = text_schema();
    encodings.unique = true;
    if let Some(entry) = &mut encodings.entry {
        entry.choices = ENCODINGS.map(Value::from).to_vec();
    }
    let mut guess = switch(
        "files.autoGuessEncoding",
        "Files · Auto Guess Encoding",
        "Guess the encoding of a file when it opens. Texts of one page or less are often guessed wrong.",
        false,
    );
    let mut candidates = table(
        "files.candidateGuessEncodings",
        "Files · Candidate Guess Encodings",
        "The encodings to choose from while `files.autoGuessEncoding` is on. An empty list allows all of them.",
        json!([]),
        encodings,
    );
    for item in [&mut guess, &mut candidates] {
        item.scope = "language-overridable".into();
    }
    vec![
        table(
            "files.associations",
            "Files · Associations",
            "Languages for files by their name, such as *.extension and html. A pattern with a slash is about the whole path. These come before the languages that extensions name.",
            json!({}),
            text_schema(),
        ),
        guess,
        candidates,
        words(
            "files.defaultLanguage",
            "Files · Default Language",
            "The ID of the language for new files. ${activeEditorLanguage} takes that of the editor in front.",
            "",
        ),
    ]
}

fn network() -> Vec<Preference> {
    let mut all = vec![
        words(
            "http.proxy",
            "HTTP · Proxy",
            "The address of the proxy for extensions, with http, https, socks, socks4 or socks5 in front. Without one, the environment variables http_proxy and https_proxy decide.",
            "",
        ),
        table(
            "http.noProxy",
            "HTTP · No Proxy",
            "Names of servers that extensions reach without the proxy.",
            json!([]),
            text_schema(),
        ),
        choice(
            "http.proxySupport",
            "HTTP · Proxy Support",
            "Whether extensions use the proxy.",
            &[
                (
                    json!("override"),
                    "Extensions use it, also if they ask for something else.",
                ),
                (
                    json!("fallback"),
                    "Extensions use it. What they ask for counts if there is no proxy.",
                ),
                (
                    json!("on"),
                    "Extensions use it if they ask for nothing else.",
                ),
                (json!("off"), "Extensions don't use it."),
            ],
        ),
        switch(
            "http.proxyStrictSSL",
            "HTTP · Proxy Strict SSL",
            "Check the certificate of the proxy.",
            true,
        ),
        file(
            "http.proxyAuthorization",
            "HTTP · Proxy Authorization",
            "The Proxy-Authorization header of every request to the proxy.",
            Value::Null,
        ),
        words(
            "http.proxyKerberosServicePrincipal",
            "HTTP · Proxy Kerberos Service Principal",
            "The name of the service for Kerberos, if it is not made of the name of the proxy.",
            "",
        ),
        switch(
            "http.useLocalProxyConfiguration",
            "HTTP · Use Local Proxy Configuration",
            "Extensions on another computer use the proxy settings of this one. Without it, the settings of the other computer can have a proxy of their own.",
            true,
        ),
        switch(
            "http.systemCertificates",
            "HTTP · System Certificates",
            "Also trust the certificates of the system. Restart extensions after a change.",
            true,
        ),
        switch(
            "http.systemCertificatesNode",
            "HTTP · System Certificates Node",
            "Let Node.js load the certificates of the system. Restart extensions after a change.",
            true,
        ),
        switch(
            "http.experimental.systemCertificatesV2",
            "HTTP · Experimental: System Certificates V2",
            "Load the certificates of the system in a newer way.",
            false,
        ),
        switch(
            "http.fetchAdditionalSupport",
            "HTTP · Fetch Additional Support",
            "Use the proxy and the certificates of the system for fetch too.",
            true,
        ),
        switch(
            "http.webSocketAdditionalSupport",
            "HTTP · Web Socket Additional Support",
            "Use the proxy and the certificates of the system for web sockets too.",
            true,
        ),
        number(
            "http.experimental.networkInterfaceCheckInterval",
            "HTTP · Experimental: Network Interface Check Interval",
            "How many seconds pass between looks for another network, which can need another proxy. With -1 there are none.",
            300,
            (-1., f64::from(i32::MAX)),
        ),
    ];
    for item in &mut all {
        if item.key.contains("experimental") || item.key == "http.systemCertificatesNode" {
            item.tags = vec!["experimental".into()];
        }
    }
    all
}

fn alt_gr() -> Preference {
    Preference {
        scope: "application".into(),
        ..switch(
            menus::ALT_GR,
            "Keyboard · Map Alt Gr To Ctrl+Alt",
            "Shortcuts with Ctrl+Alt also work with AltGr. A key that has none types its character as before.",
            false,
        )
    }
}

fn parts() -> Vec<Preference> {
    let ports = {
        let mut shape = choice_schema(
            &["onAutoForward"],
            &["notify", "openBrowser", "openPreview", "silent", "ignore"],
        );
        shape.fields.extend(text_schema().entry.map(|mut field| {
            field.key = "label".into();
            field
        }));
        shape
            .fields
            .extend(choice_schema(&["protocol"], &["http", "https"]).fields);
        shape
    };
    let names: Vec<_> = LOCKING.iter().map(|(name, _)| *name).collect();
    let locking: serde_json::Map<_, _> = LOCKING
        .iter()
        .map(|(name, on)| ((*name).to_owned(), json!(on)))
        .collect();
    let mut locks = switch_schema(&names);
    // Extensions have more kinds.
    locks.entry = collection::exclude_schema().entry;
    let mut share = switch(
        "workbench.experimental.share.enabled",
        "Workbench · Experimental: Share",
        "Offer to share a place in a file if an extension can do that.",
        false,
    );
    share.tags = vec!["experimental".into()];
    vec![
        choice(
            "notebook.showCellStatusBar",
            "Notebook · Show Cell Status Bar",
            "Show how the last run of a cell went, and what extensions add to that.",
            &[
                (json!("visible"), "Always."),
                (json!("visibleAfterExecute"), "During a run and after it."),
                (json!("hidden"), "Never."),
            ],
        ),
        table(
            "remote.defaultExtensionsIfInstalledLocally",
            "Remote · Default Extensions If Installed Locally",
            "IDs of extensions that you want on every computer you connect to. If one is installed here and missing there, the window offers to install it.",
            json!([]),
            text_schema(),
        ),
        switch(
            "remote.autoForwardPorts",
            "Remote · Auto Forward Ports",
            "Forward the ports that programs of another computer open while its folder is in this window.",
            true,
        ),
        number(
            "remote.autoForwardPortsFallback",
            "Remote · Auto Forward Ports Fallback",
            "After so many forwarded ports, new programs count no more, and only what terminals print does. With 0, this never happens.",
            20,
            (0., 65535.),
        ),
        choice(
            "remote.autoForwardPortsSource",
            "Remote · Auto Forward Ports Source",
            "How the window finds the ports. The other computer can only look for programs if it runs Linux. Others always have `output`.",
            &[
                (
                    json!("process"),
                    "Look for programs that listen on a port. When one ends, its port isn't forwarded any more.",
                ),
                (
                    json!("output"),
                    "Look for addresses that programs print in a terminal.",
                ),
                (
                    json!("hybrid"),
                    "Look for addresses in terminals, and stop when the program ends.",
                ),
            ],
        ),
        switch(
            "remote.forwardOnOpen",
            "Remote · Forward On Open",
            "Forward the port of a link such as http://localhost:3000 when you open it in a terminal of another computer.",
            true,
        ),
        choice(
            "remote.localPortHost",
            "Remote · Local Port Host",
            "Who can reach the forwarded ports of another computer.",
            &[
                (json!("localhost"), "Only this computer."),
                (
                    json!("allInterfaces"),
                    "All computers that can reach this one.",
                ),
            ],
        ),
        switch(
            "remote.restoreForwardedPorts",
            "Remote · Restore Forwarded Ports",
            "Forward the ports of the last time again when you open a folder of another computer.",
            true,
        ),
        file(
            "remote.portsAttributes",
            "Remote · Ports Attributes",
            "The label, the protocol and the action for ports in the Ports view. The name of an entry is a port, a range such as 40000-55000, or a host with a port.",
            json!({"443": {"protocol": "https"}, "8443": {"protocol": "https"}}),
        ),
        table(
            "remote.otherPortsAttributes",
            "Remote · Other Ports Attributes",
            "The same for all ports without an entry in `remote.portsAttributes`.",
            json!({}),
            ports,
        ),
        switch(
            "search.followSymlinks",
            "Search · Follow Symlinks",
            "Look behind links to folders when an extension searches. The Search view does not.",
            true,
        ),
        words(
            "breadcrumbs.symbolPathSeparator",
            "Breadcrumbs · Symbol Path Separator",
            "The text between symbols that Copy Breadcrumbs Path puts on the clipboard.",
            ".",
        ),
        table(
            "workbench.editor.hiddenEditorTypes",
            "Workbench · Hidden Editor Types",
            "Leave editors out of the list beside the breadcrumbs, by their IDs. The one in use stays.",
            json!([]),
            text_schema(),
        ),
        words(
            Shell::SETTING,
            if cfg!(windows) {
                "Terminal · External: Windows Exec"
            } else if cfg!(target_os = "macos") {
                "Terminal · External: Osx Exec"
            } else {
                "Terminal · External: Linux Exec"
            },
            "The terminal of the system to open. Without a name it is the usual one.",
            "",
        ),
        number(
            "terminal.integrated.localEchoLatencyThreshold",
            "Terminal · Local Echo Latency Threshold",
            "How many milliseconds a program must take to answer a key before Local Echo helps. With 0 it always does, and with -1 never.",
            30,
            (-1., 60_000.),
        ),
        switch(
            "terminal.integrated.drawBoldTextInBrightColors",
            "Terminal · Draw Bold Text In Bright Colors",
            "Use the bright variant of an ANSI color for bold text.",
            true,
        ),
        words(
            "terminal.integrated.fontLigatures.featureSettings",
            "Terminal · Font Ligatures: Feature Settings",
            "The features of the font while `terminal.integrated.fontLigatures.enabled` is on, as in CSS.",
            "\"calt\" on",
        ),
        switch(
            "timeline.pageOnScroll",
            "Timeline · Page On Scroll",
            "Load more entries when you reach the end of the Timeline view.",
            true,
        ),
        number(
            "timeline.pageSize",
            "Timeline · Page Size",
            "How many entries of each source the Timeline view loads at once. With null, it is as many as fit into the view.",
            50,
            (1., 2000.),
        ),
        table(
            "workbench.editor.autoLockGroups",
            "Workbench · Editor: Auto Lock Groups",
            "Kinds of editors that lock their group if they are the first in it and there are several groups. Other files then open elsewhere.",
            locking.into(),
            locks,
        ),
        table(
            "workbench.editor.customLabels.patterns",
            "Workbench · Editor: Custom Labels Patterns",
            "Names of your own for tabs, such as **/static/folder/*.html and ${filename} - ${dirname} (${extname}).",
            json!({}),
            text_schema(),
        ),
        share,
        table(
            "workbench.externalUriOpeners",
            "Workbench · External Uri Openers",
            "What opens a web address, such as *.github.com and simpleBrowser.open. An entry with default uses the browser of the system.",
            json!({}),
            text_schema(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_can_be_edited_and_is_listed_once() {
        let rows: Vec<_> = preferences().collect();
        let all: Vec<_> = view::preferences::native().map(|item| item.key).collect();
        for item in &rows {
            assert_eq!(
                all.iter().filter(|key| **key == item.key).count(),
                1,
                "{}",
                item.key
            );
            assert!(
                !item.help.is_empty() && (item.title.contains(" · ") || item.key == "launch"),
                "{}",
                item.key
            );
            match item.kind.as_str() {
                "native" => assert!(item.choices.contains(&item.default), "{}", item.key),
                "array" | "object" => assert!(item.collection.is_some(), "{}", item.key),
                "integer" => {
                    let default = item.default.as_f64().unwrap();
                    assert!(item.minimum.unwrap() <= default && default <= item.maximum.unwrap());
                }
                kind => assert!(matches!(kind, "string" | "json"), "{}", item.key),
            }
        }
        // Another system has its own terminal.
        let external = rows
            .iter()
            .filter(|item| item.key.starts_with("terminal.external."));
        assert_eq!(external.count(), 1);
        assert!(
            rows.iter()
                .filter(|item| item.deprecated)
                .all(|item| item.help.contains("instead"))
        );
    }
}
