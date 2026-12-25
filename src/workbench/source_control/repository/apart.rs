//! What one branch or commit has that another one lacks.
use super::*;
use graph::Changed;

/// The files that `other` has changed since it left `one`, each with whether
/// `one` has something to compare them with.
pub(in crate::workbench) fn apart(
    root: &Path,
    one: &str,
    other: &str,
    similarity: u8,
) -> Result<Vec<(Changed, bool)>> {
    let common = graph::common(root, one, other).context("They have no commit in common.")?;
    let files = graph::changed_as(root, other, Some(&common), Some(similarity))?;
    // `one` can have moved on, and may have other files by now.
    let direct = graph::changed_as(root, other, Some(one), None)?;
    let only = |status: &str| {
        let files = direct.iter().filter(|file| file.status == status);
        files
            .map(|file| file.path.as_path())
            .collect::<BTreeSet<_>>()
    };
    let (new, gone) = (only("A"), only("D"));
    let files = files.into_iter().filter_map(|file| {
        let before = match file.status.as_str() {
            "A" => false,
            "M" => !new.contains(&*file.path),
            _ => gone.contains(&*file.before),
        };
        (before || file.status != "D").then_some((file, before))
    });
    Ok(files.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::run;
    use std::fs;
    use tool::tests::repo;

    #[test]
    fn only_what_the_second_one_did_is_listed() {
        let (_folder, root, _) = repo();
        let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
        let commit = |name: &str| {
            run(&root, &["add", "--all"]);
            run(&root, &["commit", "-m", name]);
        };
        let long = "one\ntwo\nthree\nfour\n";
        for name in ["both", "gone", "moved", "lost", "stays"] {
            write(name, &format!("{name}\n{long}"));
        }
        commit("start");
        run(&root, &["checkout", "-b", "topic"]);
        write("both", "topic\n");
        write("lost", "topic\n");
        write("new", "new\n");
        fs::remove_file(root.join("gone")).unwrap();
        fs::rename(root.join("moved"), root.join("place")).unwrap();
        commit("topic");
        run(&root, &["checkout", "main"]);
        write("stays", "main\n");
        write("own", "main\n");
        fs::remove_file(root.join("lost")).unwrap();
        commit("main");

        let id = |name: &str| run(&root, &["rev-parse", name]).trim().to_owned();
        let (main, topic) = (id("main"), id("topic"));
        let found = |one: &str, other: &str| {
            let files = apart(&root, one, other, 50).unwrap().into_iter();
            let names = files.map(|(file, before)| {
                let name = file.path.file_name().unwrap().to_string_lossy();
                format!("{} {name} {before}", file.status)
            });
            names.collect::<Vec<_>>()
        };
        // Main has deleted `lost`, so there is nothing before it.
        let there = [
            "M both true",
            "D gone true",
            "M lost false",
            "A new false",
            "R place true",
        ];
        assert_eq!(found(&main, &topic), there);
        let back = ["D lost true", "A own false", "M stays true"];
        assert_eq!(found(&topic, &main), back);
        assert!(found(&main, &main).is_empty());

        run(&root, &["checkout", "--orphan", "alone"]);
        run(&root, &["commit", "-m", "alone"]);
        let error = apart(&root, &main, &id("alone"), 50).unwrap_err();
        assert_eq!(error.to_string(), "They have no commit in common.");
    }
}
