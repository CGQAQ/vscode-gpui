//! How long ago something was, in the words of VS Code. Its Git extension has
//! words of its own, which count only what is complete.
use super::locale::phrase;

type Texts = [&'static str; 4];

/// One and several of a unit, short and in whole words.
fn texts(unit: i64) -> (Texts, Texts) {
    match unit {
        1 => (
            ["{0} sec", "{0} secs", "{0} second", "{0} seconds"],
            [
                "{0} sec ago",
                "{0} secs ago",
                "{0} second ago",
                "{0} seconds ago",
            ],
        ),
        60 => (
            ["{0} min", "{0} mins", "{0} minute", "{0} minutes"],
            [
                "{0} min ago",
                "{0} mins ago",
                "{0} minute ago",
                "{0} minutes ago",
            ],
        ),
        3600 => (
            ["{0} hr", "{0} hrs", "{0} hour", "{0} hours"],
            ["{0} hr ago", "{0} hrs ago", "{0} hour ago", "{0} hours ago"],
        ),
        86400 => (
            ["{0} day", "{0} days", "{0} day", "{0} days"],
            ["{0} day ago", "{0} days ago", "{0} day ago", "{0} days ago"],
        ),
        604800 => (
            ["{0} wk", "{0} wks", "{0} week", "{0} weeks"],
            ["{0} wk ago", "{0} wks ago", "{0} week ago", "{0} weeks ago"],
        ),
        2592000 => (
            ["{0} mo", "{0} mos", "{0} month", "{0} months"],
            [
                "{0} mo ago",
                "{0} mos ago",
                "{0} month ago",
                "{0} months ago",
            ],
        ),
        _ => (
            ["{0} yr", "{0} yrs", "{0} year", "{0} years"],
            ["{0} yr ago", "{0} yrs ago", "{0} year ago", "{0} years ago"],
        ),
    }
}

fn words(seconds: i64, ago: bool, full: bool, git: bool) -> String {
    if (-30..30).contains(&seconds) {
        return "now".into();
    }
    if seconds < 0 {
        let time = words(-seconds, false, full && !git, git);
        return "in {0}".replace("{0}", &time);
    }
    let unit = match seconds {
        0..60 => 1,
        60..3600 => 60,
        3600..86400 => 3600,
        86400..604800 => 86400,
        604800..2592000 => 604800,
        2592000..31536000 => 2592000,
        _ => 31536000,
    };
    let count = (seconds + if git { 0 } else { unit / 2 }) / unit;
    let (still, over) = texts(unit);
    let text = if ago { over } else { still };
    let text = text[usize::from(count != 1) + 2 * usize::from(full)];
    text.replace("{0}", &count.to_string())
}

/// Both times are in seconds. `ago` says that it is over, `full` uses whole
/// words.
pub(crate) fn from_now(now: i64, time: i64, ago: bool, full: bool) -> String {
    let text = words(now.saturating_sub(time), ago, full, false);
    match text.strip_prefix("in ") {
        Some(rest) => phrase(&format!("in {}", phrase(rest))).into_owned(),
        None => phrase(&text).into_owned(),
    }
}

/// The words of the Git extension. The long form is for places with more room.
pub(super) fn of_git(now: i64, time: i64, long: bool) -> String {
    words(now.saturating_sub(time), long, long, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;

    // The first cases are from the unit tests of Code - OSS, Copyright (c)
    // Microsoft Corporation, MIT License. See host/CODE-OSS-LICENSE.txt.
    #[test]
    fn ages_round_like_in_vs_code() {
        let ago = |seconds| from_now(100 * DAY, 100 * DAY - seconds, true, false);
        let full = |seconds| from_now(100 * DAY, 100 * DAY - seconds, true, true);
        let short = |seconds| from_now(1000 * DAY, 1000 * DAY - seconds, false, false);
        for (seconds, brief, long) in [
            (-59, "in 59 secs", "in 59 seconds"),
            (-30, "now", "now"),
            (29, "now", "now"),
            (30, "30 secs ago", "30 seconds ago"),
            (MINUTE, "1 min ago", "1 minute ago"),
            (55 * MINUTE, "55 mins ago", "55 minutes ago"),
            (HOUR, "1 hr ago", "1 hour ago"),
            (90 * MINUTE, "2 hrs ago", "2 hours ago"),
            (36 * HOUR, "2 days ago", "2 days ago"),
            (11 * DAY, "2 wks ago", "2 weeks ago"),
        ] {
            assert_eq!((&*ago(seconds), &*full(seconds)), (brief, long));
        }
        assert_eq!(short(45 * DAY), "2 mos");
        assert_eq!(short(800 * DAY), "2 yrs");
    }

    #[test]
    fn ages_of_git_count_what_is_complete() {
        let long = |seconds| of_git(1000 * DAY, 1000 * DAY - seconds, true);
        let short = |seconds| of_git(1000 * DAY, 1000 * DAY - seconds, false);
        assert_eq!((long(29), short(-29)), ("now".into(), "now".into()));
        assert_eq!(long(90 * MINUTE), "1 hour ago");
        assert_eq!(
            (long(DAY), short(3 * DAY)),
            ("1 day ago".into(), "3 days".into())
        );
        assert_eq!(
            (long(8 * DAY), short(15 * DAY)),
            ("1 week ago".into(), "2 wks".into())
        );
        assert_eq!(
            (long(61 * DAY), short(31 * DAY)),
            ("2 months ago".into(), "1 mo".into())
        );
        assert_eq!(
            (long(400 * DAY), short(800 * DAY)),
            ("1 year ago".into(), "2 yrs".into())
        );
        assert_eq!(long(-2 * MINUTE), "in 2 mins");
    }
}
