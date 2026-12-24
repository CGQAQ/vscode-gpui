//! Names for new branches: what Git allows, what the settings want, and names
//! that nobody has to think of.
use super::*;
use regex::Regex;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::LazyLock;

const ADJECTIVES: &[&str] = &[
    "able", "amber", "bold", "brave", "brief", "bright", "brisk", "broad", "calm", "careful",
    "cheerful", "clean", "clever", "cosy", "crisp", "curious", "daring", "eager", "early", "easy",
    "fair", "famous", "fancy", "fast", "fine", "fresh", "friendly", "gentle", "glad", "golden",
    "grand", "happy", "honest", "humble", "keen", "kind", "large", "light", "lively", "lucky",
    "mellow", "merry", "modest", "neat", "nimble", "noble", "patient", "plain", "polite", "proud",
    "quick", "quiet", "rapid", "ready", "round", "shiny", "silent", "simple", "smooth", "soft",
    "steady", "sunny", "swift", "tidy", "warm", "wise", "witty", "young",
];
const ANIMALS: &[&str] = &[
    "ant", "badger", "bat", "bear", "beaver", "bee", "bison", "camel", "cat", "cheetah", "cod",
    "crab", "crane", "crow", "deer", "dingo", "dolphin", "dove", "duck", "eagle", "eel", "egret",
    "falcon", "ferret", "finch", "fox", "frog", "gecko", "goat", "goose", "gull", "hare", "hawk",
    "hedgehog", "heron", "horse", "ibex", "jackal", "jay", "koala", "lark", "lemur", "lion",
    "llama", "lynx", "magpie", "marten", "mole", "moose", "mouse", "newt", "otter", "owl", "panda",
    "parrot", "pelican", "penguin", "pony", "puffin", "rabbit", "raven", "robin", "salmon", "seal",
    "sheep", "sparrow", "squid", "stork", "swan", "tiger", "toad", "trout", "turtle", "walrus",
    "whale", "wolf", "wombat", "wren", "yak", "zebra",
];
const COLORS: &[&str] = &[
    "amber",
    "aqua",
    "azure",
    "beige",
    "black",
    "blue",
    "bronze",
    "brown",
    "coral",
    "crimson",
    "cyan",
    "gold",
    "gray",
    "green",
    "indigo",
    "ivory",
    "jade",
    "lavender",
    "lime",
    "magenta",
    "maroon",
    "olive",
    "orange",
    "pink",
    "plum",
    "purple",
    "red",
    "salmon",
    "silver",
    "tan",
    "teal",
    "turquoise",
    "violet",
    "white",
    "yellow",
];

/// Put `space` where Git allows no such character.
pub(super) fn sanitize(name: &str, space: &str) -> String {
    static WRONG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\.|/\.|\.\.|~|\^|:|/$|\.lock$|\.lock/|\\|\*|\s|^\s*$|\.$|\[|\]$").unwrap()
    });
    if name.is_empty() {
        return String::new();
    }
    let name = name.trim().trim_start_matches('-');
    WRONG.replace_all(name, regex::NoExpand(space)).into_owned()
}

/// What the settings say about names.
#[derive(Clone, Debug, Default)]
pub(super) struct Rules {
    pub prefix: String,
    pub space: String,
    pub pattern: String,
    /// The lists that a random name takes a word from.
    pub words: Vec<String>,
}

impl Rules {
    /// What to say below the name while somebody types it.
    pub fn check(&self, name: &str, taken: &[String]) -> Option<host::InputValidation> {
        let note = |message, severity| Some(host::InputValidation { message, severity });
        let clean = sanitize(name, &self.space);
        if taken.contains(&clean) {
            return note(format!("Branch \"{clean}\" already exists"), 3);
        }
        match Regex::new(&self.pattern) {
            Err(_) => {
                let text = "The pattern in git.branchValidationRegex can't be used here, so it does not check this name.";
                return note(text.into(), 2);
            }
            Ok(pattern) if !pattern.is_match(&clean) => {
                let text = format!("Branch name needs to match regex: {}", self.pattern);
                return note(text, 3);
            }
            Ok(_) => {}
        }
        (name != clean)
            .then(|| note(format!("The new branch will be \"{clean}\""), 1))
            .flatten()
    }

    fn random(&self, mut any: impl FnMut() -> u64) -> Option<String> {
        let mut word = |list: &String| {
            let words = match list.to_lowercase().as_str() {
                "adjectives" => ADJECTIVES,
                "animals" => ANIMALS,
                "colors" => COLORS,
                "numbers" => return Some((100 + any() % 900).to_string()),
                _ => return None,
            };
            Some(words[(any() % words.len() as u64) as usize].to_owned())
        };
        let words: Vec<_> = self.words.iter().filter_map(&mut word).collect();
        (!words.is_empty()).then(|| words.join(&self.space))
    }

    /// The name that somebody finds in the field.
    pub fn proposal(&self, taken: &[String]) -> String {
        self.free_name(taken).unwrap_or_else(|| self.prefix.clone())
    }

    /// A random name that no branch has yet.
    pub fn free_name(&self, taken: &[String]) -> Option<String> {
        // Each state has other keys, which come from the system.
        let any = || RandomState::new().build_hasher().finish();
        let name = |_| Some(format!("{}{}", self.prefix, self.random(any)?));
        let mut names = (0..5).filter_map(name);
        names.find(|name| !taken.contains(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_what_git_allows() {
        let clean = |name| sanitize(name, "-");
        assert_eq!(clean("  my new branch "), "my-new-branch");
        assert_eq!(clean("--force"), "force");
        assert_eq!(clean(".a/.b..c~d^e:f/"), "-a-b-c-d-e-f-");
        assert_eq!(clean("a.lock"), "a-");
        assert_eq!(clean("a.lock/b[1]"), "a-b-1-");
        assert_eq!(clean("a\\b*c."), "a-b-c-");
        assert_eq!(clean("feature/x"), "feature/x");
        assert_eq!(clean("   "), "-");
        assert_eq!(clean(""), "");
        assert_eq!(sanitize("a b", "$1"), "a$1b");
    }

    #[test]
    fn a_name_is_checked_while_somebody_types() {
        let taken = ["main".to_owned(), "a-b".to_owned()];
        let mut rules = Rules {
            space: "-".into(),
            ..Default::default()
        };
        let check = |rules: &Rules, name: &str| {
            let note = rules.check(name, &taken)?;
            Some((note.severity, note.message))
        };
        assert_eq!(check(&rules, "topic"), None);
        assert_eq!(check(&rules, ""), None);
        let exists = |name: &str| Some((3, format!("Branch \"{name}\" already exists")));
        assert_eq!(check(&rules, "main"), exists("main"));
        assert_eq!(check(&rules, "a b"), exists("a-b"));
        let text = "The new branch will be \"b-c\"".to_owned();
        assert_eq!(check(&rules, "b c"), Some((1, text)));
        rules.pattern = "^fix/".into();
        assert_eq!(check(&rules, "fix/a"), None);
        let text = "Branch name needs to match regex: ^fix/".to_owned();
        assert_eq!(check(&rules, "topic"), Some((3, text)));
        rules.pattern = "(?=x)".into();
        assert_eq!(check(&rules, "topic").unwrap().0, 2);
    }

    #[test]
    fn random_names_take_a_word_from_each_list() {
        let mut rules = Rules {
            prefix: "me/".into(),
            space: "_".into(),
            words: ["adjectives", "Animals", "numbers", "other"]
                .map(str::to_owned)
                .into(),
            ..Default::default()
        };
        assert_eq!(rules.random(|| 0).unwrap(), "able_ant_100");
        let name = rules.proposal(&[]);
        assert_eq!(name.split('_').count(), 3, "{name}");
        assert!(name.starts_with("me/") && sanitize(&name, "_") == name);
        rules.words.clear();
        assert_eq!(rules.proposal(&[]), "me/");
    }
}
