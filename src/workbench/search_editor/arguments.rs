//! What an extension or an own shortcut asks of a Search Editor. Texts can
//! name the open file and other places, as `${relativeFileDirname}` does.
use super::*;
use crate::remote;

#[derive(Debug, Default, PartialEq)]
pub(super) struct Arguments {
    pub query: Option<String>,
    pub include: Option<String>,
    pub exclude: Option<String>,
    pub context: Option<usize>,
    pub case: Option<bool>,
    pub word: Option<bool>,
    pub regex: Option<bool>,
    pub excludes: Option<bool>,
    pub only_open: Option<bool>,
    pub details: Option<bool>,
    pub search: Option<bool>,
    pub focus_results: Option<bool>,
    pub reuse: Option<bool>,
}

impl Arguments {
    /// Some fields also have the name that they had in older versions.
    pub fn read(arg: &Value, place: &Place) -> Result<Self, String> {
        let text = |names: &[&str], pattern| {
            let text = names.iter().find_map(|name| arg[*name].as_str());
            text.map(|text| place.resolve(text, pattern)).transpose()
        };
        let flag = |names: &[&str]| names.iter().find_map(|name| arg[*name].as_bool());
        Ok(Self {
            query: text(&["query"], false)?,
            include: text(&["filesToInclude", "includes"], true)?,
            exclude: text(&["filesToExclude", "excludes"], true)?,
            context: arg["contextLines"].as_u64().map(|lines| lines as usize),
            case: flag(&["isCaseSensitive", "caseSensitive"]),
            word: flag(&["matchWholeWord", "wholeWord"]),
            regex: flag(&["isRegexp", "regexp"]),
            excludes: flag(&["useExcludeSettingsAndIgnoreFiles", "useIgnores"]),
            only_open: flag(&["onlyOpenEditors"]),
            details: flag(&["showIncludesExcludes"]),
            search: flag(&["triggerSearch"]),
            focus_results: flag(&["focusResults"]),
            reuse: arg["location"].as_str().map(|place| place == "reuse"),
        })
    }

    pub fn change(&self, query: &mut Query) {
        let texts = [
            (&self.query, &mut query.term),
            (&self.include, &mut query.include),
            (&self.exclude, &mut query.exclude),
        ];
        for (given, text) in texts {
            if let Some(given) = given {
                text.clone_from(given);
            }
        }
        for (given, option) in [
            (self.case, &mut query.case),
            (self.word, &mut query.word),
            (self.regex, &mut query.regex),
            (self.excludes.map(|on| !on), &mut query.ignore_excludes),
            (self.only_open, &mut query.only_open),
        ] {
            *option = given.unwrap_or(*option);
        }
        if let (Some(lines), Some(options)) = (self.context, &mut query.editor) {
            options.context = lines;
        }
    }
}

/// The places that variables in a text can name.
#[derive(Default)]
pub(in crate::workbench) struct Place {
    pub folders: Vec<(String, PathBuf)>,
    /// The folder that was used last.
    pub root: Option<PathBuf>,
    pub file: Option<PathBuf>,
    pub selection: Option<String>,
    /// The home folder of the user where the folders are, once it is known.
    pub home: Option<PathBuf>,
    /// Line and column, which start at one.
    pub cursor: Option<(usize, usize)>,
}

impl Place {
    /// Variables with other names stay in the text. Paths in a list of
    /// patterns stand for themselves.
    pub fn resolve(&self, text: &str, pattern: bool) -> Result<String, String> {
        let mut result = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, tail)) = rest.split_once("${") {
            let Some((name, after)) = tail.split_once('}') else {
                break;
            };
            result.push_str(before);
            match self.variable(name, pattern) {
                Ok(Some(value)) => result.push_str(&value),
                Ok(None) => result.push_str(&format!("${{{name}}}")),
                Err(why) => {
                    return Err(format!("Variable ${{{name}}} can not be resolved. {why}"));
                }
            }
            rest = after;
        }
        result.push_str(rest);
        Ok(result)
    }

    fn variable(&self, variable: &str, pattern: bool) -> Result<Option<String>, String> {
        let (name, scope) = match variable.split_once(':') {
            Some((name, scope)) => (name, Some(scope)),
            None => (variable, None),
        };
        let file = || {
            let file = self.file.as_deref();
            file.ok_or_else(|| "Please open an editor.".to_owned())
        };
        let root = || match scope {
            Some(scope) => {
                let folder = self.folders.iter().find(|(name, _)| name == scope);
                let folder = folder.map(|(_, path)| path.as_path());
                folder.ok_or_else(|| format!("No such folder '{scope}'."))
            }
            None => (self.root.as_deref()).ok_or_else(|| "Please open a folder.".to_owned()),
        };
        let relative = |path: &Path| match root() {
            Err(why) if scope.is_some() => Err(why),
            Ok(root) if path == root => Ok(".".to_owned()),
            Ok(root) => Ok(remote::below(root, path).unwrap_or_else(|| text(path))),
            Err(_) => Ok(text(path)),
        };
        let owner = || {
            let file = file()?;
            let folders = self.folders.iter().map(|(_, path)| path.as_path());
            let owner = (folders.filter(|path| file.starts_with(path)))
                .max_by_key(|path| path.as_os_str().len());
            owner.ok_or_else(|| format!("Can not find workspace folder of '{}'.", file.display()))
        };
        let folder_of = |path: &Path| path.parent().unwrap_or(path).to_owned();
        let path = match name {
            "workspaceFolder" | "workspaceRoot" => text(root()?),
            "workspaceFolderBasename" | "workspaceRootFolderName" => last(root()?),
            "file" => text(file()?),
            "fileWorkspaceFolder" => text(owner()?),
            "fileWorkspaceFolderBasename" => last(owner()?),
            "relativeFile" => relative(file()?)?,
            "relativeFileDirname" => relative(&folder_of(file()?))?,
            "fileDirname" => text(&folder_of(file()?)),
            "fileDirnameBasename" => last(&folder_of(file()?)),
            "fileBasename" => last(file()?),
            "fileBasenameNoExtension" => part(file()?.file_stem()),
            "fileExtname" => match file()?.extension() {
                Some(extension) => format!(".{}", extension.to_string_lossy()),
                None => String::new(),
            },
            "userHome" => match &self.home {
                Some(home) => text(home),
                None => return Err("UserHome path is not defined".into()),
            },
            "pathSeparator" | "/" => {
                let separator = match self.folders.iter().find(|(_, path)| remote::is(path)) {
                    _ if pattern => "/",
                    Some((_, path)) if remote::on_windows(path) => "\\",
                    Some(_) => "/",
                    None => std::path::MAIN_SEPARATOR_STR,
                };
                return Ok(Some(separator.into()));
            }
            "selectedText" => {
                let why = "Make sure to have some text selected in the active editor.";
                return self.selection.clone().map(Some).ok_or(why.into());
            }
            "lineNumber" | "columnNumber" => {
                let (kind, number) = match (name, self.cursor) {
                    ("lineNumber", cursor) => ("line", cursor.map(|at| at.0)),
                    (_, cursor) => ("column", cursor.map(|at| at.1)),
                };
                let why = format!("Make sure to have a {kind} selected in the active editor.");
                return number.map(|number| Some(number.to_string())).ok_or(why);
            }
            // As in Code - OSS, they are always those of this computer.
            "env" if scope.is_some() => {
                let value = std::env::var(scope.unwrap_or_default());
                return Ok(Some(value.unwrap_or_default()));
            }
            _ => return Ok(None),
        };
        Ok(Some(match pattern {
            true => workspace::escape_glob(&path.replace(std::path::MAIN_SEPARATOR, "/")),
            false => path,
        }))
    }
}

fn text(path: &Path) -> String {
    remote::label(path)
}

fn part(name: Option<&std::ffi::OsStr>) -> String {
    name.unwrap_or_default().to_string_lossy().into_owned()
}

fn last(path: &Path) -> String {
    part(path.file_name())
}

impl Workbench {
    /// What variables mean for the editor in front.
    pub(in crate::workbench) fn text_place(&self, cx: &gpui::App) -> Place {
        let tab = self.tabs.get(self.active);
        let editor = tab.and_then(Tab::editor).map(|editor| editor.read(cx));
        let file = self.active_path().map(Path::to_owned);
        let project = &self.workspace.project;
        let owner = file.as_deref().and_then(|file| project.folder(file));
        let selected = editor.map(|editor| editor.selected_text().to_string());
        Place {
            root: (owner.or(project.folders.first())).map(|folder| folder.path.clone()),
            folders: (project.folders.iter())
                .map(|folder| (folder.name.clone(), folder.path.clone()))
                .collect(),
            file,
            selection: selected.filter(|text| !text.is_empty()),
            home: match self.authority() {
                Some(_) => self.distant.home.clone(),
                None => std::env::home_dir(),
            },
            cursor: editor.map(|editor| {
                let at = Pos::at(editor.text(), editor.cursor());
                (at.line + 1, at.character + 1)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_of_another_computer_are_written_as_they_are_there() {
        let far = |path| remote::path("test+box", path).unwrap();
        let place = Place {
            folders: vec![("work".into(), far("/work"))],
            root: Some(far("/work")),
            file: Some(far("/work/src/one.rs")),
            ..Default::default()
        };
        let known = Place {
            home: Some(far("/home/me")),
            ..Default::default()
        };
        let resolved = |text| place.resolve(text, false);
        assert_eq!(resolved("${file}").unwrap(), "/work/src/one.rs");
        assert_eq!(resolved("${relativeFile}").unwrap(), "src/one.rs");
        assert_eq!(resolved("a${/}b").unwrap(), "a/b");
        assert!(resolved("${userHome}").is_err());
        assert_eq!(known.resolve("${userHome}/a", false).unwrap(), "/home/me/a");
    }

    fn place(base: &Path) -> Place {
        Place {
            folders: vec![
                ("API".into(), base.join("api")),
                ("Web".into(), base.join("web")),
            ],
            root: Some(base.join("web")),
            file: Some(
                base.join("web")
                    .join("src")
                    .join("[id]")
                    .join("page.test.ts"),
            ),
            selection: Some("a(b)".into()),
            home: None,
            cursor: Some((3, 8)),
        }
    }

    #[test]
    fn variables_name_the_open_file_and_its_folders() {
        let base = std::env::temp_dir().join("arguments");
        let place = place(&base);
        let slash = std::path::MAIN_SEPARATOR;
        let full = |name: &str| base.join(name).to_string_lossy().into_owned();
        for (text, expected) in [
            ("plain $1 ${ open", "plain $1 ${ open".to_owned()),
            ("${workspaceFolder:API}", full("api")),
            ("${workspaceFolderBasename}", "web".into()),
            (
                "${relativeFile}",
                format!("src{slash}[id]{slash}page.test.ts"),
            ),
            (
                "${fileBasenameNoExtension}|${fileExtname}",
                "page.test|.ts".into(),
            ),
            ("${fileDirnameBasename}", "[id]".into()),
            ("${fileWorkspaceFolder}", full("web")),
            ("${lineNumber}:${columnNumber}", "3:8".into()),
            ("fn ${selectedText}", "fn a(b)".into()),
            (
                "${config:editor.tabSize} ${unknown}",
                "${config:editor.tabSize} ${unknown}".into(),
            ),
        ] {
            assert_eq!(place.resolve(text, false), Ok(expected), "{text}");
        }
        assert_eq!(
            place.resolve("${relativeFileDirname}/**/*.ts", true),
            Ok("src/[[]id[]]/**/*.ts".to_owned())
        );
    }

    #[test]
    fn missing_places_say_what_to_do() {
        let nowhere = Place::default();
        for (text, why) in [
            ("${relativeFile}", "Please open an editor."),
            ("${workspaceFolder}", "Please open a folder."),
            (
                "${selectedText}",
                "Make sure to have some text selected in the active editor.",
            ),
            (
                "${lineNumber}",
                "Make sure to have a line selected in the active editor.",
            ),
        ] {
            let expected = format!("Variable {text} can not be resolved. {why}");
            assert_eq!(nowhere.resolve(text, false), Err(expected));
        }
        let error = place(Path::new("base")).resolve("${workspaceFolder:Other}", false);
        assert!(error.unwrap_err().ends_with("No such folder 'Other'."));
    }

    #[test]
    fn arguments_change_only_what_they_name() {
        let arg = json!({
            "query": "${selectedText}", "includes": "*.ts", "wholeWord": true, "useIgnores": false,
            "contextLines": 4, "isRegexp": "yes", "triggerSearch": false, "location": "reuse",
        });
        let given = Arguments::read(&arg, &place(Path::new("base"))).unwrap();
        assert_eq!((given.search, given.reuse), (Some(false), Some(true)));
        assert_eq!(given.regex, None);
        let mut query = Query {
            exclude: "dist".into(),
            case: true,
            regex: true,
            editor: Some(Default::default()),
            ..Default::default()
        };
        given.change(&mut query);
        assert_eq!(
            (
                query.term.as_str(),
                query.include.as_str(),
                query.exclude.as_str()
            ),
            ("a(b)", "*.ts", "dist")
        );
        assert!(query.case && query.word && query.regex && query.ignore_excludes);
        assert_eq!(query.editor.unwrap().context, 4);
        assert_eq!(
            Arguments::read(&Value::Null, &Place::default()),
            Ok(Default::default())
        );
    }
}
