//! What extensions ask of a value of their settings.
use super::*;
use host::Preference;
use regex::RegexBuilder;

pub(super) fn text(item: &Preference, value: &str) -> Result<()> {
    let length = value.encode_utf16().count() as f64;
    ensure!(
        item.min_length.is_none_or(|v| length >= v) && item.max_length.is_none_or(|v| length <= v),
        "Text length is outside the allowed range."
    );
    let Some(pattern) = &item.pattern else {
        return Ok(());
    };
    // The host leaves out patterns that only JavaScript knows.
    let regex = RegexBuilder::new(&pattern.replace("\\/", "/"))
        .size_limit(1 << 20)
        .build()
        .context("Edit this value in JSON.")?;
    ensure!(
        regex.is_match(value),
        "{}",
        match item.pattern_error.as_str() {
            "" => format!("The text must match {pattern}."),
            text => text.to_owned(),
        }
    );
    Ok(())
}

pub(super) fn number(item: &Preference, value: f64) -> Result<()> {
    if item.kind == "integer" {
        ensure!(value.fract() == 0., "Enter a whole number.");
        ensure!(value.abs() <= 9_007_199_254_740_991., "Use a safe integer.");
    }
    if let Some(min) = item.minimum {
        ensure!(value >= min, "Minimum value is {min}.");
    }
    if let Some(max) = item.maximum {
        ensure!(value <= max, "Maximum value is {max}.");
    }
    if let Some(min) = item.above {
        ensure!(value > min, "The value must be more than {min}.");
    }
    if let Some(max) = item.below {
        ensure!(value < max, "The value must be less than {max}.");
    }
    if let Some(step) = item.multiple_of {
        // 0.3 is a multiple of 0.1, though not for a computer.
        let times = value / step;
        ensure!(
            (times - times.round()).abs() < 1e-9 * times.abs().max(1.),
            "The value must be a multiple of {step}."
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(value: Value) -> Preference {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_text_must_match_its_pattern() {
        let mut path = item(json!({"kind": "string", "pattern": "^[a-z]+\\/\\d$"}));
        assert!(text(&path, "abc/1").is_ok());
        let error = text(&path, "abc").unwrap_err().to_string();
        assert_eq!(error, "The text must match ^[a-z]+\\/\\d$.");
        path.pattern_error = "Letters, a slash and a digit.".into();
        let error = text(&path, "").unwrap_err().to_string();
        assert_eq!(error, "Letters, a slash and a digit.");
        path.pattern = Some("(?=a)".into());
        assert!(text(&path, "a").is_err());
    }

    #[test]
    fn a_number_can_have_steps_and_limits_that_it_never_reaches() {
        let part = item(json!({"kind": "number", "above": 0, "below": 1, "multipleOf": 0.1}));
        for good in [0.1, 0.3, 0.7] {
            assert!(number(&part, good).is_ok(), "{good}");
        }
        for bad in [0., 1., 0.25] {
            assert!(number(&part, bad).is_err(), "{bad}");
        }
        assert!(number(&item(json!({"kind": "integer"})), 1.5).is_err());
    }
}
