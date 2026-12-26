//! Extensions that suit the files in this window. The list is part of the
//! app, so finding them asks nobody.
use crate::{disk, remote, workspace::Project};
use std::path::{Path, PathBuf};

/// Files of a folder that are looked at.
const MOST_FILES: usize = 2000;

/// What an extension is for: names of files, and endings of names after `*`.
/// Whole languages come before formats and tools.
const TABLE: [(&str, &[&str]); 29] = [
    ("rust-lang.rust-analyzer", &["*.rs", "Cargo.toml"]),
    ("golang.go", &["*.go", "go.mod"]),
    (
        "ms-python.python",
        &["*.py", "pyproject.toml", "requirements.txt", "Pipfile"],
    ),
    (
        "redhat.java",
        &["*.java", "pom.xml", "build.gradle", "build.gradle.kts"],
    ),
    (
        "llvm-vs-code-extensions.vscode-clangd",
        &[
            "*.c",
            "*.cc",
            "*.cpp",
            "*.cxx",
            "*.h",
            "*.hpp",
            "compile_commands.json",
        ],
    ),
    ("shopify.ruby-lsp", &["*.rb", "Gemfile"]),
    (
        "bmewburn.vscode-intelephense-client",
        &["*.php", "composer.json"],
    ),
    ("dart-code.dart-code", &["*.dart", "pubspec.yaml"]),
    ("swiftlang.swift-vscode", &["*.swift", "Package.swift"]),
    ("fwcd.kotlin", &["*.kt", "*.kts"]),
    ("scalameta.metals", &["*.scala", "build.sbt"]),
    ("haskell.haskell", &["*.hs", "stack.yaml"]),
    ("ziglang.vscode-zig", &["*.zig", "build.zig"]),
    ("sumneko.lua", &["*.lua"]),
    ("julialang.language-julia", &["*.jl"]),
    (
        "ocamllabs.ocaml-platform",
        &["*.ml", "*.mli", "dune-project"],
    ),
    ("vue.volar", &["*.vue"]),
    ("svelte.svelte-vscode", &["*.svelte", "svelte.config.js"]),
    ("astro-build.astro-vscode", &["*.astro", "astro.config.mjs"]),
    ("hashicorp.terraform", &["*.tf", "*.tfvars"]),
    ("prisma.prisma", &["*.prisma"]),
    ("graphql.vscode-graphql", &["*.graphql", "*.gql"]),
    ("ms-vscode.cmake-tools", &["CMakeLists.txt"]),
    (
        "dbaeumer.vscode-eslint",
        &[
            "eslint.config.js",
            "eslint.config.mjs",
            "eslint.config.cjs",
            "eslint.config.ts",
            ".eslintrc",
            ".eslintrc.js",
            ".eslintrc.cjs",
            ".eslintrc.json",
            ".eslintrc.yml",
        ],
    ),
    (
        "esbenp.prettier-vscode",
        &[
            ".prettierrc",
            ".prettierrc.json",
            ".prettierrc.yaml",
            ".prettierrc.yml",
            "prettier.config.js",
            "prettier.config.mjs",
        ],
    ),
    (
        "bradlc.vscode-tailwindcss",
        &["tailwind.config.js", "tailwind.config.ts"],
    ),
    (
        "ms-azuretools.vscode-docker",
        &["Dockerfile", "compose.yaml", "docker-compose.yml"],
    ),
    ("tamasfe.even-better-toml", &["*.toml"]),
    ("redhat.vscode-yaml", &["*.yaml", "*.yml"]),
];

/// An extension, and the file that it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Suited {
    pub id: &'static str,
    pub file: String,
}

/// Only whole names, for a file that nobody has opened.
fn by_name(name: &str) -> impl Iterator<Item = &'static str> {
    let own = TABLE.iter().filter(move |(_, files)| files.contains(&name));
    own.map(|(id, _)| *id)
}

/// For a file that is open.
pub(super) fn by_file(name: &str) -> impl Iterator<Item = &'static str> {
    let ending = name
        .rsplit_once('.')
        .map(|(_, ending)| ending.to_lowercase());
    let own = TABLE.iter().filter(move |(_, files)| {
        files.iter().any(|file| match file.strip_prefix("*.") {
            Some(own) => ending.as_deref() == Some(own),
            None => *file == name,
        })
    });
    own.map(|(id, _)| *id)
}

/// In the order of the table, each once.
pub(super) fn sort(all: &mut Vec<Suited>) {
    let place = |id: &str| TABLE.iter().position(|(own, _)| *own == id);
    all.sort_by_key(|item| place(item.id));
    all.dedup_by_key(|item| item.id);
}

/// Of the files directly in a folder.
fn names(folder: &Path) -> Vec<String> {
    let name = |path: PathBuf| Some(path.file_name()?.to_str()?.to_owned());
    if remote::is(folder) {
        let items = disk::items_now(folder).unwrap_or_default();
        let items = items.into_iter().take(MOST_FILES);
        return items.filter_map(|item| name(item.path)).collect();
    }
    let items = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let items = items.take(MOST_FILES);
    items.filter_map(|item| name(item.path())).collect()
}

/// What the files directly in the folders of a project need.
pub(super) fn for_folders(project: &Project) -> Vec<Suited> {
    let mut found = Vec::new();
    for folder in &project.folders {
        for name in names(&folder.path) {
            let suited = by_name(&name).map(|id| Suited {
                id,
                file: name.clone(),
            });
            found.extend(suited);
        }
    }
    sort(&mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry;

    #[test]
    fn a_name_or_the_end_of_an_open_file_decides() {
        let open = |name: &str| by_file(name).collect::<Vec<_>>();
        assert_eq!(open("main.RS"), ["rust-lang.rust-analyzer"]);
        assert_eq!(
            open("Cargo.toml"),
            ["rust-lang.rust-analyzer", "tamasfe.even-better-toml"]
        );
        assert!(open("rs").is_empty() && open("notes.txt").is_empty());
        assert_eq!(by_name("Cargo.toml").count(), 1);
        assert_eq!(by_name("main.rs").count(), 0);
    }

    #[test]
    fn the_folder_is_only_listed_and_each_extension_comes_once() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["main.py", "requirements.txt", "pyproject.toml", "go.mod"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        let project = Project::open(vec![dir.path().to_owned()]).unwrap();
        let found = for_folders(&project);
        let ids: Vec<_> = found.iter().map(|item| item.id).collect();
        assert_eq!(ids, ["golang.go", "ms-python.python"]);
        assert_eq!(found[0].file, "go.mod");
    }

    #[test]
    fn the_table_has_real_ids_in_small_letters() {
        for (id, files) in TABLE {
            assert!(registry::split(id).is_some() && !files.is_empty(), "{id}");
            assert_eq!(id, id.to_lowercase());
        }
    }
}
