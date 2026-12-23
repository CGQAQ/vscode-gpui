//! Variables in text that goes to a terminal, and in the folder one starts in.
use anyhow::{Result, bail};
use serde_json::Value;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

/// What the variables stand for now.
#[derive(Default)]
pub(super) struct Values {
    /// The names and paths of the workspace folders. The one of the active
    /// file comes first.
    pub folders: Vec<(String, PathBuf)>,
    pub file: Option<PathBuf>,
    /// The workspace folder of the active file.
    pub file_folder: Option<PathBuf>,
    /// The line and column of the cursor, from 1.
    pub cursor: Option<(usize, usize)>,
    pub selected: String,
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn part(part: Option<&std::ffi::OsStr>) -> String {
    part.unwrap_or_default().to_string_lossy().into_owned()
}

impl Values {
    /// Fill in all variables. Text that only looks like one stays.
    pub fn fill(&self, text: &str, config: impl Fn(&str) -> Value) -> Result<String> {
        let (mut out, mut rest) = (String::new(), text);
        while let Some((before, after)) = rest.split_once("${") {
            out.push_str(before);
            let value = match after.split_once('}') {
                Some((name, next)) => self.get(name, &config)?.map(|value| (value, next)),
                None => None,
            };
            if let Some((value, next)) = value {
                out.push_str(&value);
                rest = next;
            } else {
                out.push_str("${");
                rest = after;
            }
        }
        Ok(out + rest)
    }

    fn get(&self, name: &str, config: &impl Fn(&str) -> Value) -> Result<Option<String>> {
        let need = |what: &str| -> anyhow::Error {
            anyhow::anyhow!("Variable ${{{name}}} can not be resolved. {what}")
        };
        if let Some((kind, arg)) = name.split_once(':') {
            return Ok(Some(match kind {
                "env" => std::env::var(arg).unwrap_or_default(),
                "config" => match config(arg) {
                    Value::String(text) => text,
                    value @ (Value::Number(_) | Value::Bool(_)) => value.to_string(),
                    Value::Null => bail!(need(&format!("Setting '{arg}' not found."))),
                    _ => bail!(need(&format!("'{arg}' is a structured setting."))),
                },
                "workspaceFolder" | "workspaceRoot" | "workspaceFolderBasename" => {
                    let folder = self.folders.iter().find(|(name, _)| name == arg);
                    let Some((_, path)) = folder else {
                        bail!(need(&format!("No such folder '{arg}'.")));
                    };
                    match kind {
                        "workspaceFolderBasename" => part(path.file_name()),
                        _ => shown(path),
                    }
                }
                _ => return Ok(None),
            }));
        }
        let folder = || {
            let folder = self.folders.first().map(|(_, path)| path);
            folder.ok_or_else(|| need("Please open a folder."))
        };
        let file = || {
            let file = self.file.as_deref();
            file.ok_or_else(|| need("Please open an editor."))
        };
        let relative = || {
            let file = file()?;
            let root = self.file_folder.as_deref();
            anyhow::Ok(
                root.and_then(|root| file.strip_prefix(root).ok())
                    .unwrap_or(file),
            )
        };
        Ok(Some(match name {
            "workspaceFolder" | "workspaceRoot" => shown(folder()?),
            "workspaceFolderBasename" | "workspaceRootFolderName" => part(folder()?.file_name()),
            "cwd" => match self.folders.first() {
                Some((_, path)) => shown(path),
                None => shown(&std::env::current_dir()?),
            },
            "userHome" => match std::env::home_dir() {
                Some(home) => shown(&home),
                None => bail!(need("UserHome path is not set.")),
            },
            "file" => shown(file()?),
            "fileWorkspaceFolder" => match &self.file_folder {
                Some(folder) => shown(folder),
                None => bail!(need("Please open an editor of a workspace folder.")),
            },
            "fileWorkspaceFolderBasename" => match &self.file_folder {
                Some(folder) => part(folder.file_name()),
                None => bail!(need("Please open an editor of a workspace folder.")),
            },
            "relativeFile" => shown(relative()?),
            "relativeFileDirname" => match relative()?.parent() {
                Some(dir) if !dir.as_os_str().is_empty() => shown(dir),
                _ => ".".to_owned(),
            },
            "fileDirname" => shown(file()?.parent().unwrap_or(Path::new(""))),
            "fileDirnameBasename" => part(file()?.parent().and_then(Path::file_name)),
            "fileBasename" => part(file()?.file_name()),
            "fileBasenameNoExtension" => part(file()?.file_stem()),
            "fileExtname" => match file()?.extension() {
                Some(ext) => format!(".{}", ext.to_string_lossy()),
                None => String::new(),
            },
            "lineNumber" | "columnNumber" => match self.cursor {
                Some((line, _)) if name == "lineNumber" => line.to_string(),
                Some((_, column)) => column.to_string(),
                None => bail!(need(
                    "Make sure to have a line selected in the active editor."
                )),
            },
            "selectedText" => match self.selected.as_str() {
                "" => bail!(need(
                    "Make sure to have some text selected in the active editor."
                )),
                text => text.to_owned(),
            },
            "pathSeparator" | "/" => MAIN_SEPARATOR.to_string(),
            _ => return Ok(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fills_in_what_the_editor_shows() {
        let root = PathBuf::from("root").join("app");
        let values = Values {
            folders: vec![("web".into(), root.clone())],
            file: Some(root.join("src").join("a.test.ts")),
            file_folder: Some(root.clone()),
            cursor: Some((3, 7)),
            selected: "x y".into(),
        };
        let config = |key: &str| {
            if key == "a.size" {
                json!(4)
            } else {
                Value::Null
            }
        };
        let fill = |text: &str| values.fill(text, config);
        let sep = MAIN_SEPARATOR;
        for (text, expected) in [
            ("${workspaceFolder}", format!("root{sep}app")),
            ("${workspaceFolder:web}", format!("root{sep}app")),
            ("${workspaceFolderBasename}", "app".into()),
            ("${relativeFile}", format!("src{sep}a.test.ts")),
            ("${relativeFileDirname}", "src".into()),
            ("${fileBasename}|${fileExtname}", "a.test.ts|.ts".into()),
            ("${fileBasenameNoExtension}", "a.test".into()),
            ("${fileDirnameBasename}", "src".into()),
            ("${lineNumber}:${columnNumber}", "3:7".into()),
            ("${selectedText}${/}", format!("x y{sep}")),
            ("${config:a.size}", "4".into()),
            ("${env:NO_SUCH_NAME_HERE}", String::new()),
            ("${HOME} ${ ${x", "${HOME} ${ ${x".into()),
        ] {
            assert_eq!(fill(text).unwrap(), expected, "{text}");
        }
        assert!(fill("${config:nothing}").is_err());
        assert!(fill("${workspaceFolder:other}").is_err());
    }

    #[test]
    fn says_what_a_variable_needs() {
        let error = Values::default().fill("a ${file}", |_| Value::Null);
        assert_eq!(
            error.unwrap_err().to_string(),
            "Variable ${file} can not be resolved. Please open an editor."
        );
        let none = |text: &str| Values::default().fill(text, |_| Value::Null).is_err();
        assert!(none("${workspaceFolder}") && none("${lineNumber}") && none("${selectedText}"));
    }
}
