//! Problems as text for the clipboard, in the shape that VS Code gives them.
use crate::host::{Problem, ProblemCode, RelatedPlace};
use serde::Serialize;
use serde_json::{Map, Value, json, ser::PrettyFormatter};
use std::path::Path;

/// The path of a `file:` address.
fn uri_path(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    match path.starts_with('/') {
        true => path,
        false => format!("/{path}"),
    }
}

fn link(target: &str) -> Value {
    let Ok(url) = url::Url::parse(target) else {
        return target.into();
    };
    let mut parts = json!({"$mid": 1, "path": url.path(), "scheme": url.scheme()});
    let host = url.host_str().map(|host| match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    });
    let rest = [
        ("authority", host),
        ("query", url.query().map(Into::into)),
        ("fragment", url.fragment().map(Into::into)),
    ];
    for (key, value) in rest {
        if let Some(value) = value {
            parts[key] = value.into();
        }
    }
    parts
}

fn code(code: &ProblemCode) -> Value {
    match &code.target {
        Some(target) => json!({"value": code.value, "target": link(target)}),
        None => code.value.clone().into(),
    }
}

fn place(entry: &mut Map<String, Value>, start: (usize, usize), end: (usize, usize)) {
    entry.insert("startLineNumber".into(), (start.0 + 1).into());
    entry.insert("startColumn".into(), (start.1 + 1).into());
    entry.insert("endLineNumber".into(), (end.0 + 1).into());
    entry.insert("endColumn".into(), (end.1 + 1).into());
}

fn related(item: &RelatedPlace) -> Value {
    let mut entry = Map::new();
    place(
        &mut entry,
        (item.line, item.character),
        (item.end_line, item.end_character),
    );
    entry.insert("message".into(), item.message.clone().into());
    let scheme = if item.local { "file" } else { "" };
    let resource = json!({"$mid": 1, "path": uri_path(&item.path), "scheme": scheme});
    entry.insert("resource".into(), resource);
    entry.into()
}

fn marker(problem: &Problem) -> Value {
    let severity = match problem.severity.as_str() {
        "error" => 8,
        "warn" => 4,
        "hint" => 1,
        _ => 2,
    };
    let mut entry = Map::new();
    entry.insert("resource".into(), uri_path(&problem.path).into());
    entry.insert("owner".into(), problem.owner.clone().into());
    if let Some(value) = &problem.code {
        entry.insert("code".into(), code(value));
    }
    entry.insert("severity".into(), severity.into());
    entry.insert("message".into(), problem.message.clone().into());
    if let Some(source) = &problem.source {
        entry.insert("source".into(), source.clone().into());
    }
    place(
        &mut entry,
        (problem.line, problem.character),
        (problem.end_line, problem.end_character),
    );
    if !problem.related.is_empty() {
        let places: Vec<_> = problem.related.iter().map(related).collect();
        entry.insert("relatedInformation".into(), places.into());
    }
    if let Some(version) = problem.model_version_id {
        entry.insert("modelVersionId".into(), version.into());
    }
    if !problem.tags.is_empty() {
        entry.insert("tags".into(), json!(problem.tags));
    }
    entry.into()
}

/// Everything that is known about the problems.
pub(super) fn details<'a>(problems: impl Iterator<Item = &'a Problem>) -> String {
    let entries = problems.map(|problem| {
        let mut text = Vec::new();
        let format = PrettyFormatter::with_indent(b"\t");
        let mut writer = serde_json::Serializer::with_formatter(&mut text, format);
        let _ = marker(problem).serialize(&mut writer);
        String::from_utf8(text).unwrap_or_default()
    });
    format!("[{}]", entries.collect::<Vec<_>>().join(","))
}

pub(super) fn messages<'a>(problems: impl Iterator<Item = &'a Problem>) -> String {
    let messages: Vec<_> = problems.map(|problem| problem.message.as_str()).collect();
    messages.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_problem_has_all_details() {
        let problem = Problem {
            path: "/work/main.ts".into(),
            owner: "ts".into(),
            severity: "error".into(),
            message: "Wrong\ttype\nhere".into(),
            source: Some("ts".into()),
            line: 2,
            end_line: 2,
            end_character: 4,
            ..Default::default()
        };
        let text = details([&problem].into_iter());
        assert_eq!(
            text,
            "[{\n\t\"resource\": \"/work/main.ts\",\n\t\"owner\": \"ts\",\n\t\"severity\": 8,\n\t\
             \"message\": \"Wrong\\ttype\\nhere\",\n\t\"source\": \"ts\",\n\t\
             \"startLineNumber\": 3,\n\t\"startColumn\": 1,\n\t\"endLineNumber\": 3,\n\t\
             \"endColumn\": 5\n}]"
        );
        let mut second = problem.clone();
        second.severity = "warn".into();
        second.message = "Second".into();
        second.code = Some(ProblemCode {
            value: "2322".into(),
            target: Some("https://example.com/e/2322?a=1#b".into()),
        });
        second.related = vec![RelatedPlace {
            path: "/work/other.ts".into(),
            local: true,
            message: "Declared here".into(),
            ..Default::default()
        }];
        let both = [&problem, &second];
        let list: Value = serde_json::from_str(&details(both.into_iter())).unwrap();
        assert_eq!(list[0].get("relatedInformation"), None);
        assert_eq!(list[1]["severity"], 4);
        assert_eq!(list[1]["code"]["value"], "2322");
        assert_eq!(list[1]["code"]["target"]["authority"], "example.com");
        assert_eq!(list[1]["code"]["target"]["query"], "a=1");
        let place = &list[1]["relatedInformation"][0];
        assert_eq!(place["resource"]["path"], "/work/other.ts");
        assert_eq!(place["startLineNumber"], 1);
        assert_eq!(messages(both.into_iter()), "Wrong\ttype\nhere\nSecond");
        assert_eq!(uri_path(Path::new("C:\\a\\b.ts")), "/C:/a/b.ts");
    }
}
