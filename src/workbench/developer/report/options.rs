//! What the settings say about the form for a report. A workspace has no say:
//! it must not choose where reports go.
use super::*;
use placement::Placement;

/// More repositories for reports about the app.
pub(super) const PLACES: &str = "issueReporter.additionalRepositories";
const LAYOUT: &str = "issueReporter.wizard.layout";
const SCAN: &str = "issueReporter.wizard.fullWorkspaceScan";
const PLACE: &str = "issueReporter.wizard.openLocation";
/// Its size in a window of its own.
const SIZE: [f32; 2] = [800., 900.];
/// So many files are counted when it should not be all of them.
const SOME: usize = 20_000;

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = host::Preference> {
    let row = |key: &str, title: &str, help: &str, kind: &str, default: Value| host::Preference {
        key: key.into(),
        title: format!("Issue Reporter · {title}"),
        help: help.into(),
        kind: kind.into(),
        scope: "application".into(),
        default,
        ..Default::default()
    };
    let places = host::Preference {
        collection: Some(Box::new(host::PreferenceCollection {
            entry: Some(host::Preference {
                kind: "string".into(),
                ..Default::default()
            }),
            unique: true,
            ..Default::default()
        })),
        ..row(
            PLACES,
            "Additional Repositories",
            "More repositories on GitHub that can get a report about Code GPUI, each as owner/repo. You choose one in the form. GitHub decides who can open them.",
            "array",
            json!([]),
        )
    };
    let layout = host::Preference {
        choices: ["detailed", "simple"].map(Value::from).into(),
        ..row(
            LAYOUT,
            "Wizard: Layout",
            "How the form for a report asks. Detailed: for the kind, the target, a title, a description and each part of the facts. Simple: for a description, with a screenshot of the window as it was. The title comes from the description if you leave it empty, and the facts are one choice. A report that you have begun keeps its layout.",
            "native",
            json!("detailed"),
        )
    };
    let scan = row(
        SCAN,
        "Wizard: Full Workspace Scan",
        "Count all files of the workspace for a report about performance. Turn this off to stop at 20,000 files.",
        "boolean",
        json!(true),
    );
    let place = host::Preference {
        choices: ["window", "editor"].map(Value::from).into(),
        ..row(
            PLACE,
            "Wizard: Open Location",
            "Where a new report opens: in a window of its own, or in a tab like an editor. One that is open already stays where it is.",
            "native",
            json!("window"),
        )
    };
    [places, layout, place, scan].into_iter()
}

/// The name of a repository on GitHub, with its owner.
fn is_repository(text: &str) -> bool {
    let Some((owner, name)) = text.split_once('/') else {
        return false;
    };
    let plain = |c: char| c.is_ascii_alphanumeric();
    (1..=39).contains(&owner.len())
        && owner
            .split('-')
            .all(|part| !part.is_empty() && part.chars().all(plain))
        && (1..=100).contains(&name.len())
        && name.chars().all(|c| plain(c) || "_.-".contains(c))
        && !matches!(name, "." | "..")
}

/// Each repository once, or nothing if one of them is none.
fn repositories(value: &Value) -> Option<Vec<String>> {
    let mut places = Vec::<String>::new();
    for place in value.as_array()? {
        let place = place.as_str().filter(|place| is_repository(place))?;
        if !places.iter().any(|known| known.eq_ignore_ascii_case(place)) {
            places.push(place.to_owned());
        }
    }
    Some(places)
}

impl Workbench {
    fn report_option(&self, key: &str) -> &Value {
        &self.settings.user[key]
    }

    /// Brings the form to the front. A new one can get its own window.
    pub(super) fn place_report(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let is_new = !self.report_open();
        self.show_tool(tool::Kind::Report, w, cx);
        if is_new && self.report_option(PLACE) != "editor" {
            let look = auxiliary::Look {
                placement: Placement::in_corner(w, SIZE, cx),
                compact: true,
            };
            self.tabs_to_new_window(vec![self.active], look, w, cx);
        }
    }

    /// Whether new reports get the short form.
    pub(super) fn reports_are_simple(&self) -> bool {
        self.report_option(LAYOUT) == "simple"
    }

    /// How many files are counted.
    pub(super) fn report_files(&self) -> usize {
        match self.report_option(SCAN).as_bool() {
            Some(false) => SOME,
            _ => usize::MAX,
        }
    }

    pub(super) fn report_places(&mut self, cx: &mut Context<Self>) -> Vec<String> {
        let value = self.report_option(PLACES);
        if value.is_null() {
            return vec![];
        }
        repositories(value).unwrap_or_else(|| {
            let text = format!(
                "The {PLACES} setting must be an array of GitHub repositories in owner/repo format. Additional destinations were not loaded."
            );
            self.message("warn", text, cx);
            vec![]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_has_an_owner_and_a_name() {
        let long = format!("a/{}", "b".repeat(100));
        for text in ["a/b", "A-1/b_c.d-", "a/.github", &long] {
            assert!(is_repository(text), "{text}");
        }
        let long = [
            format!("a/{}", "b".repeat(101)),
            format!("{}/b", "a".repeat(40)),
        ];
        let wrong = [
            "",
            "a",
            "/b",
            "a/",
            "-a/b",
            "a-/b",
            "a--b/c",
            "a/b/c",
            "a/..",
            "a/.",
            "a_b/c",
            "a/b c",
            "a/b\n",
            "a/b?c",
            "https://github.com/a/b",
        ];
        for text in wrong.into_iter().chain(long.iter().map(String::as_str)) {
            assert!(!is_repository(text), "{text}");
        }
    }

    #[test]
    fn one_wrong_name_drops_the_whole_list() {
        let read = |value| repositories(&value);
        assert_eq!(
            read(json!(["a/b", "A/B", "c/d"])),
            Some(vec!["a/b".to_owned(), "c/d".to_owned()])
        );
        assert_eq!(read(json!([])), Some(vec![]));
        assert_eq!(read(json!(["a/b", "c"])), None);
        assert_eq!(read(json!(["a/b", 1])), None);
        assert_eq!(read(json!("a/b")), None);
    }
}
