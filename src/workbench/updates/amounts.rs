//! How much of a download is done, in the words of VS Code.
use std::time::Duration;

/// One digit after the point, and none for a whole number.
fn decimal(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map_or(text.clone(), Into::into)
}

pub fn percent(done: u64, total: u64) -> u64 {
    if total == 0 {
        return 0;
    }
    ((done as f64 / total as f64 * 100.).round() as u64).min(100)
}

pub fn bytes(count: u64) -> String {
    let mut value = count as f64;
    if value < 1024. {
        return format!("{count} B");
    }
    for unit in ["KB", "MB"] {
        value /= 1024.;
        if value < 1024. {
            return format!("{} {unit}", decimal(value));
        }
    }
    format!("{} GB", decimal(value / 1024.))
}

fn time(seconds: u64) -> String {
    let hours = seconds as f64 / 3600.;
    if hours >= 1. {
        return match decimal(hours).as_str() {
            "1" => "1 hour".into(),
            hours => format!("{hours} hours"),
        };
    }
    match seconds / 60 {
        0 => format!("{seconds}s"),
        minutes => format!("{minutes} min"),
    }
}

/// "1.5 MB/s" and "~2 min remaining", as soon as anybody can tell.
pub fn pace(done: u64, total: u64, passed: Duration) -> (Option<String>, Option<String>) {
    let passed = passed.as_secs_f64();
    if done == 0 || passed <= 0. {
        return (None, None);
    }
    let speed = done as f64 / passed;
    let left = (total.saturating_sub(done) as f64 / speed).ceil() as u64;
    (
        (speed >= 1.).then(|| format!("{}/s", bytes(speed as u64))),
        (left > 0).then(|| format!("~{} remaining", time(left))),
    )
}

/// "2 months", "1 year"
pub fn age(days: u64) -> String {
    let (count, one, more) = match days {
        0..30 => (days, "day", "days"),
        30..365 => (days / 30, "month", "months"),
        _ => (days / 365, "year", "years"),
    };
    format!("{count} {}", if count == 1 { one } else { more })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_short() {
        let texts = [0, 1023, 1024, 1536, 5 << 20, 3 << 30].map(bytes);
        assert_eq!(texts, ["0 B", "1023 B", "1 KB", "1.5 KB", "5 MB", "3 GB"]);
        let texts = [0, 59, 60, 3599, 3600, 5400].map(time);
        let wanted = ["0s", "59s", "1 min", "59 min", "1 hour", "1.5 hours"];
        assert_eq!(texts, wanted);
        assert_eq!([percent(1, 3), percent(5, 3), percent(1, 0)], [33, 100, 0]);
        let texts = [1, 29, 60, 90, 365, 800].map(age);
        let wanted = [
            "1 day", "29 days", "2 months", "3 months", "1 year", "2 years",
        ];
        assert_eq!(texts, wanted);
    }

    #[test]
    fn the_pace_needs_a_start() {
        let second = Duration::from_secs(1);
        assert_eq!(pace(0, 10, second), (None, None));
        assert_eq!(pace(5, 10, Duration::ZERO), (None, None));
        let (speed, left) = pace(1 << 20, 121 << 20, second);
        assert_eq!(speed.as_deref(), Some("1 MB/s"));
        assert_eq!(left.as_deref(), Some("~2 min remaining"));
        assert_eq!(pace(10, 10, second).1, None);
    }
}
