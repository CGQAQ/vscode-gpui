//! How long ago something was, in the words of VS Code. Its Git extension has
//! words of its own, which count only what is complete.

fn words(seconds: i64, ago: bool, full: bool, git: bool) -> String {
    if (-30..30).contains(&seconds) {
        return "now".into();
    }
    if seconds < 0 {
        return format!("in {}", words(-seconds, false, full && !git, git));
    }
    let (unit, short, long) = match seconds {
        0..60 => (1, "sec", "second"),
        60..3600 => (60, "min", "minute"),
        3600..86400 => (3600, "hr", "hour"),
        86400..604800 => (86400, "day", "day"),
        604800..2592000 => (604800, "wk", "week"),
        2592000..31536000 => (2592000, "mo", "month"),
        _ => (31536000, "yr", "year"),
    };
    let count = (seconds + if git { 0 } else { unit / 2 }) / unit;
    let word = if full { long } else { short };
    let plural = if count == 1 { "" } else { "s" };
    let ago = if ago { " ago" } else { "" };
    format!("{count} {word}{plural}{ago}")
}

/// Both times are in seconds. `ago` says that it is over, `full` uses whole
/// words.
pub(crate) fn from_now(now: i64, time: i64, ago: bool, full: bool) -> String {
    words(now.saturating_sub(time), ago, full, false)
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
