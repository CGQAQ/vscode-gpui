//! The hover of a value while the program is paused.
use std::time::Duration;

/// How long the mouse rests before a debugger is asked. That is longer than for
/// other hovers, since a value can be large, as in Code - OSS.
pub fn delay(base: Duration) -> Duration {
    let base = base.as_secs_f32();
    let factor = (2. - (base - 0.3) / 0.6).clamp(1., 2.);
    Duration::from_secs_f32(base * factor)
}

/// Markdown that shows a text as it is, also one with backticks.
pub fn fenced(text: &str) -> String {
    let runs = text.split(|c| c != '`').map(str::len);
    let fence = "`".repeat(runs.max().unwrap_or(0).max(2) + 1);
    format!("{fence}\n{text}\n{fence}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_debugger_waits_longer_after_a_short_delay() {
        let wait = |ms| delay(Duration::from_millis(ms)).as_secs_f32();
        for (base, real) in [(100, 0.2), (300, 0.6), (600, 0.9), (1000, 1.), (0, 0.)] {
            assert!((wait(base) - real).abs() < 0.001, "{base}");
        }
    }

    #[test]
    fn a_fence_is_longer_than_what_is_inside() {
        assert_eq!(fenced("1"), "```\n1\n```");
        assert_eq!(fenced("a ```` b"), "`````\na ```` b\n`````");
    }
}
