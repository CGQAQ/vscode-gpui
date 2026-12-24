//! Read-only checks for keyboard shortcuts offered by a profile transfer.
use super::*;
use profile::supported;

const LIMIT: usize = 1024;
const LISTED: usize = 3;

// None marks a rule that could never run here. Otherwise describe other
// commands that share the same keys or a chord prefix.
pub(super) fn inspect(value: &Value, rows: &[Row], os: OperatingSystem) -> Option<String> {
    let rule = Rule::parse(value, os)?;
    let names = Keys::default();
    if !(rule.when.as_ref()).is_none_or(|when| supported(when, &names)) {
        return None;
    }
    if rule.remove {
        return Some(String::new());
    }
    let strokes = &rule.shortcut.strokes;
    let id = canonical(&rule.shortcut.binding.id);
    let mut overlaps: Vec<_> = rows
        .iter()
        .filter(|row| canonical(&row.id) != id && row.conflict(strokes).is_some())
        .collect();
    overlaps.sort_by_key(|row| row.strokes != *strokes);
    if overlaps.is_empty() {
        return Some(String::new());
    }
    let mut text = overlaps
        .iter()
        .take(LISTED)
        .map(|row| {
            let title: String = row.title.chars().take(48).collect();
            format!("{title} ({})", key_text(&row.strokes, os))
        })
        .collect::<Vec<_>>()
        .join(", ");
    if overlaps.len() > LISTED {
        text += &format!(" and {} more", overlaps.len() - LISTED);
    }
    Some(format!("Overlaps {text}"))
}

impl Workbench {
    pub(in crate::workbench) fn review_shortcuts(
        &self,
        request: u64,
        rules: &[Value],
        cx: &Context<Self>,
    ) {
        if rules.len() > LIMIT {
            return self.reply(request, false, Value::Null);
        }
        let os = cx.platform_info().os;
        let profile = (self.profiles.file(profiles::Part::Keys))
            .and_then(Profile::read)
            .ok();
        let rows = catalog(self, profile.as_ref(), os);
        let replies: Vec<_> = rules.iter().map(|rule| inspect(rule, &rows, os)).collect();
        self.reply(request, true, json!(replies));
    }
}
