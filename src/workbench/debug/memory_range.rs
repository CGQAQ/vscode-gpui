//! A breakpoint for a part of the memory. The user types where it is.
use super::*;
use list::Row;

pub(in crate::workbench) const ADD: &str =
    "workbench.debug.viewlet.action.addDataBreakpointOnAddress";
pub(in crate::workbench) const EDIT: &str =
    "workbench.debug.viewlet.action.editDataBreakpointOnAddress";

#[derive(Debug, PartialEq)]
struct Span {
    address: String,
    bytes: u64,
}

pub(in crate::workbench) fn number(text: &str) -> Option<u64> {
    let hex = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
    match hex {
        Some(digits) if digits.starts_with('+') => None,
        Some(digits) => u64::from_str_radix(digits, 16).ok(),
        None if text.starts_with('+') => None,
        None => text.parse().ok(),
    }
}

/// `[Start] - [End]` or `[Start] + [Bytes]`. Only a start is one byte.
fn parse(text: &str) -> Result<Span, String> {
    let text = text.trim();
    let at = text.find(['+', '-']);
    let (first, sign, last) = match at {
        Some(at) => (text[..at].trim(), &text[at..=at], text[at + 1..].trim()),
        None => (text, "+", "1"),
    };
    if first.is_empty() || last.is_empty() {
        return Err("Address should be a range of numbers the form \
            \"[Start] - [End]\" or \"[Start] + [Bytes]\""
            .into());
    }
    let read = |part: &str| {
        number(part).ok_or_else(|| {
            format!(
                "Number must be a decimal integer or hex value starting with \"0x\", got {part}"
            )
        })
    };
    let (start, end) = (read(first)?, read(last)?);
    let bytes = match sign {
        "-" => end
            .checked_sub(start)
            .ok_or_else(|| format!("End ({last}) should be greater than Start ({first})"))?,
        _ => end,
    };
    Ok(Span {
        address: format!("{start:#x}"),
        bytes,
    })
}

impl Debugger {
    pub(in crate::workbench) fn has_address(&self, row: &Row) -> bool {
        let mut points = self.data.iter();
        matches!(row, Row::Data(id)
            if points.any(|point| &point.id == id && point.address.is_some()))
    }
}

impl Workbench {
    /// Ask for the memory of a new breakpoint or of an old one.
    pub(super) fn ask_memory(
        &mut self,
        row: Option<&Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) {
            return;
        }
        if !self.debug.supports_bytes {
            let text = "No program runs whose debugger can watch an address.";
            return self.message("info", text, cx);
        }
        let old = match row {
            Some(Row::Data(id)) => match self.debug.data.iter().find(|point| &point.id == id) {
                Some(point) if point.address.is_some() => Some(point),
                _ => return,
            },
            _ => None,
        };
        let id = old.map(|point| point.id.clone());
        let value = old.and_then(|point| {
            let address = point.address.as_ref()?;
            Some(format!("{address} + {}", point.bytes.unwrap_or(1)))
        });
        let texts = [
            "Enter a memory range in which to break",
            "Absolute range (0x1234 - 0x1300) or range of bytes after an address (0x1234 + 0xff)",
        ];
        let done = move |app: &mut Self, text: &str, cx: &mut Context<Self>| match parse(text) {
            Ok(span) => app.send(json!({"type":"debug","action":"memoryPoint","id":id,
                "address":span.address,"bytes":span.bytes})),
            Err(text) => app.message("error", text, cx),
        };
        self.ask_line(texts, value, |text| parse(text).err(), done, window, cx);
    }

    /// Ask for a text. Mistakes are named while the user types.
    pub(in crate::workbench) fn ask_line(
        &mut self,
        [prompt, placeholder]: [&str; 2],
        value: Option<String>,
        check: fn(&str) -> Option<String>,
        done: impl FnOnce(&mut Self, &str, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut state = quick_input::State::new(host::PickOptions {
            prompt: Some(prompt.into()),
            ignore_focus_out: true,
            ..Default::default()
        });
        state.check = Some(Box::new(move |text| {
            // Nothing typed yet is no mistake.
            let message = check(text).filter(|_| !text.is_empty())?;
            Some(host::InputValidation {
                message,
                severity: 3,
            })
        }));
        let (answer, receiver) = async_channel::bounded(1);
        state.answer = Some(answer);
        let picker = Picker::Extension {
            request_id: 0,
            title: None,
            placeholder: Some(placeholder.into()),
            items: None,
            checked: None,
            input: Box::new(state),
        };
        self.open_extension_input(picker, value, window, cx);
        cx.spawn(async move |app, cx| {
            // Escape closes the channel.
            let Ok(answer) = receiver.recv().await else {
                return;
            };
            let text = answer.as_str().unwrap_or_default();
            let _ = app.update(cx, |app, cx| done(app, text, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_has_an_end_or_a_number_of_bytes() {
        let read = |text: &str| {
            let span = parse(text).unwrap();
            (span.address, span.bytes)
        };
        assert_eq!(read("0x1234 - 0x1300"), ("0x1234".into(), 0xcc));
        assert_eq!(read("0x1234 + 0xff"), ("0x1234".into(), 255));
        assert_eq!(read(" 4096+4 "), ("0x1000".into(), 4));
        assert_eq!(read("0xAB"), ("0xab".into(), 1));
    }

    #[test]
    fn mistakes_are_named() {
        let read = |text: &str| parse(text).unwrap_err();
        assert!(read("").starts_with("Address should be"));
        assert!(read("0x10 +").starts_with("Address should be"));
        assert!(read("main").ends_with("got main"));
        assert!(read("0x").ends_with("got 0x"));
        assert!(read("16 - x").ends_with("got x"));
        assert_eq!(
            read("0x20 - 0x10"),
            "End (0x10) should be greater than Start (0x20)"
        );
    }
}
