//! The settings for the look with cards.
use super::*;
use crate::workbench::cards;

fn sizes() -> Box<PreferenceCollection> {
    let field = |(name, most): (&str, f64)| Preference {
        key: name.into(),
        kind: "integer".into(),
        minimum: Some(0.),
        maximum: Some(most),
        ..Default::default()
    };
    let all = [
        ("panels.cornerRadius", 8.),
        ("primarySideBar.cornerRadius", 8.),
        ("secondarySideBar.cornerRadius", 8.),
        ("activityBar.cornerRadius", 8.),
        ("toolsPanel.cornerRadius", 8.),
        ("editorArea.cornerRadius", 8.),
        ("panels.spacing", 16.),
    ];
    Box::new(PreferenceCollection {
        fields: all.map(field).into(),
        ..Default::default()
    })
}

pub(super) fn rows() -> Vec<Preference> {
    vec![
        switch(
            cards::MODERN,
            "Workbench · Modern UI",
            "Show the side bars, the panel and the editors as cards with round corners and gaps between them.",
            false,
        ),
        choice(
            cards::DENSITY,
            "Window · Density: Layout",
            "The room between the cards of `workbench.experimental.modernUI`.",
            &[
                (json!("default"), "Gaps between the cards"),
                (json!("compact"), "Only lines between them, for more room"),
            ],
        ),
        choice(
            cards::TABS,
            "Workbench · Modern UI: Editor Tab Style",
            "How the tabs of editors look with `workbench.experimental.modernUI`.",
            &[
                (
                    json!("connected"),
                    "The active tab goes over into its editor",
                ),
                (json!("pill"), "Each tab is a pill"),
            ],
        ),
        switch(
            cards::CAPITALS,
            "Workbench · Modern UI: Uppercase View Headers",
            "Write the titles of views and the names of the tabs of the panel in capitals with `workbench.experimental.modernUI`. Without that setting they always are in capitals.",
            false,
        ),
        table(
            cards::SIZES,
            "Workbench · Size Customizations",
            "The round corners and the gaps of cards, in pixels. `panels.cornerRadius` is for all of them, and the others are for one part.",
            json!({}),
            sizes(),
        ),
    ]
}
